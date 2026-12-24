mod common;

use std::path::PathBuf;

use common::{Harness, settings};
use crossterm::event::{KeyCode, KeyModifiers};
use slsk_config::settings::{
    Borders, BrowsePermission, Contrast, Density, Glyphs, Settings, TerminalAlert, TerminalColors,
};
use slsk_config::theme::Color;
use slsk_core::api::{Command, Event, PortCheck};

fn on_settings() -> Harness {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(7));
    harness
}

/// Moves the selection down until the row with `label` is selected.
fn select(harness: &mut Harness, label: &str) {
    harness.key(KeyCode::Home);
    for _ in 0..60 {
        let screen = harness.render(120, 60);
        if screen.lines().any(|line| {
            line.contains(&format!("▌ {label}")) || line.contains(&format!("> {label}"))
        }) {
            return;
        }
        harness.key(KeyCode::Down);
    }
    panic!("no setting labelled {label}");
}

fn saved(harness: &mut Harness) -> Settings {
    harness
        .sent()
        .into_iter()
        .rev()
        .find_map(|command| match command {
            Command::UpdateSettings(settings) => Some(*settings),
            _ => None,
        })
        .expect("no settings were saved")
}

fn clear_and_type(harness: &mut Harness, text: &str) {
    harness.key_with(KeyCode::Char('u'), KeyModifiers::CONTROL);
    harness.type_text(text);
}

#[test]
fn settings_screen_lists_every_group() {
    let mut harness = on_settings();
    insta::assert_snapshot!(harness.render(120, 60));
}

#[test]
fn space_toggles_port_mapping() {
    let mut harness = on_settings();
    select(&mut harness, "Port mapping");
    harness.char(' ');
    assert!(!saved(&mut harness).network.port_mapping);
}

#[test]
fn enter_checks_the_port_again() {
    let mut harness = on_settings();
    select(&mut harness, "Check the port");
    harness.sent();
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), Vec::new());
    assert!(harness.render(120, 60).contains("can't be checked"));

    harness.event(Event::PortCheck(Some(PortCheck::Closed {
        port: 2234,
        checked_at: std::time::UNIX_EPOCH,
    })));
    let screen = harness.render(120, 60);
    assert!(screen.contains("Port 2234 is closed, checked at"));
    assert!(screen.contains(":2234 closed"));
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![Command::CheckPort]);
}

#[test]
fn space_turns_the_update_check_off() {
    let mut harness = on_settings();
    select(&mut harness, "Check for updates at start");
    harness.char(' ');
    assert!(!saved(&mut harness).updates.check_on_start);
}

#[test]
fn the_update_check_is_hidden_when_attached_to_another_machine() {
    let mut harness = on_settings();
    harness.app.hide_local_settings();
    let screen = harness.render(120, 60);
    assert!(!screen.contains("Check for updates at start"));
    assert!(screen.contains("Characters"));
}

#[test]
fn listen_port_is_edited_and_validated() {
    let mut harness = on_settings();
    select(&mut harness, "Listen port");
    harness.key(KeyCode::Enter);
    clear_and_type(&mut harness, "port");
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![]);
    assert!(harness.screen().contains("Enter a port from 1 to 65535"));
    clear_and_type(&mut harness, "50000");
    harness.key(KeyCode::Enter);
    assert_eq!(saved(&mut harness).network.listen_port, 50000);
}

#[test]
fn esc_cancels_an_edit() {
    let mut harness = on_settings();
    select(&mut harness, "Upload slots");
    harness.key(KeyCode::Enter);
    clear_and_type(&mut harness, "9");
    harness.key(KeyCode::Esc);
    assert_eq!(harness.sent(), vec![]);
    assert!(!harness.app.should_quit());
}

#[test]
fn empty_speed_limit_means_unlimited() {
    let mut harness = on_settings();
    select(&mut harness, "Upload speed limit");
    harness.key(KeyCode::Enter);
    clear_and_type(&mut harness, "500");
    harness.key(KeyCode::Enter);
    assert_eq!(saved(&mut harness).limits.max_upload_kib_s, Some(500));
    harness.key(KeyCode::Enter);
    clear_and_type(&mut harness, "");
    harness.key(KeyCode::Enter);
    assert_eq!(saved(&mut harness).limits.max_upload_kib_s, None);
}

