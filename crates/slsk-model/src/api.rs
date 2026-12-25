//! The messages between the engine and a front-end. A front-end sends
//! `Command`s and receives `Event`s; it never touches sockets or files.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::chat_content::ChatContent;
use crate::settings::Settings;
pub use crate::types::{FileAttributes, FileEntry, SharedFolder, UserStats, UserStatus};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SearchId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TransferId(#[cfg_attr(feature = "ts", ts(type = "number"))] pub u64);

/// A file offered by another user, as found in a search result or a browse.
/// `path` is the full backslash-separated path on their side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RemoteFile {
    pub path: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub size: u64,
    pub attributes: FileAttributes,
}

impl RemoteFile {
    /// The part of `path` after the last backslash.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }

    /// The part of `path` before the last backslash.
    #[must_use]
    pub fn folder(&self) -> &str {
        self.path.rsplit_once('\\').map_or("", |(folder, _)| folder)
    }

    /// How good the file is likely to sound, for colouring results.
    #[must_use]
    pub fn quality_tier(&self) -> QualityTier {
        const LOSSLESS: [&str; 7] = ["flac", "alac", "ape", "wav", "aiff", "aif", "wv"];
        let extension = self
            .path
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_lowercase());
        let attributes = &self.attributes;
        if extension.is_some_and(|extension| LOSSLESS.contains(&extension.as_str()))
            || attributes.bit_depth.is_some()
            || (attributes.bitrate.is_none() && attributes.sample_rate.is_some())
        {
            return QualityTier::Lossless;
        }
        match attributes.bitrate {
            // V0 averages about 245 kbps, so it counts with 256 and 320.
            Some(bitrate) if bitrate >= 220 => QualityTier::High,
            Some(_) => QualityTier::Low,
            None => QualityTier::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityTier {
    Lossless,
    High,
    Low,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum Command {
    Connect {
        username: String,
        password: String,
    },
    Disconnect,
    SetAway(bool),

    Search {
        id: SearchId,
        query: String,
    },
    CancelSearch(SearchId),

    Download {
        username: String,
        file: RemoteFile,
    },
    DownloadFolder {
        username: String,
        folder: String,
    },
    /// Downloads a file into `folders` below the downloads folder, outermost
    /// first, whatever the user's folder setting says.
    DownloadInto {
        username: String,
        file: RemoteFile,
        folders: Vec<String>,
    },
    PauseTransfer(TransferId),
    ResumeTransfer(TransferId),
    RetryTransfer(TransferId),
    RemoveTransfer(TransferId),
    ClearFinishedTransfers,

    BrowseUser(String),
    GetUserInfo(String),
    WatchUser(String),

    SendPrivateMessage {
        username: String,
        text: String,
    },
    RefreshRoomList,
    JoinRoom(String),
    LeaveRoom(String),
    SayInRoom {
        room: String,
        text: String,
    },

    AddBuddy(String),
    RemoveBuddy(String),
    BanUser(String),
    UnbanUser(String),
    IgnoreUser(String),
    UnignoreUser(String),

    RescanShares,
    /// Asks Soulseek's website whether the listening port can be reached
    /// from the internet. The answer is an [`Event::PortCheck`].
    CheckPort,
    /// Replaces the settings, saves them, and applies what changed (ports,
    /// shares, limits). Appearance changes are only stored.
    UpdateSettings(Box<Settings>),
    /// Saves the download queue, releases the router port mapping and stops
    /// the engine. Send it through [`crate::Client::shutdown`], which waits.
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum ConnectionState {
    Disconnected {
        reason: Option<String>,
    },
    Connecting,
    LoggedIn {
        username: String,
        motd: String,
    },
    /// The connection dropped; the engine tries again after `retry_in_secs`.
    Reconnecting {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        retry_in_secs: u64,
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Direction {
    Download,
    Upload,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum TransferState {
    /// Waiting in the other user's upload queue (downloads) or ours (uploads).
    Queued {
        place: Option<u32>,
    },
    Connecting,
    InProgress {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        bytes_per_sec: u64,
    },
    Paused,
    Completed,
    Failed {
        reason: String,
    },
}

impl TransferState {
    #[must_use]
    pub fn is_finished(&self) -> bool {
        matches!(self, Self::Completed | Self::Failed { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Transfer {
    pub id: TransferId,
    pub direction: Direction,
    pub username: String,
    pub file: RemoteFile,
    pub local_path: PathBuf,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_done: u64,
    pub state: TransferState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SearchResult {
    pub username: String,
    pub file: RemoteFile,
    pub slot_free: bool,
    pub avg_speed: u32,
    pub queue_length: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UserInfo {
    pub description: String,
    pub picture: Option<Vec<u8>>,
    pub upload_slots: u32,
    pub queue_size: u32,
    pub slots_free: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RoomMember {
    pub username: String,
    pub status: UserStatus,
    pub stats: UserStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RoomSummary {
    pub name: String,
    pub user_count: u32,
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(as = "WireChatLine"))]
pub struct ChatLine {
    pub username: String,
    /// As it was sent; [`ChatLine::content`] reads it.
    pub text: String,
    #[serde(with = "crate::serde_time")]
    pub time: SystemTime,
    /// False for lines we sent ourselves.
    pub incoming: bool,
}

// A `ChatLine` as JSON, with what it says worked out for the web UI. Not a doc
// comment: both types write `ChatLine.ts` and have to write the same.
#[derive(Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "ChatLine"))]
struct WireChatLine {
    username: String,
    text: String,
    #[serde(with = "crate::serde_time")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    time: SystemTime,
    /// False for lines we sent ourselves.
    incoming: bool,
    /// Left out when `text` is to be shown as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    content: Option<ChatContent>,
}

impl Serialize for ChatLine {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireChatLine {
            username: self.username.clone(),
            text: self.text.clone(),
            time: self.time,
            incoming: self.incoming,
            content: self.content(),
        }
        .serialize(serializer)
    }
}

/// Shown in place of a line that is [`ChatContent::Unsupported`].
pub const UNSUPPORTED_MESSAGE: &str = "Seek can't show this message";

impl ChatLine {
    /// `None` when `text` is to be shown as it is.
    #[must_use]
    pub fn content(&self) -> Option<ChatContent> {
        ChatContent::read(&self.text)
    }

    /// Whether the line has something to say to a person.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.content() != Some(ChatContent::Hidden)
    }

    /// The line as plain text to go with the sender's name, for where it
    /// can't be laid out, such as a notification.
    #[must_use]
    pub fn plain_text(&self) -> String {
        match self.content() {
            None | Some(ChatContent::Hidden) => self.text.clone(),
            Some(ChatContent::Action(action)) => format!("*{action}*"),
            Some(ChatContent::Text(text)) => text,
            Some(ChatContent::Reply { to, text, .. }) => format!("Reply to {to}: {text}"),
            Some(ChatContent::Reaction { to, emoji }) => {
                format!("Reacted {emoji} to a message from {to}")
            }
            Some(ChatContent::Activity(activity)) => format!("*{activity}*"),
            Some(ChatContent::Unsupported) => UNSUPPORTED_MESSAGE.to_owned(),
        }
    }
}

/// Why chat from a stretch of time may be missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GapReason {
    /// `seekd` wasn't running.
    DaemonDown,
    /// `seekd` ran but wasn't logged in to the server.
    ServerDisconnected,
}

/// A stretch of time Seek wasn't logged in to the server, so rooms and
/// private chats may have lines from it missing. Without a database, only
/// the ones since the engine started are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Gap {
    #[serde(with = "crate::serde_time")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub from: SystemTime,
    #[serde(with = "crate::serde_time")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub to: SystemTime,
    pub reason: GapReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum NoticeLevel {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum PortStatus {
    Unknown,
    /// The router forwarded the port through `UPnP` or `NAT-PMP`.
    Mapped {
        external_port: u16,
    },
    /// We're listening, but couldn't confirm peers can reach us.
    Unmapped,
    Failed {
        reason: String,
    },
}

/// Whether a connection from the internet reached the listening port. Apart
/// from [`PortStatus`] so that front-ends from before 1.3.2 can still read
/// the state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum PortCheck {
    Checking,
    Open {
        port: u16,
        #[serde(with = "crate::serde_time")]
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        checked_at: SystemTime,
    },
    Closed {
        port: u16,
        #[serde(with = "crate::serde_time")]
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        checked_at: SystemTime,
    },
    /// The check itself failed, which says nothing about the port.
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum Event {
    Connection(ConnectionState),
    /// Our account logged in from somewhere else and the server closed this
    /// session. The engine doesn't reconnect after this.
    LoggedInElsewhere,
    Port(PortStatus),
    /// `None` when the last check no longer says anything, such as after the
    /// port changed.
    PortCheck(Option<PortCheck>),

    SearchResults {
        id: SearchId,
        results: Vec<SearchResult>,
    },

    TransferUpdated(Transfer),
    TransferRemoved(TransferId),

    BrowseResult {
        username: String,
        folders: Vec<SharedFolder>,
    },
    BrowseFailed {
        username: String,
        reason: String,
    },
    UserInfo {
        username: String,
        info: UserInfo,
    },
    /// Nobody answered [`Command::GetUserInfo`].
    UserInfoFailed {
        username: String,
        reason: String,
    },
    UserStatus {
        username: String,
        status: UserStatus,
        privileged: bool,
    },
    UserStats {
        username: String,
        stats: UserStats,
    },

    PrivateMessage {
        username: String,
        line: ChatLine,
    },
    RoomList(Vec<RoomSummary>),
    RoomJoined {
        room: String,
        members: Vec<RoomMember>,
    },
    RoomLeft(String),
    RoomMessage {
        room: String,
        line: ChatLine,
    },
    UserJoinedRoom {
        room: String,
        member: RoomMember,
    },
    UserLeftRoom {
        room: String,
        username: String,
    },

    SharesScanned {
        folders: u32,
        files: u32,
    },
    /// Another user asked for our share list, or for a folder in it when
    /// `folder` is set. At most one per user a minute, so a browse session
    /// of many folder requests reports once. `allowed` is false when the
    /// browse permission or a ban kept our files from them.
    SharesBrowsed {
        username: String,
        allowed: bool,
        folder: Option<String>,
    },
    SettingsChanged(Box<Settings>),
    /// Sent only by a client attached to a daemon (`seekd`), after it
    /// (re)connects: the daemon's shared state. See
    /// [`crate::state::AppState::apply`].
    StateReplaced(Box<crate::state::AppState>),
    /// Sent by a `seekd` that keeps chat in a database, as it starts: the
    /// latest lines of the rooms it was in and of its recent private chats,
    /// and the times it was offline.
    HistoryRestored {
        rooms: BTreeMap<String, Vec<ChatLine>>,
        private_chats: BTreeMap<String, Vec<ChatLine>>,
        gaps: Vec<Gap>,
    },
    /// Sent by a `seekd` that keeps chat in a database when it logs in again
    /// after being offline.
    GapRecorded(Gap),
    Notice {
        level: NoticeLevel,
        text: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, attributes: FileAttributes) -> RemoteFile {
        RemoteFile {
            path: path.into(),
            size: 1,
            attributes,
        }
    }

    #[test]
    fn quality_tiers_follow_format_and_bitrate() {
        let bitrate = |kbps| FileAttributes {
            bitrate: Some(kbps),
            ..FileAttributes::default()
        };
        let hires = FileAttributes {
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            ..FileAttributes::default()
        };
        let cases = [
            (
                file("a\\01.flac", FileAttributes::default()),
                QualityTier::Lossless,
            ),
            (file("a\\01.FLAC", bitrate(900)), QualityTier::Lossless),
            (file("a\\01.m4a", hires), QualityTier::Lossless),
            (file("a\\01.mp3", bitrate(320)), QualityTier::High),
            (file("a\\01.mp3", bitrate(245)), QualityTier::High),
            (file("a\\01.mp3", bitrate(192)), QualityTier::Low),
            (
                file("a\\01.mp3", FileAttributes::default()),
                QualityTier::Unknown,
            ),
        ];
        for (file, tier) in cases {
            assert_eq!(file.quality_tier(), tier, "{}", file.path);
        }
    }
}
