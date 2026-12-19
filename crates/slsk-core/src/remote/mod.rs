//! Running the engine in a daemon (`seekd`) and attaching front-ends to it
//! over a WebSocket. Each message is one JSON text frame.
//!
//! On connect the daemon sends [`ServerMessage::Hello`] with the state every
//! front-end shares and a range of search ids for this connection alone,
//! then one [`ServerMessage::Event`] per engine event. The front-end sends
//! [`ClientMessage::Command`]s.

#[cfg(feature = "remote")]
mod attach;
#[cfg(feature = "remote")]
mod client;

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use slsk_config::paths::Paths;

use crate::api::{Command, Event, SearchId};
use crate::state::AppState;

#[cfg(feature = "remote")]
pub use attach::{AttachError, RemoteTarget, Session, start_or_attach};
#[cfg(feature = "remote")]
pub use client::RemoteError;

/// Raised when a message changes in a way older front-ends can't read.
pub const PROTOCOL_VERSION: u32 = 1;

/// The path of the WebSocket on the daemon's HTTP port.
pub const WEBSOCKET_PATH: &str = "/api/ws";

/// Search ids are split into ranges of this size, one per attached
/// front-end, so two front-ends never pick the same id. Range 0 belongs to
/// an engine a front-end runs itself.
pub const SEARCH_IDS_PER_RANGE: u32 = 1 << 20;

/// How many front-ends can be attached at once.
pub const MAX_RANGES: u32 = u32::MAX / SEARCH_IDS_PER_RANGE;

/// The range a search id belongs to.
#[must_use]
pub fn search_range(id: SearchId) -> u32 {
    id.0 / SEARCH_IDS_PER_RANGE
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum ClientMessage {
    Command(Command),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum ServerMessage {
    Hello {
        version: u32,
        /// This connection's search ids are `search_range * SEARCH_IDS_PER_RANGE`
        /// and up.
        search_range: u32,
        state: Box<AppState>,
    },
    Event(Event),
}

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
    use crate::api::{ConnectionState, TransferId};

    #[test]
    fn messages_survive_json() {
        let mut state = AppState::default();
        state.apply(&Event::Connection(ConnectionState::LoggedIn {
            username: "me".into(),
            motd: "hi".into(),
        }));
        state.apply(&Event::TransferRemoved(TransferId(3)));
        let hello = ServerMessage::Hello {
            version: PROTOCOL_VERSION,
            search_range: 2,
            state: Box::new(state),
        };
        let text = serde_json::to_string(&hello).unwrap();
        assert_eq!(serde_json::from_str::<ServerMessage>(&text).unwrap(), hello);

        let command = ClientMessage::Command(Command::Search {
            id: SearchId(5),
            query: "air".into(),
        });
        let text = serde_json::to_string(&command).unwrap();
        assert_eq!(
            text,
            r#"{"type":"Command","data":{"type":"Search","data":{"id":5,"query":"air"}}}"#
        );
        assert_eq!(
            serde_json::from_str::<ClientMessage>(&text).unwrap(),
            command
        );
    }

    #[test]
    fn search_ranges_split_ids() {
        assert_eq!(search_range(SearchId(1)), 0);
        assert_eq!(search_range(SearchId(SEARCH_IDS_PER_RANGE * 3 + 7)), 3);
    }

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
