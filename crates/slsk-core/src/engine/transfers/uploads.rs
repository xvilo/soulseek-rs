//! Uploads. Peers queue files with `QueueUpload`; when a slot is free we
//! offer the file with a `TransferRequest`, and once they accept we open a
//! file connection, send the token, read the offset they want and send
//! the file from there.

use std::collections::BTreeSet;
use std::path::PathBuf;

use slsk_proto::peer::{PeerMessage, TransferReply};
use slsk_proto::server::ToServer;
use slsk_proto::types::TransferDirection;
use tokio::net::TcpStream;

use super::file_stream::{self, Done, Failure, Reporter, Send};
use super::queue::{Waiting, pick_uploads};
use super::{Entry, Task, TransferNews, TransferTimer};
use crate::api::{Direction, FileAttributes, RemoteFile, Transfer, TransferId, TransferState};
use crate::engine::peer_connection::ConnectionId;
use crate::engine::{Background, Engine, Timer};

const NOT_SHARED: &str = "File not shared.";
const BANNED: &str = "Banned";

impl Engine {
    pub(in crate::engine) fn upload_requested(
        &mut self,
        connection: ConnectionId,
        username: &str,
        filename: String,
    ) {
        if self.is_banned(username) {
            let denied = PeerMessage::UploadDenied {
                filename,
                reason: BANNED.into(),
            };
            self.send_on(connection, &denied);
            return;
        }
        if self
            .transfers
            .find_unfinished(Direction::Upload, username, &filename)
            .is_some()
        {
            return;
        }
        let username = username.to_owned();
        self.with_index(move |index| {
            let file = index.resolve(&filename).and_then(|path| {
                let metadata = std::fs::metadata(&path).ok()?;
                metadata.is_file().then_some((path, metadata.len()))
            });
            Some(Background::Transfer(TransferNews::UploadChecked {
                username,
                filename,
                file,
            }))
        });
    }

    pub(super) fn upload_checked(
        &mut self,
        username: &str,
        filename: String,
        file: Option<(PathBuf, u64)>,
    ) {
        if self
            .transfers
            .find_unfinished(Direction::Upload, username, &filename)
            .is_some()
        {
            return;
        }
        // A ban can land while the share lookup runs.
        if self.is_banned(username) {
            self.deny_upload(username, filename, BANNED);
            return;
        }
        let Some((local_path, size)) = file else {
            self.deny_upload(username, filename, NOT_SHARED);
            return;
        };
        if self.upload_queue_full_for(username) {
            // The protocol has no standard reason for a full queue or too
            // many users, so every cap uses the per-user one.
            self.deny_upload(username, filename, "Too many files");
            return;
        }
        let id = self.transfers.next_id();
        let transfer = Transfer {
            id,
            direction: Direction::Upload,
            username: username.to_owned(),
            file: RemoteFile {
                path: filename,
                size,
                attributes: FileAttributes::default(),
            },
            local_path,
            bytes_done: 0,
            state: TransferState::Queued { place: None },
        };
        self.transfers
            .entries
            .insert(id, Entry::new(transfer, None));
        self.transfer_changed(id);
        self.start_uploads();
    }

    fn upload_queue_full_for(&self, username: &str) -> bool {
        let mut total = 0;
        let mut by_user = 0;
        let mut users = BTreeSet::new();
        let unfinished = self.transfers.entries.values().filter(|entry| {
            entry.transfer.direction == Direction::Upload && !entry.transfer.state.is_finished()
        });
        for entry in unfinished {
            total += 1;
            users.insert(entry.transfer.username.as_str());
            if entry.transfer.username == username {
                by_user += 1;
            }
        }
        let per_user = self.settings.limits.max_queued_files_per_user as usize;
        let new_user = by_user == 0;
        by_user >= per_user
            || total >= self.config.max_queued_uploads
            || (new_user && users.len() >= self.config.max_queuing_users)
    }

    fn deny_upload(&mut self, username: &str, filename: String, reason: &str) {
        let denied = PeerMessage::UploadDenied {
            filename,
            reason: reason.to_owned(),
        };
        self.send_to_peer(username, denied);
    }

