//! The login form shown until the first successful login.

use crossterm::event::{KeyCode, KeyEvent};

use crate::widgets::text_field::TextField;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginFocus {
    Username,
    Password,
    Remember,
    Connect,
    /// Runs Seek on another computer instead of logging in here.
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    pub remember: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginForm {
    pub username: TextField,
    pub password: TextField,
    pub remember: bool,
    pub focus: LoginFocus,
    pub error: Option<String>,
    prefilled: bool,
}

impl Default for LoginForm {
    fn default() -> Self {
        Self {
            username: TextField::default(),
            password: TextField::default(),
            remember: false,
            focus: LoginFocus::Username,
            error: None,
            prefilled: false,
        }
    }
}

impl LoginForm {
    /// Only the first call has an effect, so a later settings change doesn't
    /// overwrite what the user is typing.
    pub fn prefill(&mut self, username: &str, saved_password: Option<&str>) {
        if self.prefilled {
            return;
        }
        self.prefilled = true;
        self.username.set(username);
        self.remember = saved_password.is_some();
        self.password.set(saved_password.unwrap_or_default());
        self.focus = if username.is_empty() {
            LoginFocus::Username
        } else if self.password.value().is_empty() {
            LoginFocus::Password
        } else {
            LoginFocus::Connect
        };
    }

    #[must_use]
    pub fn is_prefilled(&self) -> bool {
        self.prefilled
    }

    #[must_use]
    pub fn is_typing(&self) -> bool {
        matches!(self.focus, LoginFocus::Username | LoginFocus::Password)
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<LoginRequest> {
        match key.code {
            KeyCode::Enter => return self.submit(),
            KeyCode::Tab | KeyCode::Down => self.focus = self.next_focus(),
            KeyCode::BackTab | KeyCode::Up => self.focus = self.previous_focus(),
            KeyCode::Char(' ') if self.focus == LoginFocus::Remember => {
                self.remember = !self.remember;
            }
            _ => match self.focus {
                LoginFocus::Username => {
                    self.username.handle_key(key);
                }
                LoginFocus::Password => {
                    self.password.handle_key(key);
                }
                LoginFocus::Remember | LoginFocus::Connect | LoginFocus::Server => {}
            },
        }
        None
    }

    fn submit(&mut self) -> Option<LoginRequest> {
        let username = self.username.value().trim();
        if username.is_empty() || self.password.value().is_empty() {
            self.error = Some("Enter a username and password.".into());
            return None;
        }
        self.error = None;
        Some(LoginRequest {
            username: username.to_owned(),
            password: self.password.value().to_owned(),
            remember: self.remember,
        })
    }

    fn next_focus(&self) -> LoginFocus {
        match self.focus {
            LoginFocus::Username => LoginFocus::Password,
            LoginFocus::Password => LoginFocus::Remember,
            LoginFocus::Remember => LoginFocus::Connect,
            LoginFocus::Connect => LoginFocus::Server,
            LoginFocus::Server => LoginFocus::Username,
        }
    }

    fn previous_focus(&self) -> LoginFocus {
        match self.focus {
            LoginFocus::Username => LoginFocus::Server,
            LoginFocus::Password => LoginFocus::Username,
            LoginFocus::Remember => LoginFocus::Password,
            LoginFocus::Connect => LoginFocus::Remember,
            LoginFocus::Server => LoginFocus::Connect,
        }
    }
}
