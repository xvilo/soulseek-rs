mod common;

use common::Harness;
use crossterm::event::KeyCode;
use slsk_core::api::{Command, Event, RemoteFile, SearchId, SearchResult};
use slsk_proto::types::FileAttributes;
use slsk_tui::screens::Section;

fn mp3(user: &str, path: &str, size: u64, bitrate: u32, secs: u32) -> SearchResult {
    SearchResult {
        username: user.into(),
        file: RemoteFile {
            path: path.into(),
            size,
            attributes: FileAttributes {
                bitrate: Some(bitrate),
                duration_secs: Some(secs),
                ..FileAttributes::default()
            },
        },
        slot_free: true,
        avg_speed: 1_200_000,
        queue_length: 0,
    }
}

fn flac(user: &str, path: &str, size: u64) -> SearchResult {
    SearchResult {
        username: user.into(),
        file: RemoteFile {
            path: path.into(),
            size,
            attributes: FileAttributes {
                sample_rate: Some(44_100),
                bit_depth: Some(16),
                duration_secs: Some(321),
                ..FileAttributes::default()
            },
        },
        slot_free: false,
        avg_speed: 400_000,
        queue_length: 12,
    }
}

fn results() -> Vec<SearchResult> {
    vec![
        mp3(
            "bob",
            "@@music\\Daft Punk\\Discovery\\01 One More Time.mp3",
            9_000_000,
            320,
            320,
        ),
        mp3(
            "bob",
            "@@music\\Daft Punk\\Discovery\\02 Aerodynamic.mp3",
            8_000_000,
            320,
            212,
        ),
        mp3(
            "amy",
            "Shared\\Electronic\\Discovery (2001)\\01 - One More Time.mp3",
            5_000_000,
            192,
            320,
        ),
        flac(
            "carol",
            "lossless\\Daft Punk - Discovery\\01. One More Time.flac",
            38_000_000,
        ),
    ]
}

fn with_search() -> Harness {
    let mut harness = Harness::logged_in();
    harness.char('/');
    harness.type_text("daft punk discovery");
    harness.key(KeyCode::Enter);
    harness.event(Event::SearchResults {
        id: SearchId(1),
        results: results(),
    });
    harness
}

#[test]
fn enter_starts_a_search_in_a_new_tab() {
    let mut harness = Harness::logged_in();
    harness.char('/');
    harness.type_text("aphex twin");
    harness.key(KeyCode::Enter);
    assert_eq!(
        harness.sent(),
        vec![Command::Search {
            id: SearchId(1),
            query: "aphex twin".into()
        }]
    );
    assert!(harness.screen().contains("aphex twin"));
}

#[test]
fn results_are_grouped_by_user_and_folder() {
    let mut harness = with_search();
    insta::assert_snapshot!(harness.render(160, 48));
}

#[test]
fn results_in_a_narrow_terminal() {
    let mut harness = with_search();
    insta::assert_snapshot!(harness.render(80, 24));
}

#[test]
fn filters_hide_results_and_show_in_the_filter_bar() {
    let mut harness = with_search();
    harness.char('f');
    harness.type_text("256");
    harness.key(KeyCode::Tab);
    harness.key(KeyCode::Tab);
    harness.key(KeyCode::Tab);
    harness.type_text("mp3");
    harness.key(KeyCode::Esc);
    let screen = harness.render(120, 30);
    assert!(!screen.contains("One More Time.flac"), "{screen}");
    assert!(!screen.contains("Discovery (2001)"), "{screen}");
    insta::assert_snapshot!(screen);
}

#[test]
fn free_slot_filter_toggles_with_space() {
    let mut harness = with_search();
    harness.char('f');
    for _ in 0..4 {
        harness.key(KeyCode::Tab);
    }
    harness.char(' ');
    harness.key(KeyCode::Esc);
    assert!(!harness.render(160, 48).contains("One More Time.flac"));
}