    /// Old clients ask for a file with a download-direction request. As the
    /// protocol reference advises, it is refused as "Queued" and queued like
    /// a `QueueUpload`, so the file connection is always ours to open.
    pub(in crate::engine) fn legacy_download_request(
        &mut self,
        connection: ConnectionId,
        username: &str,
        token: u32,
        filename: String,
    ) {
        let reply = TransferReply::Denied {
            reason: "Queued".into(),
        };
        self.send_on(connection, &PeerMessage::TransferResponse { token, reply });
        self.upload_requested(connection, username, filename);
    }

    pub(in crate::engine) fn place_in_queue_requested(
        &mut self,
        connection: ConnectionId,
        username: &str,
        filename: String,
    ) {
        let Some(id) = self.transfers.find(Direction::Upload, username, |entry| {
            entry.transfer.file.path == filename
                && matches!(entry.transfer.state, TransferState::Queued { .. })
        }) else {
            return;
        };
        let ahead = self
            .waiting_uploads()
            .into_iter()
            .filter(|waiting| waiting.0 < id)
            .count();
        let place = u32::try_from(ahead + 1).unwrap_or(u32::MAX);
        self.send_on(
            connection,
            &PeerMessage::PlaceInQueueResponse { filename, place },
        );
    }

    /// Queued uploads in the order they arrived, with their users. Banned
    /// users' uploads never start.
    fn waiting_uploads(&self) -> Vec<(TransferId, String)> {
        self.transfers
            .entries
            .values()
            .filter(|entry| {
                entry.transfer.direction == Direction::Upload
                    && matches!(entry.transfer.state, TransferState::Queued { .. })
                    && !self.is_banned(&entry.transfer.username)
            })
            .map(|entry| (entry.transfer.id, entry.transfer.username.clone()))
            .collect()
    }

    fn active_upload_users(&self) -> Vec<String> {
        self.transfers
            .entries
            .values()
            .filter(|entry| entry.transfer.direction == Direction::Upload && entry.is_active())
            .map(|entry| entry.transfer.username.clone())
            .collect()
    }

    /// Fills free upload slots from the queue, users taking turns.
    pub(in crate::engine) fn start_uploads(&mut self) {
        if !self.session.is_logged_in() {
            return;
        }
        let waiting = self.waiting_uploads();
        let active = self.active_upload_users();
        let slots = self.settings.limits.upload_slots as usize;
        let picked = {
            let waiting: Vec<Waiting<'_>> = waiting
                .iter()
                .map(|(id, username)| Waiting { id: *id, username })
                .collect();
            let busy: BTreeSet<&str> = active.iter().map(String::as_str).collect();
            let last = self.transfers.last_served.as_deref();
            pick_uploads(&waiting, &busy, slots.saturating_sub(active.len()), last)
        };
        for id in picked {
            self.start_upload(id);
        }
    }

    fn start_upload(&mut self, id: TransferId) {
        let token = self.next_token();
        let Some(entry) = self.transfers.entries.get_mut(&id) else {
            return;
        };
        entry.end_attempt();
        entry.token = Some(token);
        entry.transfer.state = TransferState::Connecting;
        let attempt = entry.attempt;
        let username = entry.transfer.username.clone();
        let offer = PeerMessage::TransferRequest {
            direction: TransferDirection::Upload,
            token,
            filename: entry.transfer.file.path.clone(),
            size: Some(entry.transfer.file.size),
        };
        self.transfers.last_served = Some(username.clone());
        self.transfer_changed(id);
        self.send_to_peer(&username, offer);
        self.start_timer(
            self.config.file_handshake_timeout,
            Timer::Transfer(TransferTimer::Handshake { id, attempt }),
        );
    }

    fn offered_upload(&self, username: &str, token: u32) -> Option<TransferId> {
        self.transfers.find(Direction::Upload, username, |entry| {
            entry.token == Some(token)
                && entry.task.is_none()
                && entry.transfer.state == TransferState::Connecting
        })
    }

    pub(in crate::engine) fn transfer_response_received(
        &mut self,
        username: &str,
        token: u32,
        reply: &TransferReply,
    ) {
        let Some(id) = self.offered_upload(username, token) else {
            return;
        };
        match reply {
            TransferReply::Allowed { .. } => {
                if let Some(entry) = self.transfers.entries.get_mut(&id) {
                    // From here the connection attempt has its own timeout.
                    entry.attempt += 1;
                }
                self.open_file_connection(username, token);
            }
            TransferReply::Denied { reason } => self.upload_failed(id, reason),
        }
    }

