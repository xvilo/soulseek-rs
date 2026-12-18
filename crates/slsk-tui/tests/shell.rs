mod common;

use std::time::{Duration, Instant};

use common::{Harness, at_minute};
use crossterm::event::{KeyCode, KeyModifiers};
use slsk_core::api::{
    ChatLine, ConnectionState, Direction, Event, NoticeLevel, PortStatus, RemoteFile, Transfer,
    TransferId, TransferState,
};
use slsk_proto::types::FileAttributes;

fn running_download() -> Transfer {
    Transfer {
        id: TransferId(1),
        direction: Direction::Download,
        username: "bob".into(),
        file: RemoteFile {
            path: "Music\\Album\\01.flac".into(),
            size: 30_000_000,
            attributes: FileAttributes::default(),
        },
        local_path: "/Users/me/Downloads/Seek/bob/Album/01.flac".into(),
        bytes_done: 10_000_000,
        state: TransferState::InProgress {
            bytes_per_sec: 1_500_000,
        },
    }
}

fn busy_shell() -> Harness {
    let mut harness = Harness::logged_in();
    harness.event(Event::Port(PortStatus::Mapped {
        external_port: 2234,
    }));
    harness.event(Event::SharesScanned {
        folders: 120,
        files: 3402,
    });
    harness
}

#[test]
fn logged_in_empty_state_narrow() {
    let mut harness = busy_shell();
    insta::assert_snapshot!(harness.render(80, 24));
}

#[test]
fn logged_in_empty_state_wide() {
    let mut harness = busy_shell();
    harness.event(Event::TransferUpdated(running_download()));
    insta::assert_snapshot!(harness.render(160, 48));
}

#[test]
fn function_keys_and_alt_digits_switch_sections() {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(2));
    assert!(harness.screen().contains("▎ Transfers"));
    harness.key_with(KeyCode::Char('7'), KeyModifiers::ALT);
    assert!(harness.screen().contains("▎ Settings"));
}

#[test]
fn unread_messages_show_as_sidebar_badges() {
    let mut harness = Harness::logged_in();
    for minute in 0..3 {
        harness.event(Event::PrivateMessage {
            username: "erin".into(),
            line: ChatLine {
                username: "erin".into(),
                text: "hey".into(),
                time: at_minute(minute),
                incoming: true,
            },
        });
    }
    let screen = harness.screen();
    let chat_row = screen.lines().find(|line| line.contains("Chat")).unwrap();
    assert!(chat_row.contains(" 3 "), "{chat_row}");
}

#[test]
fn question_mark_opens_help_and_any_key_closes_it() {
    let mut harness = Harness::logged_in();
    harness.char('?');
    insta::assert_snapshot!(harness.render(100, 30));
    harness.key(KeyCode::Esc);
    assert!(!harness.screen().contains("Keyboard shortcuts"));
}

#[test]
fn quit_is_immediate_without_transfers() {
    let mut harness = Harness::logged_in();
    harness.char('q');
    assert!(harness.app.should_quit());
}

#[test]
fn quit_asks_first_while_transfers_run() {
    let mut harness = Harness::logged_in();
    harness.event(Event::TransferUpdated(running_download()));
    harness.key_with(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(!harness.app.should_quit());
    assert!(harness.screen().contains("1 transfer is still running"));
    harness.key(KeyCode::Esc);
    assert!(!harness.app.should_quit());
    harness.char('q');
    harness.char('y');
    assert!(harness.app.should_quit());
}

#[test]
fn notices_show_as_a_toast_that_times_out() {
    let mut harness = Harness::logged_in();
    harness.event(Event::Notice {
        level: NoticeLevel::Warning,
        text: "Could not map port 2234".into(),
    });
    assert!(harness.screen().contains("Could not map port 2234"));
    let start = Instant::now();
    harness.app.tick(start);
    harness.app.tick(start + Duration::from_secs(3));
    assert!(harness.screen().contains("Could not map port 2234"));
    harness.app.tick(start + Duration::from_secs(10));
    assert!(!harness.screen().contains("Could not map port 2234"));
}

#[test]
fn reconnecting_after_login_keeps_the_main_screen() {
    let mut harness = Harness::logged_in();
    harness.event(Event::Connection(ConnectionState::Reconnecting {
        retry_in_secs: 30,
        reason: "Connection reset".into(),
    }));
    let screen = harness.screen();
    assert!(
        screen.contains("Connection reset, retrying in 30 s"),
        "{screen}"
    );
    assert!(screen.contains("Search"), "{screen}");
}

fn mouse(harness: &mut Harness, kind: crossterm::event::MouseEventKind, column: u16, row: u16) {
    harness.app.handle_mouse(crossterm::event::MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

#[test]
fn clicking_a_sidebar_item_switches_section() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut harness = Harness::logged_in();
    let screen = harness.screen();
    let row = screen
        .lines()
        .position(|line| line.contains("Transfers"))
        .unwrap();
    mouse(
        &mut harness,
        MouseEventKind::Down(MouseButton::Left),
        5,
        u16::try_from(row).unwrap(),
    );
    assert!(harness.screen().contains("▎ Transfers"));
}

#[test]
fn scrolling_moves_the_selection() {
    use crossterm::event::MouseEventKind;
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(7));
    mouse(&mut harness, MouseEventKind::ScrollDown, 50, 10);
    assert!(harness.render(120, 48).contains("› Listen port"));
}
