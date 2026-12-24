//! The form for running Seek on a `seekd` elsewhere: its address and access
//! token, a pairing link in place of the address, or a saved server.

use crossterm::event::{KeyCode, KeyEvent};
use slsk_config::servers::SavedServer;
use slsk_core::remote::PairingLink;

use super::settings::ServerList;
use crate::widgets::text_field::TextField;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectFocus {
    Address,
    Token,
    Connect,
    /// A row of [`ConnectForm::places`].
    Place(usize),
}

/// Where Seek can run without typing anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    ThisComputer,
    Server(SavedServer),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectAction {
    Close,
    /// Check that this server answers, then switch to it.
    Try(PairingLink),
    Switch(Place),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectForm {
    pub address: TextField,
    pub token: TextField,
    pub focus: ConnectFocus,
    pub places: Vec<Place>,
    pub error: Option<String>,
    /// The server being tried.
    pub trying: Option<PairingLink>,
    current: Option<String>,
}

impl ConnectForm {
    /// Lists everywhere but the place Seek runs now.
    #[must_use]
    pub fn new(list: &ServerList) -> Self {
        let this_computer = list.current.is_some().then_some(Place::ThisComputer);
        let servers = list
            .servers
            .iter()
            .filter(|server| list.current.as_ref() != Some(&server.url))
            .cloned()
            .map(Place::Server);
        Self {
            address: TextField::default(),
            token: TextField::default(),
            focus: ConnectFocus::Address,
            places: this_computer.into_iter().chain(servers).collect(),
            error: None,
            trying: None,
            current: list.current.clone(),
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<ConnectAction> {
        if key.code == KeyCode::Esc {
            return Some(ConnectAction::Close);
        }
        if self.trying.is_some() {
            return None;
        }
        match key.code {
            KeyCode::Enter => return self.submit(),
            KeyCode::Tab | KeyCode::Down => self.step(1),
            KeyCode::BackTab | KeyCode::Up => self.step(self.stops() - 1),
            _ => match self.focus {
                ConnectFocus::Address => {
                    self.address.handle_key(key);
                }
                ConnectFocus::Token => {
                    self.token.handle_key(key);
                }
                ConnectFocus::Connect | ConnectFocus::Place(_) => {}
            },
        }
        None
    }

    fn submit(&mut self) -> Option<ConnectAction> {
        if let ConnectFocus::Place(index) = self.focus {
            return self.places.get(index).cloned().map(ConnectAction::Switch);
        }
        match PairingLink::from_typed(self.address.value(), self.token.value()) {
            Ok(link) if self.current.as_ref() == Some(&link.url) => {
                self.error = Some("Seek is already connected to this server.".into());
                None
            }
            Ok(link) => {
                self.error = None;
                self.trying = Some(link.clone());
                Some(ConnectAction::Try(link))
            }
            Err(error) => {
                self.failed(&error.to_string());
                None
            }
        }
    }

    pub fn failed(&mut self, error: &str) {
        self.trying = None;
        let error = error.trim_end_matches('.');
        self.error = Some(format!("That didn't work: {error}."));
    }

    fn stops(&self) -> usize {
        3 + self.places.len()
    }

    fn step(&mut self, by: usize) {
        let at = match self.focus {
            ConnectFocus::Address => 0,
            ConnectFocus::Token => 1,
            ConnectFocus::Connect => 2,
            ConnectFocus::Place(index) => 3 + index,
        };
        self.focus = match (at + by) % self.stops() {
            0 => ConnectFocus::Address,
            1 => ConnectFocus::Token,
            2 => ConnectFocus::Connect,
            place => ConnectFocus::Place(place - 3),
        };
    }
}