    pub(in crate::engine) fn upload_connection_ready(
        &mut self,
        username: &str,
        token: u32,
        stream: TcpStream,
    ) {
        let Some(id) = self.offered_upload(username, token) else {
            tracing::debug!(%username, token, "file connection for no upload of ours");
            return;
        };
        let timing = self.transfer_timing();
        let throttle = self.transfers.upload_limit.clone();
        let inbox = self.inbox.clone();
        let entry = self.transfers.entries.get_mut(&id).expect("found above");
        entry.attempt += 1;
        let job = Send {
            stream,
            token,
            path: entry.transfer.local_path.clone(),
            size: entry.transfer.file.size,
            throttle,
            timing,
        };
        let reporter = Reporter::new(inbox, id, entry.attempt);
        entry.task = Some(Task::new(tokio::spawn(file_stream::send_file(
            job, reporter,
        ))));
    }

    pub(in crate::engine) fn upload_connection_failed(
        &mut self,
        username: &str,
        token: u32,
        reason: &str,
    ) {
        if let Some(id) = self.offered_upload(username, token) {
            self.upload_failed(id, reason);
        }
    }

    pub(in crate::engine) fn upload_offer_undelivered(&mut self, username: &str, token: u32) {
        if let Some(id) = self.offered_upload(username, token) {
            self.upload_failed(id, "User is offline or unreachable");
        }
    }

    pub(super) fn upload_finished(&mut self, id: TransferId, outcome: Result<Done, Failure>) {
        let Some(entry) = self.transfers.entries.get_mut(&id) else {
            return;
        };
        match outcome {
            Ok(done) => {
                entry.end_attempt();
                entry.transfer.bytes_done = entry.transfer.file.size;
                entry.transfer.state = TransferState::Completed;
                let speed = u32::try_from(done.bytes_per_sec).unwrap_or(u32::MAX);
                self.upload_status.avg_speed = speed;
                if self.session.is_logged_in() {
                    self.send(ToServer::SendUploadSpeed { speed });
                }
                self.transfer_changed(id);
                self.start_uploads();
            }
            Err(failure) => {
                entry.transfer.bytes_done = failure.bytes_done;
                self.tell_downloader(id, |filename| PeerMessage::UploadFailed { filename });
                self.upload_failed(id, &failure.reason);
            }
        }
    }

    pub(super) fn upload_failed(&mut self, id: TransferId, reason: &str) {
        if let Some(entry) = self.transfers.entries.get_mut(&id) {
            entry.end_attempt();
            entry.transfer.state = TransferState::Failed {
                reason: reason.to_owned(),
            };
            self.transfer_changed(id);
        }
        self.start_uploads();
    }

    /// Fails every unfinished upload to a user we just banned, closing the
    /// running one. They hear "Banned" rather than `UploadFailed`, which
    /// would invite them to queue the file again.
    pub(in crate::engine) fn stop_uploads_to(&mut self, username: &str) {
        let unfinished: Vec<TransferId> = self
            .transfers
            .entries
            .values()
            .filter(|entry| {
                entry.transfer.direction == Direction::Upload
                    && entry.transfer.username == username
                    && !entry.transfer.state.is_finished()
            })
            .map(|entry| entry.transfer.id)
            .collect();
        for id in unfinished {
            let Some(entry) = self.transfers.entries.get_mut(&id) else {
                continue;
            };
            entry.end_attempt();
            entry.transfer.state = TransferState::Failed {
                reason: BANNED.into(),
            };
            let filename = entry.transfer.file.path.clone();
            self.transfer_changed(id);
            self.deny_upload(username, filename, BANNED);
        }
        self.start_uploads();
    }

    /// Keeps what search results and user info say about our uploads true.
    pub(in crate::engine) fn refresh_upload_status(&mut self) {
        let active = self.active_upload_users().len();
        let queued = self.waiting_uploads().len();
        let slots = self.settings.limits.upload_slots;
        let status = &mut self.upload_status;
        status.total_slots = slots;
        status.slots_free = active < slots as usize;
        status.queue_length = u32::try_from(queued).unwrap_or(u32::MAX);
    }
}
