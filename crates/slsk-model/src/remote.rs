//! The messages between `seekd` and an attached front-end. Each is one
//! JSON text frame on the WebSocket.
//!
//! On connect the daemon sends [`ServerMessage::Hello`] with the state every
//! front-end shares and a range of search ids for this connection alone,
//! then one [`ServerMessage::Event`] per engine event. The front-end sends
//! [`ClientMessage::Command`]s.

use serde::{Deserialize, Serialize};

use crate::api::{Command, Event, SearchId};
use crate::state::AppState;

/// Raised when a message changes in a way older front-ends can't read.
pub const PROTOCOL_VERSION: u32 = 1;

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
}
