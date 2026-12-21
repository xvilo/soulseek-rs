//! Browsing: asking a peer for their shared file list, and answering
//! peers who ask for ours.

use std::collections::HashMap;

use bytes::Bytes;
use slsk_config::settings::BrowsePermission;
use slsk_proto::Message;
use slsk_proto::peer::{
    MAX_FILE_LIST_FILES, MAX_FILE_LIST_FOLDERS, MAX_FILE_LIST_INFLATED_LEN,
    MAX_FILE_LIST_MESSAGE_LEN, PeerMessage,
};
use slsk_proto::types::SharedFolder;

use tokio::time::Instant;

use super::peer_connection::{ConnectionId, Owed};
use super::requests::Request;
use super::{Background, Engine, Timer};
use crate::api::Event;

/// When each user was last reported browsing us. Names come from peers, so
/// entries older than the interval are dropped whenever one is added.
#[derive(Default)]
pub(super) struct BrowseReports {
    last: HashMap<String, Instant>,
}

impl BrowseReports {
    fn due(&mut self, username: &str, interval: std::time::Duration) -> bool {
        let now = Instant::now();
        if self
            .last
            .get(username)
            .is_some_and(|at| now.duration_since(*at) < interval)
        {
            return false;
        }
        self.last.retain(|_, at| now.duration_since(*at) < interval);
        self.last.insert(username.to_owned(), now);
        true
    }
}

/// Building our share list compresses the whole share, so one build runs at
/// a time and its result is kept until the index changes.
#[derive(Default)]
pub(super) struct ShareListCache {
    frame: Option<(u64, Bytes)>,
    building: bool,
    /// Connections owed the list being built.
    waiting: Vec<ConnectionId>,
}

/// A built share list and what went into it, for the log.
#[derive(Debug)]
pub(super) struct BuiltShareList {
    pub frame: Bytes,
    pub folders: usize,
    pub files: usize,
    /// Roughly how large the list is before compression.
    pub inflated: usize,
    pub millis: u128,
}

impl ShareListCache {
    pub fn forget_frame(&mut self) {
        self.frame = None;
    }

    pub fn has_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    fn frame_for(&self, generation: u64) -> Option<Bytes> {
        self.frame
            .as_ref()
            .filter(|(built_for, _)| *built_for == generation)
            .map(|(_, frame)| frame.clone())
    }
}

impl Engine {
    /// A browse of a user we are already waiting on joins that one, so a
    /// front-end asking again after a reconnect doesn't start over.
    pub(super) fn browse_user(&mut self, username: &str) {
        if !self.ensure_logged_in() {
            self.emit_browse_failed(username, "Not logged in to the server");
            return;
        }
        if self.browses.is_waiting_on(username) {
            tracing::debug!(%username, "already browsing this user");
            return;
        }
        tracing::debug!(%username, "browsing a user");
        let request = self.browses.start(username);
        self.start_timer(
            self.config.peer_request_timeout,
            Timer::Browse {
                username: username.to_owned(),
                request,
            },
        );
        self.send_request(username, Request::Browse);
    }

    pub(super) fn shared_file_list_received(&mut self, username: &str, folders: Vec<SharedFolder>) {
        if self.browses.finish(username) {
            tracing::debug!(%username, folders = folders.len(), "received a share list");
            self.emit(Event::BrowseResult {
                username: username.to_owned(),
                folders,
            });
        }
    }

    pub(super) fn browse_failed(&mut self, username: &str, reason: &str) {
        if self.browses.finish(username) {
            self.emit_browse_failed(username, reason);
        }
    }

    pub(super) fn browse_timed_out(&mut self, username: &str, request: u64) {
        if self.browses.finish_if_current(username, request) {
            self.emit_browse_failed(username, "The user did not send their files in time");
        }
    }

    fn emit_browse_failed(&self, username: &str, reason: &str) {
        tracing::debug!(%username, %reason, "browse failed");
        self.emit(Event::BrowseFailed {
            username: username.to_owned(),
            reason: reason.to_owned(),
        });
    }