#[test]
fn a_share_folder_is_added_and_rescan_requested() {
    let mut harness = on_settings();
    select(&mut harness, "Add a folder");
    harness.key(KeyCode::Enter);
    harness.type_text("/Volumes/Music");
    harness.key(KeyCode::Enter);
    assert_eq!(
        saved(&mut harness).shares.folders,
        vec![
            PathBuf::from("/Users/me/Music"),
            PathBuf::from("/Volumes/Music")
        ]
    );
    select(&mut harness, "Rescan shares");
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![Command::RescanShares]);
}

#[test]
fn x_removes_a_share_folder() {
    let mut harness = on_settings();
    select(&mut harness, "/Users/me/Music");
    harness.char('x');
    assert_eq!(saved(&mut harness).shares.folders, Vec::<PathBuf>::new());
}

#[test]
fn right_cycles_the_theme_and_density() {
    let mut harness = on_settings();
    select(&mut harness, "Theme");
    harness.key(KeyCode::Right);
    assert_eq!(saved(&mut harness).appearance.theme, "light");
    select(&mut harness, "Density");
    harness.key(KeyCode::Right);
    assert_eq!(saved(&mut harness).appearance.density, Density::Roomy);
}

#[test]
fn right_cycles_the_terminal_appearance_options() {
    let mut harness = on_settings();
    select(&mut harness, "Contrast");
    harness.key(KeyCode::Right);
    assert_eq!(saved(&mut harness).appearance.contrast, Contrast::High);
    select(&mut harness, "Colours");
    harness.key(KeyCode::Right);
    assert_eq!(
        saved(&mut harness).appearance.terminal.colors,
        TerminalColors::Truecolor
    );
    select(&mut harness, "Borders");
    harness.key(KeyCode::Left);
    assert_eq!(
        saved(&mut harness).appearance.terminal.borders,
        Borders::None
    );
    select(&mut harness, "Characters");
    harness.key(KeyCode::Right);
    assert_eq!(
        saved(&mut harness).appearance.terminal.glyphs,
        Glyphs::Ascii
    );
}

#[test]
fn who_may_browse_and_how_to_alert_cycle_and_notifications_toggle() {
    let mut harness = on_settings();
    select(&mut harness, "Who may browse");
    harness.key(KeyCode::Right);
    assert_eq!(
        saved(&mut harness).shares.browsable_by,
        BrowsePermission::Buddies
    );
    select(&mut harness, "How to alert");
    harness.key(KeyCode::Right);
    assert_eq!(
        saved(&mut harness).notifications.terminal,
        TerminalAlert::Desktop
    );
    select(&mut harness, "Someone queues files from me");
    harness.char(' ');
    assert!(saved(&mut harness).notifications.uploads);
}

#[test]
fn ascii_characters_and_no_borders_redraw_at_once() {
    let mut harness = on_settings();
    select(&mut harness, "Borders");
    harness.key(KeyCode::Left);
    let screen = harness.render(80, 24);
    assert!(!screen.contains("────"), "{screen}");
    select(&mut harness, "Characters");
    harness.key(KeyCode::Right);
    let screen = harness.render(80, 24);
    assert!(screen.contains("> Characters"), "{screen}");
    assert!(!screen.contains('▁'), "{screen}");
}

#[test]
fn accent_takes_a_hex_colour_or_nothing_for_the_theme_default() {
    let mut harness = on_settings();
    select(&mut harness, "Accent colour");
    harness.key(KeyCode::Enter);
    clear_and_type(&mut harness, "#e8590c");
    harness.key(KeyCode::Enter);
    assert_eq!(
        saved(&mut harness).appearance.accent,
        Some(Color::parse("#e8590c").unwrap())
    );
    harness.key(KeyCode::Enter);
    clear_and_type(&mut harness, "orange");
    harness.key(KeyCode::Enter);
    assert!(harness.screen().contains("#rrggbb"));
    clear_and_type(&mut harness, "");
    harness.key(KeyCode::Enter);
    assert_eq!(saved(&mut harness).appearance.accent, None);
}

