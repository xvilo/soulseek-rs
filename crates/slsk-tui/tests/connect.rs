mod common;

use std::sync::Arc;

use common::Harness;
use crossterm::event::KeyCode;
use slsk_config::credentials::MemoryStore;
use slsk_config::paths::Paths;
use slsk_config::servers::Servers;
use slsk_core::remote::{PairingLink, save_server};
use slsk_tui::app::ServerFiles;

const HOME: &str = "seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=abc&name=Home";
const URL: &str = "wss://seek.example.com/api/ws";

fn at_login(saved: &[&str], current: Option<&str>) -> (Harness, ServerFiles, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let files = ServerFiles {
        paths: Paths::under(root.path()),
        tokens: Arc::new(MemoryStore::default()),
    };
    for link in saved {
        let link = PairingLink::parse(link).unwrap();
        save_server(&files, &link).0.unwrap();
    }
    let mut harness = Harness::new();
    harness
        .app
        .enable_servers(files.clone(), current.map(str::to_owned));
    (harness, files, root)
}

/// From the password field, where the login form starts.
fn open_form(harness: &mut Harness) {
    for _ in 0..3 {
        harness.key(KeyCode::Tab);
    }
    harness.key(KeyCode::Enter);
    assert!(harness.screen().contains("Address or pairing link"));
}

fn type_server(harness: &mut Harness, address: &str, token: &str) {
    harness.type_text(address);
    harness.key(KeyCode::Tab);
    harness.type_text(token);
    harness.key(KeyCode::Enter);
}

fn relaunched(harness: &mut Harness) -> Option<Vec<String>> {
    harness.app.take_relaunch()
}

fn server_args(url: &str) -> Vec<String> {
    vec!["--server".to_owned(), url.to_owned()]
}

#[test]
fn a_server_is_reached_from_the_login_screen() {
    let (mut harness, files, _root) = at_login(&[], None);
    open_form(&mut harness);
    type_server(&mut harness, "seek.example.com", "abc");
    let link = harness.app.take_connect_request().unwrap();
    assert_eq!((link.url.as_str(), link.token.as_str()), (URL, "abc"));
    assert!(harness.app.take_connect_request().is_none());
    assert!(harness.screen().contains("Connecting…"));
    assert_eq!(Servers::load(&files.paths).servers, []);

    harness.app.connect_tried(&link, Ok(()));
    assert_eq!(Servers::load(&files.paths).servers[0].url, URL);
    assert!(harness.app.should_quit());
    assert_eq!(relaunched(&mut harness), Some(server_args(URL)));
}

#[test]
fn a_pairing_link_needs_no_token() {
    let (mut harness, _files, _root) = at_login(&[], None);
    open_form(&mut harness);
    type_server(&mut harness, HOME, "");
    let link = harness.app.take_connect_request().unwrap();
    assert_eq!(link.token, "abc");
}

#[test]
fn a_refused_server_shows_why_and_saves_nothing() {
    let (mut harness, files, _root) = at_login(&[], None);
    open_form(&mut harness);
    type_server(&mut harness, "not an address", "abc");
    assert!(harness.app.take_connect_request().is_none());
    assert!(harness.screen().contains("That didn't work"));

    harness.key(KeyCode::Esc);
    harness.key(KeyCode::Enter);
    type_server(&mut harness, "seek.example.com", "wrong");
    let link = harness.app.take_connect_request().unwrap();
    harness
        .app
        .connect_tried(&link, Err("seekd refused the token.".into()));
    let screen = harness.screen();
    assert!(screen.contains("seekd refused the token. "), "{screen}");
    assert_eq!(Servers::load(&files.paths).servers, []);
    assert!(!harness.app.should_quit());
}

#[test]
fn leaving_the_form_ignores_a_late_answer() {
    let (mut harness, files, _root) = at_login(&[], None);
    open_form(&mut harness);
    type_server(&mut harness, "seek.example.com", "abc");
    let link = harness.app.take_connect_request().unwrap();
    harness.key(KeyCode::Esc);
    harness.app.connect_tried(&link, Ok(()));
    assert_eq!(Servers::load(&files.paths).servers, []);
    assert!(!harness.app.should_quit());
    assert!(harness.screen().contains("Log in to the Soulseek network"));
}

#[test]
fn a_saved_server_can_be_picked_before_login() {
    let (mut harness, _files, _root) = at_login(&[HOME], None);
    open_form(&mut harness);
    insta::assert_snapshot!(harness.render(80, 24));
    harness.key(KeyCode::BackTab);
    harness.key(KeyCode::Enter);
    assert_eq!(relaunched(&mut harness), Some(server_args(URL)));
}

#[test]
fn this_computer_can_be_picked_while_attached_elsewhere() {
    let (mut harness, _files, _root) = at_login(&[HOME], Some(URL));
    open_form(&mut harness);
    type_server(&mut harness, "seek.example.com", "abc");
    assert!(harness.app.take_connect_request().is_none());
    assert!(harness.screen().contains("already connected"));
    harness.key(KeyCode::Tab);
    harness.key(KeyCode::Tab);
    harness.key(KeyCode::Enter);
    assert_eq!(relaunched(&mut harness), Some(vec!["--local".to_owned()]));
}

#[test]
fn an_unreachable_server_stays_named_on_the_login_screen() {
    let (mut harness, _files, _root) = at_login(&[HOME], None);
    harness.app.set_unreachable("Home");
    let screen = harness.screen();
    assert!(screen.contains("Home can't be reached"), "{screen}");
}
