//! User info: a peer's description, picture and upload numbers, in both
//! directions.

use slsk_proto::Message;
use slsk_proto::peer::PeerMessage;

use super::peer_connection::{ConnectionId, Owed};
use super::requests::Request;
use super::{Background, Engine, Timer};
use crate::api::{Event, NoticeLevel, UserInfo};

/// Code 1 in the user-info reply: anyone may send us files.
const UPLOADS_FROM_EVERYONE: u32 = 1;

/// Larger pictures are left out of our reply rather than sent.
const MAX_PICTURE_BYTES: u64 = 2 * 1024 * 1024;

impl Engine {
    pub(super) fn get_user_info(&mut self, username: &str) {
        if !self.ensure_logged_in() {
            return;
        }
        let request = self.user_infos.start(username);
        self.start_timer(
            self.config.peer_request_timeout,
            Timer::UserInfo {
                username: username.to_owned(),
                request,
            },
        );
        self.send_request(username, Request::UserInfo);
    }

    pub(super) fn user_info_received(&mut self, username: &str, info: UserInfo) {
        if self.user_infos.finish(username) {
            self.emit(Event::UserInfo {
                username: username.to_owned(),
                info,
            });
        }
    }

    pub(super) fn user_info_failed(&mut self, username: &str, reason: &str) {
        if self.user_infos.finish(username) {
            self.notice_user_info_failed(username, reason);
        }
    }

    pub(super) fn user_info_timed_out(&mut self, username: &str, request: u64) {
        if self.user_infos.finish_if_current(username, request) {
            self.notice_user_info_failed(username, "The user did not answer in time");
        }
    }

    fn notice_user_info_failed(&self, username: &str, reason: &str) {
        self.notice(
            NoticeLevel::Warning,
            format!("Could not get {username}'s user info: {reason}"),
        );
    }

    /// The picture is read from disk off the engine task, so the reply is
    /// sent when that finishes.
    pub(super) fn user_info_requested(&mut self, connection: ConnectionId, username: &str) {
        if self.is_banned(username) {
            self.leave_unanswered_on(connection, Owed::UserInfo);
            return;
        }
        let description = self.settings.profile.description.clone();
        let picture_path = self.settings.profile.picture.clone();
        let status = self.upload_status;
        let inbox = self.inbox.clone();
        tokio::task::spawn_blocking(move || {
            let picture = picture_path.and_then(|path| read_picture(&path));
            let info = PeerMessage::UserInfoResponse {
                description,
                picture,
                total_uploads: status.total_slots,
                queue_size: status.queue_length,
                slots_free: status.slots_free,
                upload_permission: Some(UPLOADS_FROM_EVERYONE),
            };
            let _ = inbox.send(Background::Reply {
                connection,
                answering: Owed::UserInfo,
                frame: info.to_frame(),
            });
        });
    }
}

fn read_picture(path: &std::path::Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > MAX_PICTURE_BYTES {
        tracing::warn!(path = %path.display(), size, "profile picture is too large to send");
        return None;
    }
    std::fs::read(path)
        .inspect_err(|err| tracing::warn!(path = %path.display(), %err, "could not read the profile picture"))
        .ok()
}
