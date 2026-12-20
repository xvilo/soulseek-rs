//! Starting `seekd` in the background for an app that finds no Seek
//! running, so the next app (the terminal and the desktop app side by side)
//! attaches to the same session instead of being turned away.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use slsk_config::paths::Paths;

use super::LocalDaemon;

/// How long a fresh seekd may take to load its settings and listen.
const START_TIMEOUT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(100);

#[cfg(windows)]
const SEEKD: &str = "seekd.exe";
#[cfg(not(windows))]
const SEEKD: &str = "seekd";

/// The `seekd` that came with this app: next to its executable (inside
/// `Seek.app` on macOS), else on `PATH`. `SEEK_IN_PROCESS=1` turns the
/// background daemon off, and the app runs the engine itself as before.
#[must_use]
pub fn find_seekd() -> Option<PathBuf> {
    if std::env::var_os("SEEK_IN_PROCESS").is_some_and(|value| value != "0" && !value.is_empty()) {
        return None;
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(SEEKD)))
        .filter(|path| path.is_file());
    beside.or_else(|| {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|dir| dir.join(SEEKD))
            .find(|path| path.is_file())
    })
}

/// Starts `seekd` on a free loopback port without the web UI, with its
/// tray icon, detached from this app so it outlives it. Returns once it
/// has written `daemon.json`. Its log goes to `seekd.log` in the data
/// folder.
pub fn spawn_seekd(exe: &Path, paths: &Paths) -> Result<LocalDaemon, String> {
    // Whoever calls this held the data folder a moment ago, so any
    // daemon.json is left over from a seekd that is gone.
    LocalDaemon::remove(paths);
    // Appended to, since a seekd another app started at the same moment
    // may already be writing it.
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths.data_dir.join("seekd.log"))
        .map_err(|err| format!("could not open seekd.log: {err}"))?;
    let mut command = Command::new(exe);
    // Settings meant for a hosted seekd (another data folder, shares,
    // listen address) must not leak into the one serving this app.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("SEEK_") {
            command.env_remove(name);
        }
    }
    command
        .args(["--listen", "127.0.0.1:0", "--no-web", "--tray"])
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|err| err.to_string())?)
        .stderr(log);
    if let Some(root) = custom_root(paths) {
        command.arg("--data-dir").arg(root);
    }
    detach(&mut command);
    let mut child = command
        .spawn()
        .map_err(|err| format!("could not start {}: {err}", exe.display()))?;
    wait_until_listening(&mut child, paths)
}

/// `--data-dir` for folders made by `Paths::under`; nothing for the usual
/// per-user folders, which seekd finds by itself.
fn custom_root(paths: &Paths) -> Option<PathBuf> {
    if Paths::platform().as_ref() == Some(paths) {
        return None;
    }
    let root = paths.data_dir.parent()?;
    (Paths::under(root) == *paths).then(|| root.to_path_buf())
}

fn wait_until_listening(child: &mut Child, paths: &Paths) -> Result<LocalDaemon, String> {
    let started = Instant::now();
    loop {
        if let Some(daemon) = LocalDaemon::read(paths)
            && daemon.pid == child.id()
        {
            return Ok(daemon);
        }
        if let Ok(Some(status)) = child.try_wait() {
            // Another app may have started one at the same moment; that
            // one holds the folder, and writes daemon.json once it listens.
            return wait_for_other(paths, started).ok_or_else(|| {
                format!(
                    "seekd stopped ({status}); see {}",
                    paths.data_dir.join("seekd.log").display()
                )
            });
        }
        if started.elapsed() > START_TIMEOUT {
            return Err(format!(
                "seekd didn't start within {} s; see {}",
                START_TIMEOUT.as_secs(),
                paths.data_dir.join("seekd.log").display()
            ));
        }
        std::thread::sleep(POLL);
    }
}

fn wait_for_other(paths: &Paths, started: Instant) -> Option<LocalDaemon> {
    loop {
        if let Some(daemon) = LocalDaemon::read(paths) {
            return Some(daemon);
        }
        if started.elapsed() > START_TIMEOUT
            || slsk_config::instance::InstanceLock::acquire(paths).is_ok()
        {
            return None;
        }
        std::thread::sleep(POLL);
    }
}

/// Keeps seekd running when the app quits, and out of the terminal's
/// Ctrl-C, which goes to the whole foreground process group.
#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

#[cfg(not(any(unix, windows)))]
fn detach(_command: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_made_under_one_root_are_passed_on() {
        let root = Path::new("/tmp/seek-test");
        assert_eq!(custom_root(&Paths::under(root)), Some(root.to_path_buf()));
        let odd = Paths {
            config_dir: "/a".into(),
            data_dir: "/b/data".into(),
            cache_dir: "/c".into(),
        };
        assert_eq!(custom_root(&odd), None);
    }
}
