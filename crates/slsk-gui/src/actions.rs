//! Keyboard shortcuts and the actions behind the macOS menu bar.

use gpui::{App, KeyBinding, actions};

actions!(
    seek,
    [
        FocusSearch,
        About,
        CheckForUpdates,
        OpenSettings,
        ShowSearch,
        ShowTransfers,
        ShowBrowse,
        ShowMessages,
        ShowRooms,
        ShowUsers,
        OpenRepository,
        ReportIssue,
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
    ]
);

/// The key context of the main layout.
pub const MAIN_CONTEXT: &str = "SeekMain";

pub const REPOSITORY_URL: &str = "https://github.com/xvilo/soulseek-rs";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-k", FocusSearch, Some(MAIN_CONTEXT)),
        KeyBinding::new("ctrl-k", FocusSearch, Some(MAIN_CONTEXT)),
        // Typing `/` into a field must still type it.
        KeyBinding::new("/", FocusSearch, Some("SeekMain && !Input")),
    ]);
    // `secondary-` would pick these per OS, but `KeyBinding::new` can't
    // parse it. Without a context, so the menu bar shows them.
    let keys = if cfg!(target_os = "macos") {
        [
            "cmd-,", "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6",
        ]
    } else {
        [
            "ctrl-,", "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6",
        ]
    };
    cx.bind_keys([
        KeyBinding::new(keys[0], OpenSettings, None),
        KeyBinding::new(keys[1], ShowSearch, None),
        KeyBinding::new(keys[2], ShowTransfers, None),
        KeyBinding::new(keys[3], ShowBrowse, None),
        KeyBinding::new(keys[4], ShowMessages, None),
        KeyBinding::new(keys[5], ShowRooms, None),
        KeyBinding::new(keys[6], ShowUsers, None),
    ]);
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("alt-cmd-h", HideOthers, None),
            KeyBinding::new("cmd-m", Minimize, None),
        ]);
    }
}
