//! Reloading themes when their files change on disk.

use std::path::Path;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Calls `on_change` whenever a `.toml` file in `dir` is created, changed or
/// removed. The folder is created if missing. Watching stops when the
/// returned watcher is dropped.
pub fn watch_themes(
    dir: &Path,
    on_change: impl Fn() + Send + 'static,
) -> notify::Result<RecommendedWatcher> {
    std::fs::create_dir_all(dir).map_err(notify::Error::io)?;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        if event.is_ok_and(|event| touches_theme_file(&event)) {
            on_change();
        }
    })?;
    watcher.watch(dir, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

fn touches_theme_file(event: &Event) -> bool {
    !matches!(event.kind, EventKind::Access(_))
        && event
            .paths
            .iter()
            .any(|path| path.extension().is_some_and(|ext| ext == "toml"))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn watcher_fires_on_new_theme_file() {
        let dir = tempfile::tempdir().unwrap();
        let (sender, receiver) = mpsc::channel();
        let _watcher = watch_themes(dir.path(), move || {
            let _ = sender.send(());
        })
        .unwrap();

        std::fs::write(dir.path().join("new.toml"), "name = \"New\"\n").unwrap();

        receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("no change reported within 5 s");
    }
}
