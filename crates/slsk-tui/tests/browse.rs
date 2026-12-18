mod common;

use common::Harness;
use crossterm::event::KeyCode;
use slsk_core::api::{Command, Event, RemoteFile};
use slsk_proto::types::{FileAttributes, FileEntry, SharedFolder};

fn entry(name: &str, size: u64, bitrate: u32) -> FileEntry {
    FileEntry {
        name: name.into(),
        size,
        attributes: FileAttributes {
            bitrate: Some(bitrate),
            duration_secs: Some(200),
            ..FileAttributes::default()
        },
    }
}

fn shares() -> Vec<SharedFolder> {
    vec![
        SharedFolder {
            path: "@@music\\Daft Punk\\Discovery".into(),
            files: vec![
                entry("01 One More Time.mp3", 9_000_000, 320),
                entry("02 Aerodynamic.mp3", 8_000_000, 320),
            ],
        },
        SharedFolder {
            path: "@@music\\Daft Punk\\Homework".into(),
            files: vec![entry("01 Daftendirekt.mp3", 7_000_000, 256)],
        },
        SharedFolder {
            path: "@@music\\Air\\Moon Safari".into(),
            files: vec![entry("01 La Femme d'Argent.mp3", 14_000_000, 320)],
        },
    ]
}

fn browsing_bob() -> Harness {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(3));
    harness.char('/');
    harness.type_text("bob");
    harness.key(KeyCode::Enter);
    harness.event(Event::BrowseResult {
        username: "bob".into(),
        folders: shares(),
    });
    harness
}

#[test]
fn typing_a_name_browses_that_user() {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(3));
    harness.char('/');
    harness.type_text("bob");
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![Command::BrowseUser("bob".into())]);
    assert!(
        harness
            .screen()
            .contains("Asking bob for their shared files")
    );
}

#[test]
fn browse_shows_the_folder_tree_and_files() {
    let mut harness = browsing_bob();
    harness.key(KeyCode::Down);
    harness.key(KeyCode::Right);
    harness.key(KeyCode::Down);
    harness.key(KeyCode::Down);
    harness.key(KeyCode::Right);
    harness.key(KeyCode::Down);
    insta::assert_snapshot!(harness.render(120, 30));
}

#[test]
fn browse_failure_is_explained() {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(3));
    harness.char('/');
    harness.type_text("ghost");
    harness.key(KeyCode::Enter);
    harness.event(Event::BrowseFailed {
        username: "ghost".into(),
        reason: "User is offline".into(),
    });
    assert!(harness.screen().contains("User is offline"));
}

#[test]
fn d_on_a_folder_downloads_it() {
    let mut harness = browsing_bob();
    harness.sent();
    harness.key(KeyCode::Down);
    harness.char('d');
    assert_eq!(
        harness.sent(),
        vec![Command::DownloadFolder {
            username: "bob".into(),
            folder: "@@music\\Air".into()
        }]
    );
}

#[test]
fn enter_on_a_file_downloads_it_with_its_full_path() {
    let mut harness = browsing_bob();
    harness.sent();
    for key in [
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Right,
        KeyCode::Down,
        KeyCode::Tab,
        KeyCode::Down,
        KeyCode::Enter,
    ] {
        harness.key(key);
    }
    assert_eq!(
        harness.sent(),
        vec![Command::Download {
            username: "bob".into(),
            file: RemoteFile {
                path: "@@music\\Daft Punk\\Discovery\\02 Aerodynamic.mp3".into(),
                size: 8_000_000,
                attributes: FileAttributes {
                    bitrate: Some(320),
                    duration_secs: Some(200),
                    ..FileAttributes::default()
                },
            }
        }]
    );
}

#[test]
fn x_closes_the_browse_tab() {
    let mut harness = browsing_bob();
    harness.char('x');
    assert!(harness.screen().contains("No one browsed yet"));
}

#[test]
fn browse_in_a_narrow_terminal() {
    let mut harness = browsing_bob();
    for key in [KeyCode::Down, KeyCode::Down, KeyCode::Right, KeyCode::Down] {
        harness.key(key);
    }
    insta::assert_snapshot!(harness.render(80, 24));
}
