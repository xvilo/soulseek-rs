//! Running the engine in a daemon (`seekd`) and attaching front-ends to it
//! over a WebSocket. The messages themselves are in [`slsk_model::remote`].

#[cfg(feature = "remote")]
mod attach;
#[cfg(feature = "remote")]
mod connect;
#[cfg(feature = "remote")]
mod launch;
#[cfg(feature = "remote")]
mod spawn;

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use slsk_config::paths::Paths;

#[cfg(feature = "remote")]
pub use attach::{AttachError, RemoteTarget, Session, start_or_attach, start_or_attach_with};
#[cfg(feature = "remote")]
pub use connect::{save_server, try_server};
#[cfg(feature = "remote")]
pub use launch::{Launch, Launched, OPEN_LINK, launch};
pub use slsk_model::remote::*;
#[cfg(feature = "remote")]
pub use slsk_remote::RemoteError;
#[cfg(feature = "remote")]
pub use slsk_remote::{PairingError, PairingLink};
#[cfg(feature = "remote")]
pub use spawn::find_seekd;

/// What a daemon on this machine writes to `daemon.json` in the data folder,
/// so a front-end started later can attach to it instead of refusing to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalDaemon {
    /// A `ws://` URL of the WebSocket.
    pub url: String,
    pub token: String,
    pub pid: u32,
}

impl LocalDaemon {
    #[must_use]
    pub fn file(paths: &Paths) -> std::path::PathBuf {
        paths.data_dir.join("daemon.json")
    }

    /// `None` when no daemon wrote the file, or it can't be read.
    #[must_use]
    pub fn read(paths: &Paths) -> Option<Self> {
        let text = std::fs::read_to_string(Self::file(paths)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Readable by the owner only, since the token gives full control.
    pub fn write(&self, paths: &Paths) -> io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        write_private(&Self::file(paths), &text)
    }

    pub fn remove(paths: &Paths) {
        let _ = std::fs::remove_file(Self::file(paths));
    }
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let _ = std::fs::remove_file(path);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())
}

#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_daemon_file_round_trips() {
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::under(root.path());
        paths.ensure_dirs().unwrap();
        assert_eq!(LocalDaemon::read(&paths), None);
        let daemon = LocalDaemon {
            url: "ws://127.0.0.1:5030/api/ws".into(),
            token: "t".into(),
            pid: 1,
        };
        daemon.write(&paths).unwrap();
        daemon.write(&paths).unwrap();
        assert_eq!(LocalDaemon::read(&paths), Some(daemon));
        LocalDaemon::remove(&paths);
        assert_eq!(LocalDaemon::read(&paths), None);
    }
}
