mod common;

use std::sync::Arc;

use common::Harness;
use crossterm::event::{KeyCode, KeyModifiers};
use slsk_config::credentials::{CredentialStore, MemoryStore};
use slsk_core::api::{Command, ConnectionState, Event};

#[test]
fn login_screen_prefills_username_and_saved_password() {
    let credentials = Arc::new(MemoryStore::default());
    credentials.set_password("xvilo", "hunter2").unwrap();
    let mut harness = Harness::with_credentials(credentials);
    insta::assert_snapshot!(harness.render(80, 24));
}

#[test]
fn enter_connects_with_typed_credentials() {
    let mut harness = Harness::new();
    harness.type_text("secret");
    harness.key(KeyCode::Enter);
    assert_eq!(
        harness.sent(),
        vec![Command::Connect {
            username: "xvilo".into(),
            password: "secret".into()
        }]
    );
}

#[test]
fn empty_password_is_refused_with_a_hint() {
    let mut harness = Harness::new();
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![]);
    assert!(harness.screen().contains("Enter a username and password"));
}

#[test]
fn letters_go_to_the_field_not_to_global_keys() {
    let mut harness = Harness::new();
    harness.key(KeyCode::BackTab);
    harness.key_with(KeyCode::Char('u'), KeyModifiers::CONTROL);
    harness.type_text("q?");
    assert!(!harness.app.should_quit());
    assert!(harness.screen().contains("q?"));
}

#[test]
fn successful_login_remembers_password_and_username() {
    let mut harness = Harness::new();
    harness.key(KeyCode::BackTab);
    harness.key_with(KeyCode::Char('u'), KeyModifiers::CONTROL);
    harness.type_text("newname");
    harness.key(KeyCode::Tab);
    harness.type_text("pw");
    harness.key(KeyCode::Tab);
    harness.char(' ');
    harness.key(KeyCode::Enter);
    harness.sent();
    harness.event(Event::Connection(ConnectionState::Connecting));
    harness.event(Event::Connection(ConnectionState::LoggedIn {
        username: "newname".into(),
        motd: String::new(),
    }));
    assert_eq!(
        harness.credentials.password("newname").unwrap().as_deref(),
        Some("pw")
    );
    let updated = harness
        .sent()
        .into_iter()
        .find_map(|command| match command {
            Command::UpdateSettings(settings) => Some(settings),
            _ => None,
        });
    assert_eq!(updated.unwrap().account.username, "newname");
}

#[test]
fn unchecked_remember_forgets_the_saved_password() {
    let credentials = Arc::new(MemoryStore::default());
    credentials.set_password("xvilo", "old").unwrap();
    let mut harness = Harness::with_credentials(credentials);
    harness.key(KeyCode::BackTab);
    harness.char(' ');
    harness.key(KeyCode::Enter);
    harness.event(Event::Connection(ConnectionState::LoggedIn {
        username: "xvilo".into(),
        motd: String::new(),
    }));
    assert_eq!(harness.credentials.password("xvilo").unwrap(), None);
}

#[test]
fn connecting_state_is_shown() {
    let mut harness = Harness::new();
    harness.event(Event::Connection(ConnectionState::Connecting));
    insta::assert_snapshot!(harness.render(80, 24));
}

#[test]
fn disconnect_reason_is_shown() {
    let mut harness = Harness::new();
    harness.event(Event::Connection(ConnectionState::Disconnected {
        reason: Some("Wrong password".into()),
    }));
    assert!(harness.screen().contains("Wrong password"));
}

#[test]
fn reconnecting_before_first_login_stays_on_login_screen() {
    let mut harness = Harness::new();
    harness.event(Event::Connection(ConnectionState::Reconnecting {
        retry_in_secs: 10,
        reason: "Connection refused".into(),
    }));
    let screen = harness.screen();
    assert!(screen.contains("Connection refused"), "{screen}");
    assert!(screen.contains("10 s"), "{screen}");
}

#[test]
fn logged_in_elsewhere_returns_to_login_with_explanation() {
    let mut harness = Harness::logged_in();
    harness.event(Event::LoggedInElsewhere);
    harness.event(Event::Connection(ConnectionState::Disconnected {
        reason: None,
    }));
    let screen = harness.screen();
    assert!(screen.contains("logged in from somewhere else"), "{screen}");
}

/// Counts lookups, because each one is a Keychain call that may prompt.
#[derive(Default)]
struct CountingStore {
    lookups: std::sync::atomic::AtomicUsize,
}

impl CredentialStore for CountingStore {
    fn password(
        &self,
        _: &str,
    ) -> Result<Option<String>, slsk_config::credentials::CredentialError> {
        self.lookups
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(None)
    }

    fn set_password(
        &self,
        _: &str,
        _: &str,
    ) -> Result<(), slsk_config::credentials::CredentialError> {
        Ok(())
    }

    fn delete_password(&self, _: &str) -> Result<(), slsk_config::credentials::CredentialError> {
        Ok(())
    }
}

#[test]
fn the_keychain_is_read_once_not_on_every_settings_change() {
    let detached = slsk_core::Client::detached();
    let store = Arc::new(CountingStore::default());
    let (themes, _) = slsk_config::theme::ThemeLibrary::load(std::path::Path::new("/nonexistent"));
    let mut app = slsk_tui::app::App::new(
        detached.client,
        store.clone(),
        themes,
        slsk_tui::theme::ColorMode::TrueColor,
        chrono::FixedOffset::east_opt(0).unwrap(),
    );
    for _ in 0..3 {
        app.handle_event(&Event::SettingsChanged(Box::new(common::settings())));
    }
    assert_eq!(store.lookups.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn q_quits_from_the_login_buttons_and_the_card_says_how() {
    let credentials = Arc::new(MemoryStore::default());
    credentials.set_password("xvilo", "pw").unwrap();
    let mut harness = Harness::with_credentials(credentials);
    assert!(harness.screen().contains("Ctrl+C to quit"));
    harness.char('q');
    assert!(harness.app.should_quit());
}
