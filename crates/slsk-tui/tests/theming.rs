mod common;

use common::{Harness, settings};
use crossterm::event::KeyCode;
use ratatui::style::Color as TermColor;
use slsk_config::theme::{Color, ThemeLibrary};
use slsk_core::api::Event;

fn rgb(hex: &str) -> TermColor {
    let color = Color::parse(hex).unwrap();
    TermColor::Rgb(color.r, color.g, color.b)
}

fn builtin_background(id: &str) -> TermColor {
    let (library, _) = ThemeLibrary::load(std::path::Path::new("/nonexistent/seek-themes"));
    let background = library.get(id).unwrap().palette.background;
    TermColor::Rgb(background.r, background.g, background.b)
}

#[test]
fn a_user_theme_appears_when_its_file_is_loaded() {
    let mut harness = Harness::logged_in();
    let mut forest = settings();
    forest.appearance.theme = "forest".into();
    harness.event(Event::SettingsChanged(Box::new(forest)));
    assert_eq!(harness.background_at(60, 15), builtin_background("dark"));

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("forest.toml"),
        "name = \"Forest\"\n[colors]\nbackground = \"#1b2420\"\n",
    )
    .unwrap();
    harness.app.set_themes(ThemeLibrary::load(dir.path()).0);
    assert_eq!(harness.background_at(60, 15), rgb("#1b2420"));
}

#[test]
fn picking_a_theme_in_settings_redraws_at_once() {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(7));
    for _ in 0..30 {
        if harness.render(120, 60).contains("▌ Theme") {
            break;
        }
        harness.key(KeyCode::Down);
    }
    harness.key(KeyCode::Right);
    assert_eq!(harness.background_at(60, 15), builtin_background("light"));
}

#[test]
fn boxes_wrap_the_section_in_a_rounded_border() {
    let mut harness = Harness::logged_in();
    let mut boxed = settings();
    boxed.appearance.terminal.borders = slsk_config::settings::Borders::Boxes;
    harness.event(Event::SettingsChanged(Box::new(boxed)));
    let screen = harness.render(80, 24);
    let lines: Vec<&str> = screen.lines().collect();
    assert!(lines[1].contains('╭'), "{screen}");
    assert!(lines[22].contains('╰'), "{screen}");
}

#[test]
fn the_terminal_colours_setting_keeps_the_terminal_background() {
    let mut harness = Harness::logged_in();
    let mut own = settings();
    own.appearance.terminal.colors = slsk_config::settings::TerminalColors::Terminal;
    harness.event(Event::SettingsChanged(Box::new(own)));
    assert_eq!(harness.background_at(60, 15), TermColor::Reset);
}
