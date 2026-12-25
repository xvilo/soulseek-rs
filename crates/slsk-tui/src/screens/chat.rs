//! Private conversations: a list of people on the left, the conversation
//! on the right.

use crossterm::event::{KeyCode, KeyEvent};
use slsk_core::api::Command;
use slsk_core::emoji::replace_codes;

use crate::app::{Action, Context};
use crate::screens::list::move_with_arrows;
use crate::widgets::text_field::TextField;

pub const KEYS: &[(&str, &str)] = &[
    ("↑ ↓", "Choose a conversation"),
    ("Enter", "Write a message"),
    ("n", "Start a conversation"),
    ("b", "Browse the user's files"),
    ("x", "Close the conversation"),
    ("PgUp PgDn", "Scroll the messages"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatFocus {
    List,
    Message,
    NewConversation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatScreen {
    pub selected: Option<String>,
    pub focus: ChatFocus,
    pub message: TextField,
    pub new_conversation: TextField,
    /// Lines scrolled up from the newest message.
    pub scroll: usize,
}

impl Default for ChatScreen {
    fn default() -> Self {
        Self {
            selected: None,
            focus: ChatFocus::List,
            message: TextField::default(),
            new_conversation: TextField::default(),
            scroll: 0,
        }
    }
}

impl ChatScreen {
    #[must_use]
    pub fn is_typing(&self) -> bool {
        self.focus != ChatFocus::List
    }

    pub fn open(&mut self, username: &str) {
        self.selected = Some(username.to_owned());
        self.focus = ChatFocus::Message;
        self.scroll = 0;
    }

    /// The selected conversation, falling back to the first one when the
    /// selection is gone or was never made.
    #[must_use]
    pub fn current<'a>(&self, names: &[&'a str]) -> Option<&'a str> {
        self.selected
            .as_deref()
            .and_then(|selected| names.iter().find(|name| **name == selected))
            .or_else(|| names.first())
            .copied()
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) {
        let names: Vec<String> = cx.state.private_chats.keys().cloned().collect();
        let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let current = self.current(&name_refs).map(str::to_owned);
        let most_scroll = current
            .as_ref()
            .and_then(|name| cx.state.private_chats.get(name))
            .map_or(0, |chat| chat.messages.len());
        match self.focus {
            ChatFocus::NewConversation => match key.code {
                KeyCode::Enter => {
                    let username = self.new_conversation.value().trim().to_owned();
                    self.new_conversation.clear();
                    if username.is_empty() {
                        self.focus = ChatFocus::List;
                    } else {
                        cx.state.private_chats.entry(username.clone()).or_default();
                        self.open(&username);
                    }
                }
                KeyCode::Esc => self.focus = ChatFocus::List,
                _ => {
                    self.new_conversation.handle_key(key);
                }
            },
            ChatFocus::Message => match key.code {
                KeyCode::Esc | KeyCode::Tab => self.focus = ChatFocus::List,
                KeyCode::Enter => {
                    let text = replace_codes(self.message.value().trim());
                    if let Some(username) = current
                        && !text.is_empty()
                    {
                        cx.send(Command::SendPrivateMessage { username, text });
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
            ChatFocus::List => {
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
                    KeyCode::Char('n') => self.focus = ChatFocus::NewConversation,
                    KeyCode::Enter | KeyCode::Tab | KeyCode::Char('i') if current.is_some() => {
                        self.focus = ChatFocus::Message;
                    }
                    KeyCode::PageUp => self.scroll = (self.scroll + 5).min(most_scroll),
                    KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(5),
                    KeyCode::Char('b') => {
                        if let Some(username) = current {
                            cx.act(Action::Browse(username));
                        }
                    }
                    KeyCode::Char('x') | KeyCode::Delete => {
                        if let Some(username) = current {
                            cx.state.private_chats.remove(&username);
                            self.selected = None;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
