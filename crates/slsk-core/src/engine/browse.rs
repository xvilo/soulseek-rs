//! Browsing: asking a peer for their shared file list, and answering
//! peers who ask for ours.

use std::collections::HashMap;

use bytes::Bytes;
use slsk_config::settings::BrowsePermission;
use slsk_proto::Message;
use slsk_proto::peer::PeerMessage;
use slsk_proto::types::SharedFolder;

use tokio::time::Instant;

use super::peer_connection::{ConnectionId, Owed};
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

impl ShareListCache {
    pub fn forget_frame(&mut self) {
        self.frame = None;
    }

    fn frame_for(&self, generation: u64) -> Option<Bytes> {
        self.frame
            .as_ref()
            .filter(|(built_for, _)| *built_for == generation)
            .map(|(_, frame)| frame.clone())
    }
}

impl Engine {
    pub(super) fn browse_user(&mut self, username: &str) {
        if !self.ensure_logged_in() {
            return;
        }
        let request = self.browses.start(username);
        self.start_timer(
            self.config.peer_request_timeout,
            Timer::Browse {
                username: username.to_owned(),
                request,
            },
        );
        self.send_to_peer(username, PeerMessage::GetSharedFileList);
    }

    pub(super) fn shared_file_list_received(&mut self, username: &str, folders: Vec<SharedFolder>) {
        if self.browses.finish(username) {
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
            self.send_answer_on(connection, Owed::ShareList, frame);
            return;
        }
        self.shares.share_list.waiting.push(connection);
        self.build_share_list();
    }

    fn build_share_list(&mut self) {
        if self.shares.share_list.building {
            return;
        }
        self.shares.share_list.building = true;
        let generation = self.shares.generation;
        self.with_index(move |index| {
            let list = PeerMessage::SharedFileList {
                folders: index.shared_folders(),
                private_folders: Vec::new(),
            };
            Some(Background::ShareList {
                generation,
                frame: Bytes::from(list.to_frame()),
            })
        });
    }

    /// A list built from an index that has since been replaced is thrown
    /// away and built again.
    pub(super) fn share_list_built(&mut self, generation: u64, frame: Bytes) {
        self.shares.share_list.building = false;
        if generation != self.shares.generation {
            self.build_share_list();
            return;
        }
        for connection in std::mem::take(&mut self.shares.share_list.waiting) {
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

fn empty_share_list() -> PeerMessage {
    PeerMessage::SharedFileList {
        folders: Vec::new(),
        private_folders: Vec::new(),
    }
}