    /// Banned users, and those the browse permission leaves out, may not
    /// see our files.
    fn may_browse(&self, username: &str) -> bool {
        if self.is_banned(username) {
            return false;
        }
        match self.settings.shares.browsable_by {
            BrowsePermission::Everyone => true,
            BrowsePermission::Buddies => self.settings.users.buddies.iter().any(|b| b == username),
            BrowsePermission::Nobody => false,
        }
    }

    fn report_browse(&mut self, username: &str, allowed: bool, folder: Option<&str>) {
        if self
            .browse_reports
            .due(username, self.config.browse_report_interval)
        {
            self.emit(Event::SharesBrowsed {
                username: username.to_owned(),
                allowed,
                folder: folder.map(str::to_owned),
            });
        }
    }

    /// Users who may not browse get an empty list rather than silence,
    /// which is what other clients do for banned users. Every request that
    /// reaches here must be answered with [`Engine::send_answer_on`]: the
    /// connection ignores further requests until it is.
    pub(super) fn share_list_requested(&mut self, connection: ConnectionId, username: &str) {
        let allowed = self.may_browse(username);
        tracing::debug!(%username, allowed, "a peer asked for our share list");
        self.report_browse(username, allowed, None);
        if !allowed {
            self.send_answer_on(
                connection,
                Owed::ShareList,
                Bytes::from(empty_share_list().to_frame()),
            );
            return;
        }
        if let Some(frame) = self.shares.share_list.frame_for(self.shares.generation) {
            share_list_sent(username, frame.len());
            self.send_answer_on(connection, Owed::ShareList, frame);
            return;
        }
        self.shares.share_list.waiting.push(connection);
        // Answering before the first load would tell them we share nothing.
        if self.shares.generation == 0 {
            if self.shares.share_list.waiting.len() == 1 {
                self.start_timer(self.config.first_share_load_wait, Timer::FirstShareLoad);
            }
            tracing::debug!(%username, "our shares haven't loaded yet; the answer waits for them");
            return;
        }
        self.build_share_list();
    }

    /// Builds the list for peers waiting on one, now that shares have
    /// loaded or changed.
    pub(super) fn shares_ready_for_browsing(&mut self) {
        if self.shares.share_list.has_waiting() {
            self.build_share_list();
        }
    }

    pub(super) fn first_share_load_overdue(&mut self) {
        if self.shares.generation != 0 {
            return;
        }
        let waiting = std::mem::take(&mut self.shares.share_list.waiting);
        tracing::debug!(
            peers = waiting.len(),
            "our shares are still loading; answered with an empty list"
        );
        self.answer_waiting_with_empty_list(waiting);
    }

    fn answer_waiting_with_empty_list(&mut self, waiting: Vec<ConnectionId>) {
        let empty = Bytes::from(empty_share_list().to_frame());
        for connection in waiting {
            self.send_answer_on(connection, Owed::ShareList, empty.clone());
        }
    }