#[test]
fn font_scale_is_shown_but_cannot_be_changed() {
    let mut harness = on_settings();
    select(&mut harness, "Font scale");
    harness.key(KeyCode::Enter);
    harness.key(KeyCode::Right);
    assert_eq!(harness.sent(), vec![]);
    assert!(harness.render(120, 60).contains("desktop app only"));
}

#[test]
fn saved_settings_apply_without_waiting_for_the_engine() {
    let mut harness = on_settings();
    select(&mut harness, "Reduce motion");
    harness.char(' ');
    let mut expected = settings();
    expected.appearance.reduce_motion = true;
    assert_eq!(saved(&mut harness), expected);
}

#[test]
fn settings_in_a_narrow_terminal() {
    let mut harness = on_settings();
    select(&mut harness, "Accent colour");
    insta::assert_snapshot!(harness.render(80, 24));
}

#[test]
fn x_on_a_row_that_is_not_a_folder_does_nothing() {
    let mut harness = on_settings();
    select(&mut harness, "Rescan shares");
    harness.char('x');
    assert_eq!(harness.sent(), vec![]);
}

#[test]
fn download_folders_must_be_full_paths() {
    for label in ["Download folder", "Incomplete downloads"] {
        let mut harness = on_settings();
        select(&mut harness, label);
        for typed in ["", "Downloads/Seek"] {
            harness.key(KeyCode::Enter);
            clear_and_type(&mut harness, typed);
            harness.key(KeyCode::Enter);
            assert_eq!(harness.sent(), vec![], "{label}: {typed:?}");
            assert!(
                harness.screen().contains("Use a full path"),
                "{label}: {typed:?}"
            );
            harness.key(KeyCode::Esc);
        }
    }
}

#[test]
fn download_folders_may_start_at_home() {
    let mut harness = on_settings();
    select(&mut harness, "Download folder");
    harness.key(KeyCode::Enter);
    clear_and_type(&mut harness, "~/Seek");
    harness.key(KeyCode::Enter);
    let home = std::env::home_dir().unwrap();
    assert_eq!(saved(&mut harness).downloads.folder, home.join("Seek"));
}

fn with_servers(
    root: &std::path::Path,
) -> (
    Harness,
    std::sync::Arc<slsk_config::credentials::MemoryStore>,
) {
    use slsk_config::servers::Servers;
    let paths = slsk_config::paths::Paths::under(root);
    let tokens = std::sync::Arc::new(slsk_config::credentials::MemoryStore::default());
    let mut servers = Servers::default();
    servers
        .add(
            "Home",
            "ws://nas.local:2280/api/ws",
            "secret",
            tokens.as_ref(),
        )
        .unwrap();
    servers.save(&paths).unwrap();
    let mut harness = on_settings();
    harness.app.enable_servers(
        slsk_tui::app::ServerFiles {
            paths,
            tokens: tokens.clone(),
        },
        None,
    );
    (harness, tokens)
}

#[test]
fn choosing_a_saved_server_restarts_seek_attached_to_it() {
    let root = tempfile::tempdir().unwrap();
    let (mut harness, _) = with_servers(root.path());
    select(&mut harness, "This computer");
    harness.key(KeyCode::Enter);
    assert_eq!(harness.app.take_relaunch(), None);
    select(&mut harness, "Home");
    harness.key(KeyCode::Enter);
    assert!(harness.app.should_quit());
    assert_eq!(
        harness.app.take_relaunch(),
        Some(vec![
            "--server".to_owned(),
            "ws://nas.local:2280/api/ws".to_owned()
        ])
    );
}

#[test]
fn add_a_server_opens_the_connect_form() {
    let root = tempfile::tempdir().unwrap();
    let (mut harness, _) = with_servers(root.path());
    select(&mut harness, "Add a server");
    harness.key(KeyCode::Enter);
    assert!(harness.screen().contains("Address or pairing link"));
    harness.key(KeyCode::Esc);
    assert!(harness.screen().contains("Add a server"));
}

#[test]
fn x_forgets_a_saved_server() {
    let root = tempfile::tempdir().unwrap();
    let (mut harness, _) = with_servers(root.path());
    select(&mut harness, "Home");
    harness.char('x');
    let paths = slsk_config::paths::Paths::under(root.path());
    assert!(
        slsk_config::servers::Servers::load(&paths)
            .find("Home")
            .is_none()
    );
}
