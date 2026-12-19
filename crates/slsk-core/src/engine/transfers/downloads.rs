//! Downloads. We ask the uploader to queue the file; when a slot frees up
//! they offer it with a `TransferRequest`, we accept, and they open a file
//! connection and send their token. We answer with how much we already
//! have, and they send the rest.

use slsk_proto::peer::{PeerMessage, TransferReply};
use slsk_proto::types::UserStatus;
use tokio::net::TcpStream;

use super::file_stream::{self, Done, Failure, Receive, Reporter, Timing};
use super::local_path::{download_destination, incomplete_path};
use super::{Entry, Task, TransferNews, TransferTimer, send_news};
use crate::api::{Direction, RemoteFile, Transfer, TransferId, TransferState};
use crate::engine::files::FileConnection;
use crate::engine::peer_connection::ConnectionId;
use crate::engine::{Engine, Timer};

impl Engine {
    /// `folders` are the remote folder names to recreate under the
    /// downloads folder, outermost first.
    pub(in crate::engine) fn download(
        &mut self,
        username: String,
        file: RemoteFile,
        folders: &[&str],
    ) {
        let transfers = &self.transfers;
        if transfers
            .find_unfinished(Direction::Download, &username, &file.path)
            .is_some()
        {
            return;
        }
        let id = self.transfers.next_id();
        let downloads = &self.settings.downloads;
        let transfer = Transfer {
            id,
            direction: Direction::Download,
            local_path: download_destination(downloads, &username, folders, file.file_name()),
            username,
            bytes_done: 0,
            state: TransferState::Queued { place: None },
            file,
        };
        let incomplete = incomplete_path(downloads, id.0, transfer.file.file_name());
        let mut entry = Entry::new(transfer, Some(incomplete));
        entry.start_from_zero = true;
        self.transfers.entries.insert(id, entry);
        self.transfer_changed(id);
        self.request_download(id);
    }

    /// Asks the uploader to queue the file. Offline, the request waits for
    /// the next login.
    pub(super) fn request_download(&mut self, id: TransferId) {
        if !self.session.is_logged_in() {
            return;
        }
        let Some(entry) = self.transfers.entries.get(&id) else {
            return;
        };
        let username = entry.transfer.username.clone();
        let filename = entry.transfer.file.path.clone();
        self.send_to_peer(&username, PeerMessage::QueueUpload { filename });
    }

    pub(in crate::engine) fn request_queued_downloads(&mut self) {
        for id in self.queued_downloads_from(None) {
            self.request_download(id);
        }
    }

    /// The uploader offers a file. Old clients send 0 as the size of files
    /// over 2 GiB, so that size is not believed.
    pub(in crate::engine) fn download_offered(
        &mut self,
        connection: ConnectionId,
        username: &str,
        token: u32,
        filename: &str,
        size: Option<u64>,
    ) {
        let waiting = self.transfers.find(Direction::Download, username, |entry| {
            entry.transfer.file.path == filename
                && entry.task.is_none()
                && matches!(
                    entry.transfer.state,
                    TransferState::Queued { .. } | TransferState::Connecting
                )
        });
        let Some(id) = waiting else {
            let reply = TransferReply::Denied {
                reason: "Cancelled".into(),
            };
            self.send_on(connection, &PeerMessage::TransferResponse { token, reply });
            return;
        };
        let entry = self.transfers.entries.get_mut(&id).expect("found above");
        if let Some(size) = size.filter(|&size| size != 0 && size != entry.transfer.file.size) {
            entry.transfer.file.size = size;
            entry.start_from_zero = true;
        }
        entry.end_attempt();
        entry.token = Some(token);
        entry.transfer.state = TransferState::Connecting;
        let attempt = entry.attempt;
        let reply = TransferReply::Allowed { size: None };
        self.send_on(connection, &PeerMessage::TransferResponse { token, reply });
        self.transfer_changed(id);
        self.start_timer(
            self.config.file_handshake_timeout,
            Timer::Transfer(TransferTimer::Handshake { id, attempt }),
        );
    }