    /// The build runs on the blocking pool; if it panics, the peers waiting
    /// still get an answer, or their connections would stay owed a list
    /// and ignore every later request for one.
    fn build_share_list(&mut self) {
        if self.shares.share_list.building {
            return;
        }
        self.shares.share_list.building = true;
        let generation = self.shares.generation;
        let index = std::sync::Arc::clone(&self.shares.index);
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let task = tokio::task::spawn_blocking(move || {
                let started = std::time::Instant::now();
                let folders = index.shared_folders();
                let files = folders.iter().map(|folder| folder.files.len()).sum();
                let inflated = approximate_inflated_len(&folders);
                let folder_count = folders.len();
                let list = PeerMessage::SharedFileList {
                    folders,
                    private_folders: Vec::new(),
                };
                BuiltShareList {
                    frame: Bytes::from(list.to_frame()),
                    folders: folder_count,
                    files,
                    inflated,
                    millis: started.elapsed().as_millis(),
                }
            });
            let built = task
                .await
                .inspect_err(|err| tracing::error!(%err, "building our share list failed"))
                .ok();
            let _ = inbox.send(Background::ShareList { generation, built });
        });
    }

    /// A list built from an index that has since been replaced is thrown
    /// away and built again.
    pub(super) fn share_list_built(&mut self, generation: u64, built: Option<BuiltShareList>) {
        self.shares.share_list.building = false;
        let Some(built) = built else {
            let waiting = std::mem::take(&mut self.shares.share_list.waiting);
            self.answer_waiting_with_empty_list(waiting);
            return;
        };
        if generation != self.shares.generation {
            self.build_share_list();
            return;
        }
        let BuiltShareList {
            frame,
            folders,
            files,
            inflated,
            millis,
        } = built;
        tracing::debug!(
            folders,
            files,
            bytes = frame.len(),
            inflated,
            millis,
            "built our share list"
        );
        if too_large_for_seek(folders, files, frame.len(), inflated) {
            tracing::warn!(
                folders,
                files,
                bytes = frame.len(),
                inflated,
                "our share list is larger than Seek reads, so other Seek users can't browse it"
            );
        }
        for connection in std::mem::take(&mut self.shares.share_list.waiting) {
            let username = self.peers.username_of(connection).unwrap_or_default();
            share_list_sent(&username, frame.len());
            self.send_answer_on(connection, Owed::ShareList, frame.clone());
        }
        self.shares.share_list.frame = Some((generation, frame));
    }

    pub(super) fn folder_contents_requested(
        &mut self,
        connection: ConnectionId,
        username: &str,
        token: u32,
        folder: String,
    ) {
        let allowed = self.may_browse(username);
        self.report_browse(username, allowed, Some(&folder));
        if !allowed {
            self.leave_unanswered_on(connection, Owed::FolderContents);
            return;
        }
        self.with_index(move |index| {
            let folders = index.folder_contents(&folder).unwrap_or_default();
            let contents = PeerMessage::FolderContentsResponse {
                token,
                folder,
                folders,
            };
            Some(Background::Reply {
                connection,
                answering: Owed::FolderContents,
                frame: contents.to_frame(),
            })
        });
    }
}

fn share_list_sent(username: &str, bytes: usize) {
    tracing::info!(%username, bytes, "sent our share list to a peer browsing us");
}

/// Other Seek users would fail to read a list past these limits; other
/// clients may still manage.
fn too_large_for_seek(folders: usize, files: usize, bytes: usize, inflated: usize) -> bool {
    let too_many_folders = u32::try_from(folders).map_or(true, |n| n > MAX_FILE_LIST_FOLDERS);
    let too_many_files = u32::try_from(files).map_or(true, |n| n > MAX_FILE_LIST_FILES);
    too_many_folders
        || too_many_files
        || bytes > MAX_FILE_LIST_MESSAGE_LEN
        || inflated > MAX_FILE_LIST_INFLATED_LEN
}

/// Each folder is its path and two counts; each file its name plus about
/// 45 bytes of size, extension and attributes.
fn approximate_inflated_len(folders: &[SharedFolder]) -> usize {
    folders
        .iter()
        .map(|folder| {
            let files: usize = folder.files.iter().map(|file| file.name.len() + 45).sum();
            folder.path.len() + 8 + files
        })
        .sum()
}

fn empty_share_list() -> PeerMessage {
    PeerMessage::SharedFileList {
        folders: Vec::new(),
        private_folders: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_past_any_of_seeks_limits_is_too_large_for_seek() {
        assert!(!too_large_for_seek(1_000, 50_000, 1 << 20, 4 << 20));
        assert!(too_large_for_seek(2_000_000, 0, 1 << 20, 4 << 20));
        assert!(too_large_for_seek(1_000, 6_000_000, 1 << 20, 4 << 20));
        assert!(too_large_for_seek(1_000, 50_000, 300 << 20, 4 << 20));
        assert!(too_large_for_seek(1_000, 50_000, 1 << 20, 600 << 20));
    }
}
