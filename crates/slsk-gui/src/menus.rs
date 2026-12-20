//! The macOS menu bar. Windows and Linux have no app-wide menu bar, and
//! GPUI draws none there, so `main` sets these on macOS only.

use gpui::{App, Menu, MenuItem, OsAction, SystemMenuType, Window};
use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};

use crate::actions::{
    About, CheckForUpdates, Hide, HideOthers, Minimize, OpenRepository, OpenSettings, Quit,
    REPOSITORY_URL, ReportIssue, ShowAll, ShowBrowse, ShowMessages, ShowRooms, ShowSearch,
    ShowTransfers, ShowUsers, Zoom,
};

pub fn menus() -> Vec<Menu> {
    vec![
        Menu::new("Seek").items([
            MenuItem::action("About Seek", About),
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Seek", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Seek", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([
            MenuItem::action("Search", ShowSearch),
            MenuItem::action("Transfers", ShowTransfers),
            MenuItem::action("Browse", ShowBrowse),
            MenuItem::action("Messages", ShowMessages),
            MenuItem::action("Rooms", ShowRooms),
            MenuItem::action("Users", ShowUsers),
        ]),
        // macOS adds its window list to the menu named "Window".
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]),
        Menu::new("Help").items([
            MenuItem::action("Seek on GitHub", OpenRepository),
            MenuItem::action("Report an Issue", ReportIssue),
        ]),
    ]
}

/// Handlers for the items that work without the main layout, even on the
/// login screen.
pub fn handle_app_actions(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &OpenRepository, cx| cx.open_url(REPOSITORY_URL));
    cx.on_action(|_: &ReportIssue, cx| cx.open_url(&format!("{REPOSITORY_URL}/issues/new")));
    cx.on_action(|_: &Minimize, cx| with_active_window(cx, |window| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| with_active_window(cx, |window| window.zoom_window()));
}

fn with_active_window(cx: &mut App, act: impl FnOnce(&mut Window)) {
    if let Some(window) = cx.active_window() {
        let _ = window.update(cx, |_, window, _| act(window));
    }
}
