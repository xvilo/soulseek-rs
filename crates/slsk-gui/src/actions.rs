//! Keyboard shortcuts that work anywhere in the main layout.

use gpui::{App, KeyBinding, actions};

actions!(seek, [FocusSearch]);

/// The key context of the main layout.
pub const MAIN_CONTEXT: &str = "SeekMain";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-k", FocusSearch, Some(MAIN_CONTEXT)),
        KeyBinding::new("ctrl-k", FocusSearch, Some(MAIN_CONTEXT)),
        // Typing `/` into a field must still type it.
        KeyBinding::new("/", FocusSearch, Some("SeekMain && !Input")),
    ]);
}
