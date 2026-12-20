//! An app that finds no Seek running starts seekd in the background, and
//! the next app attaches to the same one.

use std::path::Path;
use std::time::Duration;

use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::remote::{LocalDaemon, start_or_attach_with};

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn quiet_paths(root: &Path) -> Paths {
    let paths = Paths::under(root);
    paths.ensure_dirs().unwrap();
    let mut settings = Settings::default_for(&paths);
    settings.network.port_mapping = false;
    settings.network.listen_port = free_port();
    settings.save(&paths).unwrap();
    paths
}

#[test]
#[cfg_attr(
    windows,
    ignore = "`seekd stop` needs a Unix signal; on Windows seekd quits from its icon"
)]
fn the_first_app_starts_seekd_and_the_next_one_joins_it() {
    let root = tempfile::tempdir().unwrap();
    let paths = quiet_paths(root.path());
    let seekd = Path::new(env!("CARGO_BIN_EXE_seekd"));

    let (first, notice) = start_or_attach_with(&paths, None, Some(seekd)).unwrap();
    assert_eq!(notice, None);
    assert!(first.lock.is_none());
    assert!(first.remote.is_some());
    assert!(!first.paths_are_elsewhere());
    let daemon = LocalDaemon::read(&paths).unwrap();

    let (second, notice) = start_or_attach_with(&paths, None, Some(seekd)).unwrap();
    assert_eq!(notice, None);
    assert_eq!(second.remote, first.remote);
    assert_eq!(LocalDaemon::read(&paths).unwrap().pid, daemon.pid);

    // Quitting an app leaves seekd running.
    assert!(first.client.shutdown(Duration::from_secs(5)));
    assert!(LocalDaemon::read(&paths).is_some());
    assert!(second.client.shutdown(Duration::from_secs(5)));

    let stopped = std::process::Command::new(seekd)
        .arg("--data-dir")
        .arg(root.path())
        .arg("stop")
        .status()
        .unwrap();
    assert!(stopped.success());
    for _ in 0..100 {
        if LocalDaemon::read(&paths).is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("seekd didn't stop");
}

#[test]
fn a_seekd_that_fails_to_start_leaves_the_app_running_its_own_engine() {
    let root = tempfile::tempdir().unwrap();
    let paths = quiet_paths(root.path());
    let (session, notice) =
        start_or_attach_with(&paths, None, Some(Path::new("/nonexistent/seekd"))).unwrap();
    assert!(session.lock.is_some());
    assert!(
        notice
            .unwrap()
            .contains("Could not start Seek in the background")
    );
    assert!(session.client.shutdown(Duration::from_secs(5)));
}
