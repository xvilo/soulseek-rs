//! The messages between `seekd` and an attached front-end. Each is one
//! JSON text frame on the WebSocket.
//!
//! On connect the daemon sends [`ServerMessage::Hello`] with the state every
//! front-end shares and a range of search ids for this connection alone,
//! then one [`ServerMessage::Event`] per engine event. The front-end sends
//! [`ClientMessage::Command`]s.
//!
//! A `seekd` with a database says so in [`Capabilities::store`], and then
//! also answers [`ClientMessage::Login`], [`ClientMessage::ForgetAccount`]
//! and [`ClientMessage::LoadHistory`]. Fields added since version 1 have
//! defaults, so older front-ends and older daemons still understand each
//! other.

use serde::{Deserialize, Serialize};

use crate::api::{ChatLine, Command, Event, SearchId};
use crate::state::AppState;

/// Raised when a message changes in a way older front-ends can't read.
pub const PROTOCOL_VERSION: u32 = 1;

/// The largest message an app accepts from seekd. seekd sends each message
/// as one frame of any size, and a browse result for a share at the
/// engine's file-list limit (512 MiB before compression) takes about twice
/// that as JSON.
pub const MAX_SERVER_MESSAGE_LEN: usize = 1 << 30;

/// The path of the WebSocket on the daemon's HTTP port.
pub const WEBSOCKET_PATH: &str = "/api/ws";

/// The reason in the close frame seekd sends when it stops, so an app can
/// tell a daemon that quit from a connection that broke.
pub const STOPPING: &str = "seekd stopped";

/// True for the event an attached app gets when its seekd stopped, as
/// opposed to a connection that broke and may come back.
#[must_use]
pub fn daemon_stopped(event: &Event) -> bool {
    matches!(
        event,
        Event::Connection(crate::api::ConnectionState::Disconnected { reason: Some(reason) })
            if reason.ends_with(STOPPING)
    )
}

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
    /// Logs in like `Command::Connect`. With `remember`, a `seekd` with a
    /// database keeps the account, encrypted, once the login succeeds, and
    /// logs in with it at its next start; without, it forgets any account
    /// it kept.
    Login {
        username: String,
        password: String,
        remember: bool,
    },
    /// Forgets the account a `seekd` with a database kept.
    ForgetAccount,
    /// Asks for older lines of a conversation. The answer is a
    /// [`ServerMessage::History`] for this front-end alone.
    LoadHistory {
        target: ChatTarget,
        /// Lines at or before this time, in milliseconds since the Unix
        /// epoch; `None` for the newest.
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        before: Option<u64>,
        /// How many of the newest lines at or before `before` to leave out:
        /// the front-end already has those. Lines can share a timestamp, so
        /// the time alone can't say where the front-end's lines start.
        #[serde(default)]
        skip: u32,
        limit: u32,
    },
}

/// A room or a private chat.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum ChatTarget {
    Room(String),
    Private(String),
}

/// What this `seekd` can do beyond protocol version 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Capabilities {
    /// Keeps chat, joined rooms and optionally the login in a database.
    #[serde(default)]
    pub store: bool,
    /// Serves MCP at `/mcp`, so the web UI shows the apps connected to it.
    #[serde(default)]
    pub mcp: bool,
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
        #[serde(default)]
        capabilities: Capabilities,
    },
    Event(Event),
    /// The answer to [`ClientMessage::LoadHistory`], oldest line first.
    History {
        target: ChatTarget,
        lines: Vec<ChatLine>,
        /// Whether there are older lines still.
        more: bool,
    },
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
            capabilities: Capabilities {
                store: true,
                mcp: false,
            },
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
    fn a_hello_from_an_older_daemon_still_reads() {
        let mut hello = serde_json::to_value(ServerMessage::Hello {
            version: PROTOCOL_VERSION,
            search_range: 1,
            state: Box::default(),
            capabilities: Capabilities {
                store: true,
                mcp: false,
            },
        })
        .unwrap();
        hello["data"]
            .as_object_mut()
            .unwrap()
            .remove("capabilities");
        hello["data"]["state"]
            .as_object_mut()
            .unwrap()
            .remove("gaps");
        hello["data"]["state"]
            .as_object_mut()
            .unwrap()
            .remove("port_check");
        let ServerMessage::Hello {
            capabilities,
            state,
            ..
        } = serde_json::from_value(hello).unwrap()
        else {
            panic!("not a hello");
        };
        assert!(!capabilities.store);
        assert!(state.gaps.is_empty());
        assert_eq!(state.port_check, None);
    }

    #[test]
    fn search_ranges_split_ids() {
        assert_eq!(search_range(SearchId(1)), 0);
        assert_eq!(search_range(SearchId(SEARCH_IDS_PER_RANGE * 3 + 7)), 3);
    }
}