    /// Only uploaders open file connections to us. Either way they came,
    /// the transfer token is the first thing they send.
    pub(in crate::engine) fn incoming_file_connection(&mut self, connection: FileConnection) {
        let FileConnection {
            username,
            token,
            stream,
        } = connection;
        tracing::debug!(%username, ?token, "file connection opened");
        let limit = self.config.file_handshake_timeout;
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            match file_stream::read_transfer_token(stream, limit).await {
                Ok((token, stream)) => send_news(
                    &inbox,
                    TransferNews::FileConnection {
                        username,
                        token,
                        stream,
                    },
                ),
                Err(reason) => tracing::debug!(%username, %reason, "dropped a file connection"),
            }
        });
    }

    pub(super) fn download_connection_ready(
        &mut self,
        username: &str,
        token: u32,
        stream: TcpStream,
    ) {
        let waiting = self.transfers.find(Direction::Download, username, |entry| {
            entry.token == Some(token)
                && entry.task.is_none()
                && entry.transfer.state == TransferState::Connecting
        });
        let Some(id) = waiting else {
            tracing::debug!(%username, token, "file connection for no transfer of ours");
            return;
        };
        let timing = self.transfer_timing();
        let throttle = self.transfers.download_limit.clone();
        let inbox = self.inbox.clone();
        let entry = self.transfers.entries.get_mut(&id).expect("found above");
        entry.attempt += 1;
        let job = Receive {
            stream,
            incomplete: entry.incomplete_path.clone().unwrap_or_default(),
            target: entry.transfer.local_path.clone(),
            size: entry.transfer.file.size,
            start_from_zero: std::mem::take(&mut entry.start_from_zero),
            throttle,
            timing,
        };
        let reporter = Reporter::new(inbox, id, entry.attempt);
        entry.task = Some(Task::new(tokio::spawn(file_stream::receive_file(
            job, reporter,
        ))));
    }

    pub(super) fn transfer_timing(&self) -> Timing {
        Timing {
            handshake: self.config.file_handshake_timeout,
            idle: self.config.peer_idle_timeout,
            progress_interval: self.config.transfer_progress_interval,
        }
    }

    pub(super) fn download_finished(&mut self, id: TransferId, outcome: Result<Done, Failure>) {
        let Some(entry) = self.transfers.entries.get_mut(&id) else {
            return;
        };
        match outcome {
            Ok(done) => {
                entry.end_attempt();
                entry.failures = 0;
                entry.transfer.local_path = done.path;
                entry.transfer.bytes_done = entry.transfer.file.size;
                entry.transfer.state = TransferState::Completed;
                self.transfer_changed(id);
            }
            Err(failure) => {
                entry.count_progress(failure.bytes_done);
                entry.transfer.bytes_done = failure.bytes_done;
                self.retry_download_later(id, &failure.reason);
            }
        }
    }

    /// Puts the download back in the queue and asks again after a pause,
    /// up to the retry limit.
    pub(super) fn retry_download_later(&mut self, id: TransferId, reason: &str) {
        let max_retries = self.config.max_transfer_retries;
        let Some(entry) = self.transfers.entries.get_mut(&id) else {
            return;
        };
        entry.end_attempt();
        entry.failures += 1;
        let attempt = entry.attempt;
        if entry.failures > max_retries {
            entry.transfer.state = TransferState::Failed {
                reason: reason.to_owned(),
            };
        } else {
            entry.transfer.state = TransferState::Queued { place: None };
            self.start_timer(
                self.config.transfer_retry_delay,
                Timer::Transfer(TransferTimer::Requeue { id, attempt }),
            );
        }
        self.transfer_changed(id);
    }

    pub(super) fn requeue_due(&mut self, id: TransferId, attempt: u64) {
        let queued = self
            .current_entry(id, attempt)
            .is_some_and(|entry| matches!(entry.transfer.state, TransferState::Queued { .. }));
        if queued {
            self.request_download(id);
        }
    }

    /// The uploader's file connection broke; they may offer the file again.
    pub(in crate::engine) fn upload_failed_received(&mut self, username: &str, filename: &str) {
        let active = self.transfers.find(Direction::Download, username, |entry| {
            entry.transfer.file.path == filename && entry.is_active()
        });
        if let Some(id) = active {
            self.retry_download_later(id, "The upload failed");
        }
    }

    pub(in crate::engine) fn upload_denied_received(
        &mut self,
        username: &str,
        filename: &str,
        reason: &str,
    ) {
        let waiting = self.transfers.find(Direction::Download, username, |entry| {
            entry.transfer.file.path == filename
                && !entry.transfer.state.is_finished()
                && entry.transfer.state != TransferState::Paused
        });
        if let Some(id) = waiting {
            self.fail_download(id, reason);
        }
    }

    fn fail_download(&mut self, id: TransferId, reason: &str) {
        if let Some(entry) = self.transfers.entries.get_mut(&id) {
            entry.end_attempt();
            entry.transfer.state = TransferState::Failed {
                reason: reason.to_owned(),
            };
            self.transfer_changed(id);
        }
    }

    pub(in crate::engine) fn place_in_queue_received(
        &mut self,
        username: &str,
        filename: &str,
        place: u32,
    ) {
        let queued = self.transfers.find(Direction::Download, username, |entry| {
            entry.transfer.file.path == filename
                && matches!(entry.transfer.state, TransferState::Queued { .. })
        });
        if let Some(id) = queued {
            self.set_state(id, TransferState::Queued { place: Some(place) });
        }
    }

    /// The uploader couldn't be reached. The download stays queued: we
    /// watch them and ask again when they come online, and the regular
    /// queue check asks too. Losing the server fails every message waiting
    /// for a connection; those are asked for again after the next login.
    pub(in crate::engine) fn download_request_undelivered(
        &mut self,
        username: &str,
        filename: &str,
    ) {
        if !self.session.is_logged_in() {
            return;
        }
        let queued = self.transfers.find(Direction::Download, username, |entry| {
            entry.transfer.file.path == filename
                && matches!(entry.transfer.state, TransferState::Queued { .. })
        });
        if queued.is_none() {
            return;
        }
        self.wait_for_uploader(username);
        self.watch_quietly(username);
    }

    /// The server's answer to `GetUserStatus` is a status update too, so
    /// an online status alone means nothing new; only a user we couldn't
    /// reach or saw go offline is asked again.
    pub(in crate::engine) fn uploader_status_changed(
        &mut self,
        username: &str,
        status: UserStatus,
    ) {
        if status == UserStatus::Offline {
            if !self.queued_downloads_from(Some(username)).is_empty() {
                self.wait_for_uploader(username);
            }
            return;
        }
        if self.transfers.ask_when_online.remove(username) {
            for id in self.queued_downloads_from(Some(username)) {
                self.request_download(id);
            }
        }
    }

    /// Their queue places are stale until they answer again.
    fn wait_for_uploader(&mut self, username: &str) {
        self.transfers.ask_when_online.insert(username.to_owned());
        for id in self.queued_downloads_from(Some(username)) {
            let placed = self.transfers.entries.get(&id).is_some_and(|entry| {
                matches!(
                    entry.transfer.state,
                    TransferState::Queued { place: Some(_) }
                )
            });
            if placed {
                self.set_state(id, TransferState::Queued { place: None });
            }
        }
    }

    /// Asks every uploader about our queued downloads again: whether they
    /// still have them, and where they are in the queue. Unreachable users
    /// just stay queued.
    pub(in crate::engine) fn check_queued_downloads(&mut self) {
        if !self.session.is_logged_in() {
            return;
        }
        for id in self.queued_downloads_from(None) {
            let Some(entry) = self.transfers.entries.get(&id) else {
                continue;
            };
            let username = entry.transfer.username.clone();
            let filename = entry.transfer.file.path.clone();
            self.send_to_peer(
                &username,
                PeerMessage::QueueUpload {
                    filename: filename.clone(),
                },
            );
            self.send_to_peer(&username, PeerMessage::PlaceInQueueRequest { filename });
        }
    }

    fn queued_downloads_from(&self, username: Option<&str>) -> Vec<TransferId> {
        self.transfers
            .entries
            .values()
            .filter(|entry| {
                entry.transfer.direction == Direction::Download
                    && matches!(entry.transfer.state, TransferState::Queued { .. })
                    && username.is_none_or(|name| entry.transfer.username == name)
            })
            .map(|entry| entry.transfer.id)
            .collect()
    }
}
