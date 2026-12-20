mod common;

use std::time::{Duration, Instant};

use common::{Harness, at_minute};
use crossterm::event::{KeyCode, KeyModifiers};
use slsk_core::api::{
    ChatLine, ConnectionState, Direction, Event, NoticeLevel, PortStatus, RemoteFile, Transfer,
    TransferId, TransferState,
};
use slsk_proto::types::FileAttributes;
use slsk_tui::screens::Section;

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
    assert_eq!(harness.app.section(), Section::Transfers);
    harness.key_with(KeyCode::Char('7'), KeyModifiers::ALT);
    assert_eq!(harness.app.section(), Section::Settings);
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
    let tab_bar = harness.tab_bar();
    assert!(tab_bar.contains("Chat 3"), "{tab_bar}");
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
fn clicking_a_tab_switches_section() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut harness = Harness::logged_in();
    let tab_bar = harness.tab_bar();
    for section in [Section::Transfers, Section::Settings, Section::Search] {
        let column = tab_bar.find(section.title()).unwrap();
        mouse(
            &mut harness,
            MouseEventKind::Down(MouseButton::Left),
            u16::try_from(column + 1).unwrap(),
            0,
        );
        assert_eq!(harness.app.section(), section);
    }
}

#[test]
fn clicking_between_tabs_or_below_them_changes_nothing() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut harness = Harness::logged_in();
    let tab_bar = harness.tab_bar();
    let gap = tab_bar.find("Transfers").unwrap() - 1;
    mouse(
        &mut harness,
        MouseEventKind::Down(MouseButton::Left),
        u16::try_from(gap).unwrap(),
        0,
    );
    let column = u16::try_from(tab_bar.find("Settings").unwrap()).unwrap();
    mouse(
        &mut harness,
        MouseEventKind::Down(MouseButton::Left),
        column,
        3,
    );
    assert_eq!(harness.app.section(), Section::Search);
}

#[test]
fn narrow_tabs_turn_into_numbers_and_still_click() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut harness = Harness::logged_in();
    let tab_bar = harness.tab_bar_at(50);
    assert!(tab_bar.contains("1 Search"), "{tab_bar}");
    assert!(!tab_bar.contains("Transfers"), "{tab_bar}");
    let column = tab_bar.find(" 2 ").unwrap() + 1;
    mouse(
        &mut harness,
        MouseEventKind::Down(MouseButton::Left),
        u16::try_from(column).unwrap(),
        0,
    );
    assert_eq!(harness.app.section(), Section::Transfers);
}

#[test]
fn scrolling_moves_the_selection() {
    use crossterm::event::MouseEventKind;
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(7));
    mouse(&mut harness, MouseEventKind::ScrollDown, 50, 10);
    assert!(harness.render(120, 48).contains("▌ Listen port"));
}

#[test]
fn the_deck_traces_download_speed_once_a_second() {
    let mut harness = busy_shell();
    let start = Instant::now();
    harness.app.tick(start);
    harness.event(Event::TransferUpdated(running_download()));
    harness.app.tick(start + Duration::from_millis(500));
    let idle = harness.render(80, 24);
    let deck = idle.lines().last().unwrap();
    assert!(deck.contains("▁▁▁▁▁▁▁▁"), "{deck}");

    harness.app.tick(start + Duration::from_secs(1));
    let busy = harness.render(80, 24);
    let deck = busy.lines().last().unwrap();
    assert!(deck.contains("↓ 1.4 MB/s"), "{deck}");
    assert!(deck.contains("▁▁▁▁▁▁▁█"), "{deck}");
}

#[test]
fn the_deck_keeps_the_connection_when_space_runs_out() {
    let mut harness = busy_shell();
    let deck = harness.render(40, 12).lines().last().unwrap().to_owned();
    assert!(deck.contains("xvilo"), "{deck}");
    assert!(deck.contains("↓"), "{deck}");
    assert!(!deck.contains("shared"), "{deck}");
}

#[test]
fn the_app_quits_with_the_seekd_on_this_computer_but_not_with_a_broken_link() {
    use slsk_core::api::{ConnectionState, Event};
    let lost = |reason: &str| {
        Event::Connection(ConnectionState::Disconnected {
            reason: Some(format!("Lost the connection to seekd: {reason}")),
        })
    };
    let mut harness = Harness::logged_in();
    harness.app.quit_with_daemon();
    harness.event(lost("seekd stopped answering"));
    assert!(!harness.app.should_quit());
    harness.event(lost(slsk_core::remote::STOPPING));
    assert!(harness.app.should_quit());
    assert!(harness.app.daemon_stopped());

    let mut elsewhere = Harness::logged_in();
    elsewhere.event(lost(slsk_core::remote::STOPPING));
    assert!(!elsewhere.app.should_quit());
}
