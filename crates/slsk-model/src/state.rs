//! The state a front-end draws from. Both UIs keep one `AppState` and pass
//! every event they receive to [`AppState::apply`], so they always agree on
//! what's shown.

use std::collections::{BTreeMap, HashMap, VecDeque};

use crate::settings::Settings;
use crate::types::{SharedFolder, UserStats, UserStatus};
use serde::{Deserialize, Serialize};

use crate::api::{
    ChatLine, ConnectionState, Event, Gap, NoticeLevel, PortCheck, PortStatus, RoomMember,
    RoomSummary, SearchId, SearchResult, Transfer, TransferId, UserInfo,
};

/// Older lines are dropped so a busy room can't grow memory without bound.
pub const MAX_CHAT_LINES: usize = 1000;
const MAX_NOTICES: usize = 100;
/// Older offline times are dropped; they would only mark lines long gone.
pub const MAX_GAPS: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SearchTab {
    pub id: SearchId,
    pub query: String,
    pub results: Vec<SearchResult>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Room {
    pub members: Vec<RoomMember>,
    #[cfg_attr(feature = "ts", ts(as = "Vec<ChatLine>"))]
    pub messages: VecDeque<ChatLine>,
    pub unread: u32,
    /// The server confirmed the join and we haven't been offline since. A
    /// room restored from the database, or kept while offline, shows its
    /// chat but isn't joined until the server says so again.
    #[serde(default)]
    pub joined: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PrivateChat {
    #[cfg_attr(feature = "ts", ts(as = "Vec<ChatLine>"))]
    pub messages: VecDeque<ChatLine>,
    pub unread: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum BrowseState {
    Loading,
    Loaded(Vec<SharedFolder>),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UserPresence {
    pub status: UserStatus,
    pub privileged: bool,
    pub stats: Option<UserStats>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Notice {
    pub level: NoticeLevel,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AppState {
    pub connection: ConnectionState,
    pub logged_in_elsewhere: bool,
    pub port: PortStatus,
    /// `None` until the first check, and from a `seekd` older than 1.3.2,
    /// which can't check.
    #[serde(default)]
    pub port_check: Option<PortCheck>,
    pub searches: Vec<SearchTab>,
    pub transfers: BTreeMap<TransferId, Transfer>,
    pub room_list: Vec<RoomSummary>,
    pub rooms: BTreeMap<String, Room>,
    pub private_chats: BTreeMap<String, PrivateChat>,
    pub users: HashMap<String, UserPresence>,
    pub browses: BTreeMap<String, BrowseState>,
    pub user_infos: HashMap<String, UserInfo>,
    /// Why the last request for someone's user info went unanswered.
    #[serde(default)]
    pub user_info_failures: HashMap<String, String>,
    pub shared: Option<(u32, u32)>,
    pub settings: Option<Settings>,
    #[cfg_attr(feature = "ts", ts(as = "Vec<Notice>"))]
    pub notices: VecDeque<Notice>,
    /// When Seek was offline, oldest first, for marking where chat may be
    /// missing. Only a `seekd` with a database fills it.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Vec<Gap>"))]
    pub gaps: VecDeque<Gap>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            connection: ConnectionState::Disconnected { reason: None },
            logged_in_elsewhere: false,
            port: PortStatus::Unknown,
            port_check: None,
            searches: Vec::new(),
            transfers: BTreeMap::new(),
            room_list: Vec::new(),
            rooms: BTreeMap::new(),
            private_chats: BTreeMap::new(),
            users: HashMap::new(),
            browses: BTreeMap::new(),
            user_infos: HashMap::new(),
            user_info_failures: HashMap::new(),
            shared: None,
            settings: None,
            notices: VecDeque::new(),
            gaps: VecDeque::new(),
        }
    }
}

fn push_capped<T>(queue: &mut VecDeque<T>, item: T, cap: usize) {
    if queue.len() == cap {
        queue.pop_front();
    }
    queue.push_back(item);
}

/// Puts lines from before `lines` in front of them, keeping the newest
/// [`MAX_CHAT_LINES`].
fn prepend_history(lines: &mut VecDeque<ChatLine>, older: &[ChatLine]) {
    let mut merged: VecDeque<ChatLine> = older.iter().cloned().collect();
    merged.append(lines);
    while merged.len() > MAX_CHAT_LINES {
        merged.pop_front();
    }
    *lines = merged;
}

/// Incoming lines in `lines` after the last line this front-end had. Lines
/// are matched rather than compared by time: private lines carry the
/// server's clock, the rest the daemon's.
fn unread_after(lines: &VecDeque<ChatLine>, last_seen: Option<&ChatLine>) -> u32 {
    let start = last_seen
        .and_then(|seen| lines.iter().rposition(|line| line == seen))
        .map_or(0, |index| index + 1);
    let count = lines
        .iter()
        .skip(start)
        .filter(|line| line.incoming && line.is_shown())
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

impl AppState {
    #[must_use]
    pub fn is_logged_in(&self) -> bool {
        matches!(self.connection, ConnectionState::LoggedIn { .. })
    }

    /// What the server told us about someone. Members of our rooms come
    /// with a status and stats before we ever ask about them.
    #[must_use]
    pub fn known_user(&self, username: &str) -> Option<UserPresence> {
        let member = self
            .rooms
            .values()
            .flat_map(|room| &room.members)
            .find(|member| member.username == username);
        let mut known = self.users.get(username).cloned().or_else(|| {
            member.map(|member| UserPresence {
                status: member.status,
                privileged: false,
                stats: None,
            })
        })?;
        known.stats = known.stats.or(member.map(|member| member.stats));
        Some(known)
    }

    /// The rooms both we and they are in, by name.
    #[must_use]
    pub fn rooms_with(&self, username: &str) -> Vec<&str> {
        let mut rooms: Vec<&str> = self
            .rooms
            .iter()
            .filter(|(_, room)| room.members.iter().any(|m| m.username == username))
            .map(|(name, _)| name.as_str())
            .collect();
        rooms.sort_unstable();
        rooms
    }

    #[must_use]
    pub fn own_username(&self) -> Option<&str> {
        match &self.connection {
            ConnectionState::LoggedIn { username, .. } => Some(username),
            _ => None,
        }
    }

    /// Opens a search tab. Call it together with sending `Command::Search`,
    /// so results arriving for the id have somewhere to go.
    pub fn start_search(&mut self, id: SearchId, query: &str) {
        self.searches.push(SearchTab {
            id,
            query: query.to_owned(),
            results: Vec::new(),
        });
    }

    pub fn close_search(&mut self, id: SearchId) {
        self.searches.retain(|tab| tab.id != id);
    }

    pub fn start_browse(&mut self, username: &str) {
        self.browses
            .insert(username.to_owned(), BrowseState::Loading);
    }

    pub fn close_private_chat(&mut self, username: &str) {
        self.private_chats.remove(username);
    }

    pub fn close_browse(&mut self, username: &str) {
        self.browses.remove(username);
    }

    pub fn mark_private_chat_read(&mut self, username: &str) {
        if let Some(chat) = self.private_chats.get_mut(username) {
            chat.unread = 0;
        }
    }

    pub fn mark_room_read(&mut self, room: &str) {
        if let Some(room) = self.rooms.get_mut(room) {
            room.unread = 0;
        }
    }

    fn add_gap(&mut self, gap: Gap) {
        if self.gaps.contains(&gap) {
            return;
        }
        let at = self.gaps.partition_point(|other| other.from <= gap.from);
        self.gaps.insert(at, gap);
        while self.gaps.len() > MAX_GAPS {
            self.gaps.pop_front();
        }
    }

    /// Takes everything the engine owns from `other` and keeps what this
    /// front-end opened itself: search tabs, browses, user info and the
    /// connection. The sender of `Event::StateReplaced` follows it with an
    /// `Event::Connection`, so a front-end reacts to the connection the same
    /// way it does for a local engine.
    ///
    /// Unread counts belong to this front-end too: a count grows only by
    /// the incoming lines after the last one it already had.
    fn replace_shared(&mut self, other: &AppState) {
        let mut rooms = other.rooms.clone();
        for (name, room) in &mut rooms {
            room.unread = self.rooms.get(name).map_or(0, |own| {
                own.unread + unread_after(&room.messages, own.messages.back())
            });
        }
        // Before the first snapshot this front-end has seen nothing, and
        // old chats shouldn't all light up. After it, a chat it doesn't have
        // started (or was reopened) while it was away.
        let first = self.settings.is_none();
        let mut private_chats = other.private_chats.clone();
        for (username, chat) in &mut private_chats {
            chat.unread = match self.private_chats.get(username) {
                Some(own) => own.unread + unread_after(&chat.messages, own.messages.back()),
                None if first => 0,
                None => unread_after(&chat.messages, None),
            };
        }
        let searches = std::mem::take(&mut self.searches);
        let browses = std::mem::take(&mut self.browses);
        let user_infos = std::mem::take(&mut self.user_infos);
        let user_info_failures = std::mem::take(&mut self.user_info_failures);
        let connection = self.connection.clone();
        *self = other.clone();
        self.rooms = rooms;
        self.private_chats = private_chats;
        self.searches = searches;
        self.browses = browses;
        self.user_infos = user_infos;
        self.user_info_failures = user_info_failures;
        self.connection = connection;
    }

    /// The part of the state every front-end shares, as a daemon sends it to
    /// a front-end that attaches. Tabs a front-end opened itself are left out.
    #[must_use]
    ///
    /// Unread counts are zero: only a front-end knows what its user read.
    pub fn shared(&self) -> AppState {
        let mut shared = AppState {
            searches: Vec::new(),
            browses: BTreeMap::new(),
            user_infos: HashMap::new(),
            user_info_failures: HashMap::new(),
            ..self.clone()
        };
        for room in shared.rooms.values_mut() {
            room.unread = 0;
        }
        for chat in shared.private_chats.values_mut() {
            chat.unread = 0;
        }
        shared
    }

    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Connection(connection) => {
                if *connection == ConnectionState::Connecting {
                    self.logged_in_elsewhere = false;
                }
                // Offline we are in no room. The tabs and their chat stay;
                // rejoining after the next login fills the members again.
                if matches!(
                    connection,
                    ConnectionState::Disconnected { .. } | ConnectionState::Reconnecting { .. }
                ) {
                    for room in self.rooms.values_mut() {
                        room.members.clear();
                        room.joined = false;
                    }
                }
                self.connection = connection.clone();
            }
            Event::LoggedInElsewhere => self.logged_in_elsewhere = true,
            Event::Port(port) => self.port = port.clone(),
            Event::PortCheck(check) => self.port_check.clone_from(check),
            Event::SearchResults { id, results } => {
                if let Some(tab) = self.searches.iter_mut().find(|tab| tab.id == *id) {
                    tab.results.extend(results.iter().cloned());
                }
            }
            Event::TransferUpdated(transfer) => {
                self.transfers.insert(transfer.id, transfer.clone());
            }
            Event::TransferRemoved(id) => {
                self.transfers.remove(id);
            }
            Event::BrowseResult { username, folders } => {
                self.browses
                    .insert(username.clone(), BrowseState::Loaded(folders.clone()));
            }
            Event::BrowseFailed { username, reason } => {
                self.browses
                    .insert(username.clone(), BrowseState::Failed(reason.clone()));
            }
            Event::UserInfo { username, info } => {
                self.user_info_failures.remove(username);
                self.user_infos.insert(username.clone(), info.clone());
            }
            Event::UserInfoFailed { username, reason } => {
                self.user_info_failures
                    .insert(username.clone(), reason.clone());
            }
            Event::UserStatus {
                username,
                status,
                privileged,
            } => {
                let presence = self
                    .users
                    .entry(username.clone())
                    .or_insert_with(|| UserPresence {
                        status: *status,
                        privileged: *privileged,
                        stats: None,
                    });
                presence.status = *status;
                presence.privileged = *privileged;
            }
            Event::UserStats { username, stats } => {
                self.users
                    .entry(username.clone())
                    .or_insert_with(|| UserPresence {
                        status: UserStatus::Online,
                        privileged: false,
                        stats: None,
                    })
                    .stats = Some(*stats);
            }
            Event::PrivateMessage { username, line } => {
                let chat = self.private_chats.entry(username.clone()).or_default();
                if line.incoming && line.is_shown() {
                    chat.unread += 1;
                }
                push_capped(&mut chat.messages, line.clone(), MAX_CHAT_LINES);
            }
            Event::RoomList(rooms) => self.room_list.clone_from(rooms),
            Event::RoomJoined { room, members } => {
                let room = self.rooms.entry(room.clone()).or_default();
                room.members.clone_from(members);
                room.joined = true;
            }
            Event::RoomLeft(room) => {
                self.rooms.remove(room);
            }
            Event::RoomMessage { room, line } => {
                let room = self.rooms.entry(room.clone()).or_default();
                if line.incoming && line.is_shown() {
                    room.unread += 1;
                }
                push_capped(&mut room.messages, line.clone(), MAX_CHAT_LINES);
            }
            Event::UserJoinedRoom { room, member } => {
                let room = self.rooms.entry(room.clone()).or_default();
                room.members.retain(|m| m.username != member.username);
                room.members.push(member.clone());
            }
            Event::UserLeftRoom { room, username } => {
                if let Some(room) = self.rooms.get_mut(room) {
                    room.members.retain(|m| &m.username != username);
                }
            }
            Event::SharesScanned { folders, files } => self.shared = Some((*folders, *files)),
            Event::SharesBrowsed { .. } => {}
            Event::SettingsChanged(settings) => self.settings = Some((**settings).clone()),
            Event::StateReplaced(state) => self.replace_shared(state),
            // Restored lines were read before, by this front-end or another,
            // so they don't count as unread.
            Event::HistoryRestored {
                rooms,
                private_chats,
                gaps,
            } => {
                for (name, lines) in rooms {
                    prepend_history(
                        &mut self.rooms.entry(name.clone()).or_default().messages,
                        lines,
                    );
                }
                for (username, lines) in private_chats {
                    prepend_history(
                        &mut self
                            .private_chats
                            .entry(username.clone())
                            .or_default()
                            .messages,
                        lines,
                    );
                }
                for gap in gaps {
                    self.add_gap(*gap);
                }
            }
            Event::GapRecorded(gap) => self.add_gap(*gap),
            Event::Notice { level, text } => push_capped(
                &mut self.notices,
                Notice {
                    level: *level,
                    text: text.clone(),
                },
                MAX_NOTICES,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use crate::types::{FileAttributes, UserStats, UserStatus};

    use super::*;
    use crate::api::*;

    fn file(path: &str) -> RemoteFile {
        RemoteFile {
            path: path.into(),
            size: 10,
            attributes: FileAttributes::default(),
        }
    }

    fn line(user: &str, text: &str, incoming: bool) -> ChatLine {
        ChatLine {
            username: user.into(),
            text: text.into(),
            time: SystemTime::UNIX_EPOCH,
            incoming,
        }
    }

    fn transfer(id: u64, state: TransferState) -> Transfer {
        Transfer {
            id: TransferId(id),
            direction: Direction::Download,
            username: "bob".into(),
            file: file("Music\\a.mp3"),
            local_path: "/tmp/a.mp3".into(),
            bytes_done: 0,
            state,
        }
    }

    #[test]
    fn search_results_accumulate_per_search() {
        let mut state = AppState::default();
        state.start_search(SearchId(1), "ambient");
        let result = SearchResult {
            username: "bob".into(),
            file: file("Music\\a.mp3"),
            slot_free: true,
            avg_speed: 1,
            queue_length: 0,
        };
        for _ in 0..2 {
            state.apply(&Event::SearchResults {
                id: SearchId(1),
                results: vec![result.clone()],
            });
        }
        assert_eq!(state.searches[0].query, "ambient");
        assert_eq!(state.searches[0].results.len(), 2);
    }

    #[test]
    fn results_for_closed_search_are_dropped() {
        let mut state = AppState::default();
        state.apply(&Event::SearchResults {
            id: SearchId(9),
            results: Vec::new(),
        });
        assert_eq!(state.searches.len(), 0, "{:?}", state.searches);
    }

    #[test]
    fn transfer_update_replaces_and_remove_deletes() {
        let mut state = AppState::default();
        state.apply(&Event::TransferUpdated(transfer(
            1,
            TransferState::Connecting,
        )));
        state.apply(&Event::TransferUpdated(transfer(
            1,
            TransferState::Completed,
        )));
        assert_eq!(state.transfers.len(), 1);
        assert_eq!(
            state.transfers[&TransferId(1)].state,
            TransferState::Completed
        );
        state.apply(&Event::TransferRemoved(TransferId(1)));
        assert_eq!(state.transfers.len(), 0, "{:?}", state.transfers);
    }

    #[test]
    fn room_lifecycle() {
        let mut state = AppState::default();
        let member = RoomMember {
            username: "carol".into(),
            status: UserStatus::Online,
            stats: UserStats::default(),
        };
        state.apply(&Event::RoomJoined {
            room: "nicotine".into(),
            members: vec![member.clone()],
        });
        state.apply(&Event::UserJoinedRoom {
            room: "nicotine".into(),
            member: RoomMember {
                username: "dave".into(),
                ..member
            },
        });
        state.apply(&Event::RoomMessage {
            room: "nicotine".into(),
            line: line("carol", "hi", true),
        });
        state.apply(&Event::UserLeftRoom {
            room: "nicotine".into(),
            username: "carol".into(),
        });
        let room = &state.rooms["nicotine"];
        assert_eq!(room.members.len(), 1);
        assert_eq!(room.messages.len(), 1);
        assert!(room.joined);
        state.apply(&Event::RoomLeft("nicotine".into()));
        assert_eq!(state.rooms.len(), 0, "{:?}", state.rooms);
    }

    #[test]
    fn signals_between_apps_are_not_unread() {
        let greeting = "!SS1!eNqrVipQsqpWylayUspIzcnJV9JRSixTsrI0qdVRAtKGOkolQCmlWgDnuArB";
        let line = |text: &str| ChatLine {
            username: "erin".into(),
            text: text.into(),
            time: SystemTime::UNIX_EPOCH,
            incoming: true,
        };
        let mut state = AppState::default();
        for text in [greeting, "/me waves"] {
            state.apply(&Event::RoomMessage {
                room: "jazz".into(),
                line: line(text),
            });
            state.apply(&Event::PrivateMessage {
                username: "erin".into(),
                line: line(text),
            });
        }
        assert_eq!(state.rooms["jazz"].unread, 1);
        assert_eq!(state.private_chats["erin"].unread, 1);
        assert_eq!(unread_after(&state.rooms["jazz"].messages, None), 1);
    }

    #[test]
    fn a_room_member_is_known_before_the_server_is_asked() {
        let stats = UserStats {
            avg_speed: 5,
            upload_num: 1,
            unknown: 0,
            files: 12,
            dirs: 3,
        };
        let mut app = AppState::default();
        for room in ["vinyl", "jazz"] {
            app.apply(&Event::RoomJoined {
                room: room.into(),
                members: vec![RoomMember {
                    username: "erin".into(),
                    status: UserStatus::Away,
                    stats,
                }],
            });
        }
        assert_eq!(app.rooms_with("erin"), ["jazz", "vinyl"]);
        let known = app.known_user("erin").unwrap();
        assert_eq!((known.status, known.stats), (UserStatus::Away, Some(stats)));
        app.apply(&Event::UserStatus {
            username: "erin".into(),
            status: UserStatus::Online,
            privileged: true,
        });
        let known = app.known_user("erin").unwrap();
        assert_eq!(known.status, UserStatus::Online);
        assert!(known.privileged);
        assert_eq!(known.stats, Some(stats));
        assert_eq!(app.known_user("nobody"), None);
    }

    #[test]
    fn private_messages_group_by_user_and_count_unread() {
        let mut state = AppState::default();
        state.apply(&Event::PrivateMessage {
            username: "erin".into(),
            line: line("erin", "hey", true),
        });
        state.apply(&Event::PrivateMessage {
            username: "erin".into(),
            line: line("me", "yo", false),
        });
        let chat = &state.private_chats["erin"];
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.unread, 1);
        state.mark_private_chat_read("erin");
        assert_eq!(state.private_chats["erin"].unread, 0);
    }

    #[test]
    fn chat_history_is_capped() {
        let mut state = AppState::default();
        for i in 0..(MAX_CHAT_LINES + 10) {
            state.apply(&Event::RoomMessage {
                room: "r".into(),
                line: line("x", &i.to_string(), true),
            });
        }
        let messages = &state.rooms["r"].messages;
        assert_eq!(messages.len(), MAX_CHAT_LINES);
        assert_eq!(
            messages.back().unwrap().text,
            (MAX_CHAT_LINES + 9).to_string()
        );
    }

    #[test]
    fn closing_a_private_chat_or_browse_forgets_it() {
        let mut state = AppState::default();
        state.apply(&Event::PrivateMessage {
            username: "erin".into(),
            line: line("erin", "hey", true),
        });
        state.start_browse("erin");
        state.close_private_chat("erin");
        state.close_browse("erin");
        assert!(state.private_chats.is_empty(), "{:?}", state.private_chats);
        assert!(state.browses.is_empty(), "{:?}", state.browses);
    }

    #[test]
    fn losing_the_connection_empties_rooms_but_keeps_their_chat() {
        let mut state = AppState::default();
        state.apply(&Event::RoomJoined {
            room: "nicotine".into(),
            members: vec![RoomMember {
                username: "carol".into(),
                status: UserStatus::Online,
                stats: UserStats::default(),
            }],
        });
        state.apply(&Event::RoomMessage {
            room: "nicotine".into(),
            line: line("carol", "hi", true),
        });
        state.apply(&Event::Connection(ConnectionState::Disconnected {
            reason: None,
        }));
        let room = &state.rooms["nicotine"];
        assert!(room.members.is_empty(), "{:?}", room.members);
        assert!(!room.joined, "offline we are in no room");
        assert_eq!(room.messages.len(), 1);
    }

    #[test]
    fn connecting_again_clears_logged_in_elsewhere() {
        let mut state = AppState::default();
        state.apply(&Event::LoggedInElsewhere);
        assert!(state.logged_in_elsewhere);
        state.apply(&Event::Connection(ConnectionState::Connecting));
        assert!(!state.logged_in_elsewhere);
    }

    #[test]
    fn replacing_the_state_keeps_this_front_ends_own_tabs() {
        let mut daemon = AppState::default();
        daemon.apply(&Event::TransferUpdated(transfer(
            1,
            TransferState::Completed,
        )));
        daemon.apply(&Event::Connection(ConnectionState::Connecting));
        let mut state = AppState::default();
        state.start_search(SearchId(7), "air");
        state.start_browse("bob");
        state.apply(&Event::TransferUpdated(transfer(
            2,
            TransferState::Completed,
        )));

        state.apply(&Event::StateReplaced(Box::new(daemon.shared())));
        assert_eq!(
            state.transfers.keys().copied().collect::<Vec<_>>(),
            vec![TransferId(1)]
        );
        assert_eq!(state.searches.len(), 1);
        assert!(state.browses.contains_key("bob"));
        assert_eq!(
            state.connection,
            ConnectionState::Disconnected { reason: None },
            "the connection arrives as its own event"
        );
    }

    #[test]
    fn replacing_the_state_keeps_what_this_front_end_read() {
        let said = |text: &str, incoming| line("bob", text, incoming);
        let chat = |lines: &[(&str, bool)], unread| PrivateChat {
            messages: lines
                .iter()
                .map(|&(text, incoming)| said(text, incoming))
                .collect(),
            unread,
        };
        let mut daemon = AppState::default();
        daemon.private_chats.insert(
            "bob".into(),
            chat(&[("a", true), ("b", false), ("c", true), ("d", false)], 2),
        );
        daemon
            .private_chats
            .insert("new".into(), chat(&[("x", true), ("y", false)], 1));
        daemon.rooms.insert(
            "jazz".into(),
            Room {
                messages: [said("1", true), said("2", true), said("3", false)].into(),
                unread: 900,
                ..Room::default()
            },
        );
        let shared = daemon.shared();
        assert!(shared.private_chats.values().all(|chat| chat.unread == 0));
        assert!(shared.rooms.values().all(|room| room.unread == 0));

        let mut state = AppState::default();
        state
            .private_chats
            .insert("bob".into(), chat(&[("a", true), ("b", false)], 0));
        state.rooms.insert(
            "jazz".into(),
            Room {
                messages: [said("1", true)].into(),
                unread: 1,
                ..Room::default()
            },
        );
        state.apply(&Event::StateReplaced(Box::new(shared)));
        assert_eq!(
            state.private_chats["bob"].unread, 1,
            "only incoming lines count"
        );
        assert_eq!(state.private_chats["bob"].messages.len(), 4);
        assert_eq!(state.private_chats["new"].unread, 0, "the first snapshot");
        assert_eq!(state.rooms["jazz"].unread, 2);

        let mut resynced = AppState {
            settings: Some(Settings::default()),
            ..AppState::default()
        };
        resynced.apply(&Event::StateReplaced(Box::new(daemon.shared())));
        assert_eq!(
            resynced.private_chats["new"].unread, 1,
            "a chat that started while away"
        );
    }

    fn gap(from: u64, to: u64) -> Gap {
        Gap {
            from: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(from),
            to: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(to),
            reason: GapReason::DaemonDown,
        }
    }

    #[test]
    fn restored_history_goes_before_new_lines_and_is_read() {
        let mut state = AppState::default();
        state.apply(&Event::RoomMessage {
            room: "jazz".into(),
            line: line("carol", "new", true),
        });
        state.apply(&Event::HistoryRestored {
            rooms: [
                ("jazz".into(), vec![line("carol", "old", true)]),
                ("quiet".into(), Vec::new()),
            ]
            .into(),
            private_chats: [("erin".into(), vec![line("erin", "hey", true)])].into(),
            gaps: vec![gap(20, 30), gap(5, 10)],
        });
        let jazz = &state.rooms["jazz"];
        assert_eq!(
            jazz.messages
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            ["old", "new"]
        );
        assert_eq!(jazz.unread, 1);
        assert!(state.rooms.contains_key("quiet"), "a room it was in");
        assert!(
            !state.rooms["quiet"].joined && !jazz.joined,
            "restored rooms aren't joined until the server says so"
        );
        assert_eq!(state.private_chats["erin"].unread, 0);
        assert_eq!(state.gaps, [gap(5, 10), gap(20, 30)]);
    }

    #[test]
    fn gaps_stay_in_order_without_repeats_and_are_capped() {
        let mut state = AppState::default();
        state.apply(&Event::GapRecorded(gap(50, 60)));
        state.apply(&Event::GapRecorded(gap(10, 20)));
        state.apply(&Event::GapRecorded(gap(50, 60)));
        assert_eq!(state.gaps, [gap(10, 20), gap(50, 60)]);
        for start in 100..(100 + MAX_GAPS as u64) {
            state.apply(&Event::GapRecorded(gap(start, start + 1)));
        }
        assert_eq!(state.gaps.len(), MAX_GAPS);
        assert_eq!(
            state.gaps.front(),
            Some(&gap(100, 101)),
            "the oldest went first"
        );
    }

    #[test]
    fn connection_and_notices_are_tracked() {
        let mut state = AppState::default();
        state.apply(&Event::Connection(ConnectionState::LoggedIn {
            username: "me".into(),
            motd: String::new(),
        }));
        state.apply(&Event::Notice {
            level: NoticeLevel::Info,
            text: "hello".into(),
        });
        assert!(state.is_logged_in());
        assert_eq!(state.notices.len(), 1);
    }
}
