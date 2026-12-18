//! Private messages and chat rooms.

use std::time::{Duration, SystemTime};

use slsk_proto::server::{RoomUser, ToServer};

use super::Engine;
use crate::api::{ChatLine, Event, RoomMember, RoomSummary};

impl Engine {
    pub(super) fn send_private_message(&mut self, username: String, text: String) {
        if !self.ensure_logged_in() {
            return;
        }
        self.watch_chat_partner(&username);
        self.send(ToServer::MessageUser {
            username: username.clone(),
            message: text.clone(),
        });
        let line = ChatLine {
            username: self.session.username().to_owned(),
            text,
            time: SystemTime::now(),
            incoming: false,
        };
        self.emit(Event::PrivateMessage { username, line });
    }

    /// The server resends a message until it is acked, so messages from
    /// ignored users are acked too.
    pub(super) fn private_message_received(
        &mut self,
        id: u32,
        timestamp: u32,
        username: String,
        text: String,
    ) {
        self.send(ToServer::MessageAcked { id });
        if self.is_ignored(&username) {
            return;
        }
        self.watch_chat_partner(&username);
        let line = ChatLine {
            username: username.clone(),
            text,
            time: SystemTime::UNIX_EPOCH + Duration::from_secs(u64::from(timestamp)),
            incoming: true,
        };
        self.emit(Event::PrivateMessage { username, line });
    }

    /// So the chat can show whether the other user is online.
    fn watch_chat_partner(&mut self, username: &str) {
        let is_buddy = self
            .settings
            .users
            .buddies
            .iter()
            .any(|name| name == username);
        if is_buddy || !self.watched_users.insert(username.to_owned()) {
            return;
        }
        self.send_watch(username.to_owned());
    }

    /// Our own lines come back from the server like everyone else's, which
    /// is why `SayInRoom` shows nothing itself.
    pub(super) fn room_message_received(&self, room: String, username: String, text: String) {
        if self.is_ignored(&username) {
            return;
        }
        let line = ChatLine {
            incoming: username != self.session.username(),
            username,
            text,
            time: SystemTime::now(),
        };
        self.emit(Event::RoomMessage { room, line });
    }

    pub(super) fn room_joined(&mut self, room: String, users: Vec<RoomUser>) {
        self.joined_rooms.insert(room.clone());
        let members = users.into_iter().map(room_member).collect();
        self.emit(Event::RoomJoined { room, members });
    }

    pub(super) fn room_left(&mut self, room: String) {
        self.joined_rooms.remove(&room);
        self.emit(Event::RoomLeft(room));
    }
}

pub(super) fn room_member(user: RoomUser) -> RoomMember {
    RoomMember {
        username: user.username,
        status: user.status,
        stats: user.stats,
    }
}

/// The server also lists the private rooms we operate, but those already
/// appear among `private`, so they aren't added again.
pub(super) fn room_summaries(
    public: Vec<(String, u32)>,
    owned_private: Vec<(String, u32)>,
    private: Vec<(String, u32)>,
) -> Vec<RoomSummary> {
    let public = public.into_iter().map(|room| (room, false));
    let private = owned_private
        .into_iter()
        .chain(private)
        .map(|room| (room, true));
    public
        .chain(private)
        .map(|((name, user_count), private)| RoomSummary {
            name,
            user_count,
            private,
        })
        .collect()
}
