//! What the phone apps draw, as plain records `UniFFI` can hand to Swift and
//! Kotlin. They are built from `AppState` on request, so the model itself
//! stays free of anything FFI.

use std::collections::VecDeque;
use std::time::UNIX_EPOCH;

use slsk_model::api::{
    ChatLine, ConnectionState, Direction, NoticeLevel, QualityTier, SearchResult, Transfer,
    TransferState,
};
use slsk_model::state::{AppState, Notice};

/// Parts of the state, so an app redraws only what changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, uniffi::Enum)]
pub enum Area {
    Connection,
    Searches,
    Transfers,
    Rooms,
    PrivateChats,
    Notices,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Connection {
    /// Logged out of the Soulseek network, though seekd is reachable.
    LoggedOut {
        reason: Option<String>,
    },
    Connecting,
    LoggedIn {
        username: String,
        motd: String,
    },
    Reconnecting {
        retry_in_secs: u64,
        reason: String,
    },
}

impl From<&ConnectionState> for Connection {
    fn from(state: &ConnectionState) -> Self {
        match state {
            ConnectionState::Disconnected { reason } => Self::LoggedOut {
                reason: reason.clone(),
            },
            ConnectionState::Connecting => Self::Connecting,
            ConnectionState::LoggedIn { username, motd } => Self::LoggedIn {
                username: username.clone(),
                motd: motd.clone(),
            },
            ConnectionState::Reconnecting {
                retry_in_secs,
                reason,
            } => Self::Reconnecting {
                retry_in_secs: *retry_in_secs,
                reason: reason.clone(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Quality {
    Lossless,
    High,
    Low,
    Unknown,
}

impl From<QualityTier> for Quality {
    fn from(tier: QualityTier) -> Self {
        match tier {
            QualityTier::Lossless => Self::Lossless,
            QualityTier::High => Self::High,
            QualityTier::Low => Self::Low,
            QualityTier::Unknown => Self::Unknown,
        }
    }
}

/// A file as the apps show it, with what's needed to download it again.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileView {
    /// The full backslash-separated path on the sharer's side.
    pub path: String,
    pub name: String,
    pub folder: String,
    pub size: u64,
    pub bitrate: Option<u32>,
    pub duration_secs: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub quality: Quality,
}

impl From<&slsk_model::api::RemoteFile> for FileView {
    fn from(file: &slsk_model::api::RemoteFile) -> Self {
        Self {
            path: file.path.clone(),
            name: file.file_name().to_owned(),
            folder: file.folder().to_owned(),
            size: file.size,
            bitrate: file.attributes.bitrate,
            duration_secs: file.attributes.duration_secs,
            sample_rate: file.attributes.sample_rate,
            bit_depth: file.attributes.bit_depth,
            quality: file.quality_tier().into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchView {
    pub id: u32,
    pub query: String,
    pub result_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ResultView {
    pub username: String,
    pub file: FileView,
    pub slot_free: bool,
    pub avg_speed: u32,
    pub queue_length: u32,
}

impl From<&SearchResult> for ResultView {
    fn from(result: &SearchResult) -> Self {
        Self {
            username: result.username.clone(),
            file: (&result.file).into(),
            slot_free: result.slot_free,
            avg_speed: result.avg_speed,
            queue_length: result.queue_length,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TransferStatus {
    Queued { place: Option<u32> },
    Connecting,
    InProgress { bytes_per_sec: u64 },
    Paused,
    Completed,
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TransferView {
    pub id: u64,
    pub upload: bool,
    pub username: String,
    pub file: FileView,
    pub bytes_done: u64,
    pub status: TransferStatus,
}

impl From<&Transfer> for TransferView {
    fn from(transfer: &Transfer) -> Self {
        let status = match &transfer.state {
            TransferState::Queued { place } => TransferStatus::Queued { place: *place },
            TransferState::Connecting => TransferStatus::Connecting,
            TransferState::InProgress { bytes_per_sec } => TransferStatus::InProgress {
                bytes_per_sec: *bytes_per_sec,
            },
            TransferState::Paused => TransferStatus::Paused,
            TransferState::Completed => TransferStatus::Completed,
            TransferState::Failed { reason } => TransferStatus::Failed {
                reason: reason.clone(),
            },
        };
        Self {
            id: transfer.id.0,
            upload: transfer.direction == Direction::Upload,
            username: transfer.username.clone(),
            file: (&transfer.file).into(),
            bytes_done: transfer.bytes_done,
            status,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatLineView {
    pub username: String,
    pub text: String,
    /// Milliseconds since the Unix epoch.
    pub time_ms: u64,
    pub incoming: bool,
}

impl From<&ChatLine> for ChatLineView {
    fn from(line: &ChatLine) -> Self {
        let time_ms = line.time.duration_since(UNIX_EPOCH).map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
        Self {
            username: line.username.clone(),
            text: line.plain_text(),
            time_ms,
            incoming: line.incoming,
        }
    }
}

pub(crate) fn shown(lines: &VecDeque<ChatLine>) -> Vec<ChatLineView> {
    lines
        .iter()
        .filter(|line| line.is_shown())
        .map(Into::into)
        .collect()
}

fn last_shown(lines: &VecDeque<ChatLine>) -> Option<ChatLineView> {
    lines.iter().rfind(|line| line.is_shown()).map(Into::into)
}

/// A joined room, or a private conversation.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatView {
    pub name: String,
    pub unread: u32,
    pub last_line: Option<ChatLineView>,
    /// Room members; empty for a private conversation.
    pub members: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RoomListing {
    pub name: String,
    pub user_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NoticeView {
    pub level: Level,
    pub text: String,
}

impl From<&Notice> for NoticeView {
    fn from(notice: &Notice) -> Self {
        Self {
            level: match notice.level {
                NoticeLevel::Info => Level::Info,
                NoticeLevel::Warning => Level::Warning,
                NoticeLevel::Error => Level::Error,
            },
            text: notice.text.clone(),
        }
    }
}

/// The settings a phone can change. The rest are on seekd's machine.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LimitsView {
    pub upload_slots: u32,
    pub max_upload_kib_s: Option<u32>,
    pub max_download_kib_s: Option<u32>,
}

pub(crate) fn searches(state: &AppState) -> Vec<SearchView> {
    state
        .searches
        .iter()
        .map(|tab| SearchView {
            id: tab.id.0,
            query: tab.query.clone(),
            result_count: u32::try_from(tab.results.len()).unwrap_or(u32::MAX),
        })
        .collect()
}

pub(crate) fn rooms(state: &AppState) -> Vec<ChatView> {
    state
        .rooms
        .iter()
        .map(|(name, room)| ChatView {
            name: name.clone(),
            unread: room.unread,
            last_line: last_shown(&room.messages),
            members: u32::try_from(room.members.len()).unwrap_or(u32::MAX),
        })
        .collect()
}

pub(crate) fn private_chats(state: &AppState) -> Vec<ChatView> {
    let mut chats: Vec<ChatView> = state
        .private_chats
        .iter()
        .map(|(name, chat)| ChatView {
            name: name.clone(),
            unread: chat.unread,
            last_line: last_shown(&chat.messages),
            members: 0,
        })
        .collect();
    chats.sort_by_key(|chat| std::cmp::Reverse(chat.last_line.as_ref().map(|line| line.time_ms)));
    chats
}
