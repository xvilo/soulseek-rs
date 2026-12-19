mod common;

use common::{Harness, settings};
use crossterm::event::KeyCode;
use slsk_core::api::{Command, Event};
use slsk_proto::types::{UserStats, UserStatus};
use slsk_tui::screens::Section;

fn with_people() -> Harness {
    let mut harness = Harness::logged_in();
    let mut settings = settings();
    settings.users.buddies = vec!["erin".into(), "frank".into(), "gina".into()];
    settings.users.banned = vec!["spammer".into()];
    settings.users.ignored = vec!["loud".into()];
    harness.event(Event::SettingsChanged(Box::new(settings)));
    harness.event(Event::UserStatus {
        username: "erin".into(),
        status: UserStatus::Online,
        privileged: true,
    });
    harness.event(Event::UserStats {
        username: "erin".into(),
        stats: UserStats {
            avg_speed: 2_000_000,
            upload_num: 0,
            unknown: 0,
            files: 12_345,
            dirs: 800,
        },
    });
    harness.event(Event::UserStatus {
        username: "frank".into(),
        status: UserStatus::Away,
        privileged: false,
    });
    harness.key(KeyCode::F(6));
    harness
}

#[test]
fn buddies_show_status_and_stats() {
    let mut harness = with_people();
    insta::assert_snapshot!(harness.render(120, 30));
}

#[test]
fn tab_shows_banned_then_ignored_users() {
    let mut harness = with_people();
    harness.key(KeyCode::Tab);
    assert!(harness.screen().contains("spammer"));
    harness.key(KeyCode::Tab);
    assert!(harness.screen().contains("loud"));
}

#[test]
fn a_adds_a_buddy_by_name() {
    let mut harness = with_people();
    harness.char('a');
    harness.type_text("hank");
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![Command::AddBuddy("hank".into())]);
}

#[test]
fn adding_on_the_banned_tab_bans() {
    let mut harness = with_people();
    harness.key(KeyCode::Tab);
    harness.char('a');
    harness.type_text("troll");
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![Command::BanUser("troll".into())]);
}

#[test]
fn x_removes_from_the_current_list() {
    let mut harness = with_people();
    harness.key(KeyCode::Down);
    harness.char('x');
    harness.key(KeyCode::Tab);
    harness.key(KeyCode::Tab);
    harness.char('x');
    assert_eq!(
        harness.sent(),
        vec![
            Command::RemoveBuddy("frank".into()),
            Command::UnignoreUser("loud".into())
        ]
    );
}

#[test]
fn enter_messages_and_b_browses_a_buddy() {
    let mut harness = with_people();
    harness.char('b');
    assert_eq!(harness.sent(), vec![Command::BrowseUser("erin".into())]);
    harness.key(KeyCode::F(6));
    harness.key(KeyCode::Enter);
    assert_eq!(harness.app.section(), Section::Chat);
    assert!(harness.screen().contains("Message erin"));
}

#[test]
fn users_in_a_narrow_terminal() {
    let mut harness = with_people();
    insta::assert_snapshot!(harness.render(80, 24));
}
