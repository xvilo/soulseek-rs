//! The few things that go through the operating system: Finder and the
//! native folder picker. Kept here so other platforms only change this file.

use std::path::{Path, PathBuf};

use gpui::{App, PathPromptOptions};

/// Shows the file in Finder, or its folder when the file isn't there yet.
pub fn reveal_in_finder(path: &Path, cx: &App) {
    if path.exists() {
        cx.reveal_path(path);
    } else if let Some(folder) = path.parent() {
        cx.open_with_system(folder);
    }
}

/// Opens the native folder picker. The answer arrives later because the
/// dialog is asynchronous; `None` means the user cancelled.
pub async fn pick_folders(
    cx: &gpui::AsyncApp,
    multiple: bool,
    prompt: &str,
) -> Option<Vec<PathBuf>> {
    let receiver = cx.update(|cx| {
        cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple,
            prompt: Some(prompt.to_owned().into()),
        })
    });
    receiver.await.ok()?.ok()?
}
