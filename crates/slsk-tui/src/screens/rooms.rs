//! Chat rooms: the joined rooms and the server's room list on the left,
//! the conversation in the middle, the members on the right.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use slsk_core::api::{Command, RoomSummary};
use slsk_core::emoji::replace_codes;

use crate::app::{Action, Context};
use crate::screens::list::{move_selection, move_with_arrows};
use crate::widgets::text_field::TextField;

pub const KEYS: &[(&str, &str)] = &[
    ("↑ ↓", "Choose a room"),
    ("Enter", "Write a message"),
    ("j", "Show the room list to join one"),
    ("r", "Refresh the room list"),
    ("l", "Leave the room"),
    ("m", "Message a member (in the member list)"),
    ("PgUp PgDn", "Scroll the messages"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomsFocus {
    List,
    Message,
    /// Browsing the server's room list; typing filters it.
    Directory,
    Members,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomsScreen {
    pub selected: Option<String>,
    pub focus: RoomsFocus,
    pub message: TextField,
    pub directory_filter: TextField,
    pub directory_selected: usize,
    pub member_selected: usize,
    pub scroll: usize,
    /// The room we asked to join, so it can be opened when the server
    /// confirms.
    pending_join: Option<String>,
}

impl Default for RoomsScreen {
    fn default() -> Self {
        Self {
            selected: None,
            focus: RoomsFocus::Directory,
            message: TextField::default(),
            directory_filter: TextField::default(),
            directory_selected: 0,
            member_selected: 0,
            scroll: 0,
            pending_join: None,
        }
    }
}

/// The room list as shown: biggest rooms first, narrowed by the filter.
#[must_use]
pub fn directory<'a>(rooms: &'a [RoomSummary], filter: &str) -> Vec<&'a RoomSummary> {
    let filter = filter.trim().to_lowercase();
    let mut shown: Vec<&RoomSummary> = rooms
        .iter()
        .filter(|room| filter.is_empty() || room.name.to_lowercase().contains(&filter))
        .collect();
    shown.sort_by(|a, b| b.user_count.cmp(&a.user_count).then(a.name.cmp(&b.name)));
    shown
}

impl RoomsScreen {
    #[must_use]
    pub fn is_typing(&self) -> bool {
        matches!(self.focus, RoomsFocus::Message | RoomsFocus::Directory)
    }

    #[must_use]
    pub fn current<'a>(&self, names: &[&'a str]) -> Option<&'a str> {
        self.selected
            .as_deref()
            .and_then(|selected| names.iter().find(|name| **name == selected))
            .or_else(|| names.first())
            .copied()
    }

    /// With no rooms left there's nothing to select, so the room list
    /// takes the keys.
    pub fn room_left(&mut self, rooms_left: usize) {
        if rooms_left == 0 {
            self.focus = RoomsFocus::Directory;
            self.selected = None;
        }
    }

    pub fn room_joined(&mut self, room: &str) {
        if self.pending_join.as_deref() == Some(room) {
            self.pending_join = None;
            self.selected = Some(room.to_owned());
            self.focus = RoomsFocus::List;
            self.scroll = 0;
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) {
        let names: Vec<String> = cx.state.rooms.keys().cloned().collect();
        let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let current = self.current(&name_refs).map(str::to_owned);
        if names.is_empty() {
            self.focus = RoomsFocus::Directory;
        }
        let most_scroll = current
            .as_ref()
            .and_then(|room| cx.state.rooms.get(room))
            .map_or(0, |room| room.messages.len());
        match self.focus {
            RoomsFocus::Directory => self.handle_directory_key(key, cx, names.is_empty()),
            RoomsFocus::Message => match key.code {
                KeyCode::Esc | KeyCode::Tab => self.focus = RoomsFocus::List,
                KeyCode::Enter => {
                    let text = replace_codes(self.message.value().trim());
                    if let Some(room) = current
                        && !text.is_empty()
                    {
                        cx.send(Command::SayInRoom { room, text });
                        self.message.clear();
                        self.scroll = 0;
                    }
                }
                KeyCode::PageUp => self.scroll = (self.scroll + 5).min(most_scroll),
                KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(5),
                _ => {
                    self.message.handle_key(key);
                }
            },
            RoomsFocus::Members => {
                let members: Vec<String> = current
                    .as_ref()
                    .and_then(|room| cx.state.rooms.get(room))
                    .map_or_else(Vec::new, |room| sorted_member_names(&room.members));
                if move_selection(&mut self.member_selected, members.len(), key.code) {
                    return;
                }
                let member = members.get(self.member_selected).cloned();
                match (key.code, member) {
                    (KeyCode::Esc | KeyCode::Tab, _) => self.focus = RoomsFocus::List,
                    (KeyCode::Char('m') | KeyCode::Enter, Some(member)) => {
                        cx.act(Action::OpenPrivateChat(member));
                    }
                    (KeyCode::Char('b'), Some(member)) => cx.act(Action::Browse(member)),
                    _ => {}
                }
            }
            RoomsFocus::List => {
                let mut index = current
                    .as_ref()
                    .and_then(|current| names.iter().position(|name| name == current))
                    .unwrap_or(0);
                if move_with_arrows(&mut index, names.len(), key.code) {
                    self.selected = names.get(index).cloned();
                    self.scroll = 0;
                    return;
                }
                match key.code {
                    KeyCode::Enter | KeyCode::Char('i') if current.is_some() => {
                        self.focus = RoomsFocus::Message;
                    }
                    KeyCode::Tab if current.is_some() => {
                        self.member_selected = 0;
                        self.focus = RoomsFocus::Members;
                    }
                    KeyCode::Char('j') => self.open_directory(),
                    KeyCode::Char('r') => cx.send(Command::RefreshRoomList),
                    KeyCode::Char('l') => {
                        if let Some(room) = current {
                            cx.send(Command::LeaveRoom(room));
                        }
                    }
                    KeyCode::PageUp => self.scroll = (self.scroll + 5).min(most_scroll),
                    KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(5),
                    _ => {}
                }
            }
        }
    }

    fn open_directory(&mut self) {
        self.focus = RoomsFocus::Directory;
        self.directory_filter.clear();
        self.directory_selected = 0;
    }

    fn handle_directory_key(&mut self, key: KeyEvent, cx: &mut Context, no_rooms_joined: bool) {
        let shown: Vec<String> = directory(&cx.state.room_list, self.directory_filter.value())
            .into_iter()
            .map(|room| room.name.clone())
            .collect();
        if move_with_arrows(&mut self.directory_selected, shown.len(), key.code) {
            return;
        }
        match key.code {
            KeyCode::Enter => {
                if let Some(room) = shown.get(self.directory_selected) {
                    cx.send(Command::JoinRoom(room.clone()));
                    self.pending_join = Some(room.clone());
                }
            }
            KeyCode::Esc | KeyCode::Tab if !no_rooms_joined => self.focus = RoomsFocus::List,
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                cx.send(Command::RefreshRoomList);
            }
            _ => {
                if self.directory_filter.handle_key(key) {
                    self.directory_selected = 0;
                }
            }
        }
    }
}

/// Members sorted by name, ignoring case, the same order the list shows.
#[must_use]
pub fn sorted_member_names(members: &[slsk_core::api::RoomMember]) -> Vec<String> {
    let mut names: Vec<String> = members
        .iter()
        .map(|member| member.username.clone())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}