#[test]
fn enter_on_a_file_downloads_it() {
    let mut harness = with_search();
    harness.sent();
    harness.key(KeyCode::Down);
    harness.key(KeyCode::Enter);
    let expected = results()[0].file.clone();
    assert_eq!(
        harness.sent(),
        vec![Command::Download {
            username: "bob".into(),
            file: expected
        }]
    );
}

#[test]
fn enter_on_a_folder_downloads_the_folder() {
    let mut harness = with_search();
    harness.sent();
    harness.key(KeyCode::Enter);
    assert_eq!(
        harness.sent(),
        vec![Command::DownloadFolder {
            username: "bob".into(),
            folder: "@@music\\Daft Punk\\Discovery".into()
        }]
    );
}

#[test]
fn shift_d_downloads_the_folder_of_the_selected_file() {
    let mut harness = with_search();
    harness.sent();
    harness.key(KeyCode::Down);
    harness.key(KeyCode::Down);
    harness.char('D');
    assert_eq!(
        harness.sent(),
        vec![Command::DownloadFolder {
            username: "bob".into(),
            folder: "@@music\\Daft Punk\\Discovery".into()
        }]
    );
}

#[test]
fn b_browses_the_selected_user() {
    let mut harness = with_search();
    harness.sent();
    harness.key(KeyCode::End);
    harness.char('b');
    assert_eq!(harness.sent(), vec![Command::BrowseUser("carol".into())]);
    assert_eq!(harness.app.section(), Section::Browse);
}

#[test]
fn m_opens_a_private_chat_with_the_selected_user() {
    let mut harness = with_search();
    harness.char('m');
    let screen = harness.screen();
    assert_eq!(harness.app.section(), Section::Chat);
    assert!(screen.contains("bob"), "{screen}");
}

#[test]
fn sorting_by_size_puts_the_biggest_folder_first() {
    let mut harness = with_search();
    harness.char('s');
    harness.char('s');
    let screen = harness.render(160, 48);
    let flac_row = screen.find("One More Time.flac").unwrap();
    let mp3_row = screen.find("01 One More Time.mp3").unwrap();
    assert!(flac_row < mp3_row, "{screen}");
    assert!(screen.contains("Sort: size"), "{screen}");
}

#[test]
fn x_closes_the_tab_and_cancels_the_search() {
    let mut harness = with_search();
    harness.sent();
    harness.char('x');
    assert_eq!(harness.sent(), vec![Command::CancelSearch(SearchId(1))]);
    assert!(!harness.screen().contains("One More Time"));
}

#[test]
fn slash_returns_to_the_query_box() {
    let mut harness = with_search();
    harness.char('/');
    harness.type_text("boards of canada");
    harness.key(KeyCode::Enter);
    assert_eq!(
        harness.sent().last(),
        Some(&Command::Search {
            id: SearchId(2),
            query: "boards of canada".into()
        })
    );
    let screen = harness.screen();
    assert!(screen.contains("daft punk discovery"), "{screen}");
    assert!(screen.contains("boards of canada"), "{screen}");
}

#[test]
fn the_selection_stays_on_its_file_while_results_arrive() {
    let mut harness = with_search();
    harness.sent();
    harness.key(KeyCode::Down);
    let mut early = mp3("aaron", "a\\Discovery\\One More Time.mp3", 1, 320, 1);
    early.avg_speed = 9_000_000;
    harness.event(Event::SearchResults {
        id: SearchId(1),
        results: vec![early],
    });
    harness.render(160, 48);
    harness.key(KeyCode::Enter);
    assert_eq!(
        harness.sent(),
        vec![Command::Download {
            username: "bob".into(),
            file: results()[0].file.clone()
        }]
    );
}

#[test]
fn narrow_results_keep_the_quality_column() {
    let mut harness = with_search();
    assert!(harness.render(80, 24).contains("320 kbps"));
}
