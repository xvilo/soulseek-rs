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
