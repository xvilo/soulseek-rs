//! Drives an `App` the way the terminal would: scripted engine events in,
//! key presses in, commands and rendered screens out.

// Each test file uses a different part of the harness, and tests read
// better passing events by value.
#![allow(dead_code, clippy::needless_pass_by_value)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::FixedOffset;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use slsk_config::credentials::MemoryStore;
use slsk_config::settings::{Notifications, Settings};
use slsk_config::theme::ThemeLibrary;
use slsk_core::Client;
use slsk_core::api::{Command, ConnectionState, Event};
use slsk_tui::app::App;
use slsk_tui::theme::ColorMode;
use tokio::sync::mpsc::UnboundedReceiver;

pub struct Harness {
    pub app: App,
    pub commands: UnboundedReceiver<Command>,
    pub credentials: Arc<MemoryStore>,
}

pub fn settings() -> Settings {
    let mut settings = Settings::default();
    settings.account.username = "xvilo".into();
    settings.downloads.folder = "/Users/me/Downloads/Seek".into();
    settings.downloads.incomplete_folder = "/Users/me/.seek/incomplete".into();
    settings.shares.folders = vec!["/Users/me/Music".into()];
    // Notices for alerts would cover other screens' snapshots; the tests
    // about alerts turn them on.
    settings.notifications.private_messages = false;
    settings.notifications.mentions = false;
    settings.notifications.browses = false;
    settings.notifications.downloads = false;
    settings
}

pub fn with_notifications() -> Settings {
    let mut settings = settings();
    settings.notifications = Notifications::default();
    settings
}

/// Chat lines in tests are stamped relative to this, at 20:15 UTC.
pub fn at_minute(minute: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(20 * 3600 + 15 * 60 + minute * 60)
}

impl Harness {
    pub fn new() -> Self {
        let credentials = Arc::new(MemoryStore::default());
        Self::with_credentials(credentials)
    }

    pub fn with_credentials(credentials: Arc<MemoryStore>) -> Self {
        let detached = Client::detached();
        let (themes, _) = ThemeLibrary::load(Path::new("/nonexistent/seek-themes"));
        let app = App::new(
            detached.client,
            credentials.clone(),
            themes,
            ColorMode::TrueColor,
            FixedOffset::east_opt(0).unwrap(),
        );
        let mut harness = Self {
            app,
            commands: detached.commands,
            credentials,
        };
        harness.event(Event::SettingsChanged(Box::new(settings())));
        harness
    }

    /// Settings arrive, then a login succeeds, as after a normal start.
    pub fn logged_in() -> Self {
        let mut harness = Self::new();
        harness.event(Event::Connection(ConnectionState::LoggedIn {
            username: "xvilo".into(),
            motd: "Welcome to Soulseek".into(),
        }));
        harness.sent();
        harness
    }

    pub fn event(&mut self, event: Event) {
        self.app.handle_event(&event);
    }

    pub fn key(&mut self, code: KeyCode) {
        self.app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    pub fn key_with(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        self.app.handle_key(KeyEvent::new(code, modifiers));
    }

    pub fn char(&mut self, c: char) {
        self.key(KeyCode::Char(c));
    }

    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.char(c);
        }
    }

    /// Every command the app has sent since the last call.
    pub fn sent(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        while let Ok(command) = self.commands.try_recv() {
            commands.push(command);
        }
        commands
    }

    pub fn render(&mut self, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| slsk_tui::ui::draw(frame, &mut self.app))
            .unwrap();
        terminal.backend().to_string()
    }

    /// The background colour of one cell, to check which theme is drawn.
    pub fn background_at(&mut self, x: u16, y: u16) -> ratatui::style::Color {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal
            .draw(|frame| slsk_tui::ui::draw(frame, &mut self.app))
            .unwrap();
        terminal.backend().buffer()[(x, y)].bg
    }

    pub fn screen(&mut self) -> String {
        self.render(100, 30)
    }

    /// The top line, where the section tabs and their counts are, with
    /// string indexes matching screen columns.
    pub fn tab_bar(&mut self) -> String {
        self.tab_bar_at(100)
    }

    pub fn tab_bar_at(&mut self, width: u16) -> String {
        let screen = self.render(width, 20);
        let line = screen.lines().next().unwrap_or_default();
        line.trim_matches('"').to_owned()
    }
}
