//! Browsing: asking a peer for their shared file list, and answering
//! peers who ask for ours.

use slsk_proto::Message;
use slsk_proto::peer::PeerMessage;
use slsk_proto::types::SharedFolder;

use super::peer_connection::ConnectionId;
use super::{Background, Engine, Timer};
use crate::api::Event;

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

    /// Banned users get an empty list rather than silence, which is what
    /// other clients do.
    pub(super) fn share_list_requested(&mut self, connection: ConnectionId, username: &str) {
        if self.is_banned(username) {
            self.send_on(connection, &empty_share_list());
            return;
        }
        self.with_index(move |index| {
            let list = PeerMessage::SharedFileList {
                folders: index.shared_folders(),
                private_folders: Vec::new(),
            };
            Some(Background::Reply {
                connection,
                frame: list.to_frame(),
            })
        });
    }

    pub(super) fn folder_contents_requested(
        &mut self,
        connection: ConnectionId,
        username: &str,
        token: u32,
        folder: String,
    ) {
        if self.is_banned(username) {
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
