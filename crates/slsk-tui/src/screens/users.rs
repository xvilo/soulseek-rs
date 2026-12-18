//! Buddies, banned and ignored users. The lists live in the settings; the
//! engine updates them when it handles the add and remove commands.

use crossterm::event::{KeyCode, KeyEvent};
use slsk_config::settings::Users;
use slsk_core::api::Command;

use crate::app::{Action, Context};
use crate::screens::list::move_selection;
use crate::widgets::text_field::TextField;

pub const KEYS: &[(&str, &str)] = &[
    ("Tab", "Buddies, banned, ignored"),
    ("a", "Add someone to the list"),
    ("x", "Remove from the list"),
    ("Enter", "Message the user"),
    ("b", "Browse the user's files"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserList {
    Buddies,
    Banned,
    Ignored,
}

impl UserList {
    pub const ALL: [Self; 3] = [Self::Buddies, Self::Banned, Self::Ignored];

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Buddies => "Buddies",
            Self::Banned => "Banned",
            Self::Ignored => "Ignored",
        }
    }

    #[must_use]
    pub fn names(self, users: &Users) -> &[String] {
        match self {
            Self::Buddies => &users.buddies,
            Self::Banned => &users.banned,
            Self::Ignored => &users.ignored,
        }
    }

    fn add(self, username: String) -> Command {
        match self {
            Self::Buddies => Command::AddBuddy(username),
            Self::Banned => Command::BanUser(username),
            Self::Ignored => Command::IgnoreUser(username),
        }
    }

    fn remove(self, username: String) -> Command {
        match self {
            Self::Buddies => Command::RemoveBuddy(username),
            Self::Banned => Command::UnbanUser(username),
            Self::Ignored => Command::UnignoreUser(username),
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Buddies => Self::Banned,
            Self::Banned => Self::Ignored,
            Self::Ignored => Self::Buddies,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsersScreen {
    pub list: UserList,
    pub selected: usize,
    /// Set while typing a name to add.
    pub adding: Option<TextField>,
}

impl Default for UsersScreen {
    fn default() -> Self {
        Self {
            list: UserList::Buddies,
            selected: 0,
            adding: None,
        }
    }
}

impl UsersScreen {
    #[must_use]
    pub fn is_typing(&self) -> bool {
        self.adding.is_some()
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) {
        if let Some(field) = &mut self.adding {
            match key.code {
                KeyCode::Enter => {
                    let username = field.value().trim().to_owned();
                    if !username.is_empty() {
                        cx.send(self.list.add(username));
                    }
                    self.adding = None;
                }
                KeyCode::Esc => self.adding = None,
                _ => {
                    field.handle_key(key);
                }
            }
            return;
        }
        let names: Vec<String> = cx
            .state
            .settings
            .as_ref()
            .map_or_else(Vec::new, |settings| {
                self.list.names(&settings.users).to_vec()
            });
        if move_selection(&mut self.selected, names.len(), key.code) {
            return;
        }
        let selected = names.get(self.selected).cloned();
        match (key.code, selected) {
            (KeyCode::Tab, _) => {
                self.list = self.list.next();
                self.selected = 0;
            }
            (KeyCode::Char('a'), _) => self.adding = Some(TextField::default()),
            (KeyCode::Char('x') | KeyCode::Delete, Some(username)) => {
                cx.send(self.list.remove(username));
            }
            (KeyCode::Enter | KeyCode::Char('m'), Some(username)) => {
                cx.act(Action::OpenPrivateChat(username));
            }
            (KeyCode::Char('b'), Some(username)) => cx.act(Action::Browse(username)),
            _ => {}
        }
    }
}
