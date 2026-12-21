//! Keeps chat, the rooms `seekd` was in, its login and the times it was
//! offline in Postgres, for a hosted `seekd` started with `--database-url`.
//! Without a database `seekd` keeps all of it in memory, as the apps do.
//!
//! Writes go through a channel to one task, so a slow or unreachable
//! database never holds up the engine or the hub: a chat line or room change
//! that fails is logged and dropped. Changes to the saved login go to a task
//! of their own that tries again until the database takes them, so logging
//! out can't be lost. Reads, such as older chat and what to restore at
//! start, query the database directly.

#[cfg(feature = "postgres")]
mod crypto;
#[cfg(not(feature = "postgres"))]
mod disabled;
mod gaps;
#[cfg(feature = "postgres")]
mod postgres;
mod recorder;

use std::collections::BTreeMap;
use std::time::SystemTime;

use slsk_core::api::{ChatLine, Event, Gap};
use slsk_core::remote::ChatTarget;
use thiserror::Error;

#[cfg(feature = "postgres")]
pub use crypto::{Cipher, derive_key};
#[cfg(not(feature = "postgres"))]
pub use disabled::Store;
pub use gaps::{LinkPeriod, gap_between, gaps_between};
#[cfg(feature = "postgres")]
pub use postgres::Store;
pub use recorder::{LinkEnd, Observed, Recorder};

/// Lines restored per conversation at start. Older ones are a "Load older"
/// away.
pub const RESTORE_LINES: u32 = 200;
/// Private chats restored at start, the most recently active first.
pub const RESTORE_PRIVATE_CHATS: u32 = 50;
/// The most lines one [`Store::history`] call returns.
pub const MAX_HISTORY_PAGE: u32 = 500;

#[derive(Debug, Error)]
pub enum StoreError {
    #[cfg(feature = "postgres")]
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[cfg(feature = "postgres")]
    #[error("could not update the database tables: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("this seekd was built without Postgres support (the `postgres` feature)")]
    Unsupported,
}

/// A Soulseek login.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

/// One change for the database. [`Store::write`] queues it.
#[derive(Debug, Clone, PartialEq)]
pub enum Write {
    Line {
        target: ChatTarget,
        line: ChatLine,
    },
    RoomJoined(String),
    RoomLeft(String),
    /// Logged in to the server at this time.
    LinkUp(SystemTime),
    /// No longer logged in to the server from this time.
    LinkDown(SystemTime),
    SaveAccount(Account),
    ForgetAccount,
}

/// What a store had when `seekd` started.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Restored {
    /// The rooms `seekd` was in, with their latest lines.
    pub rooms: BTreeMap<String, Vec<ChatLine>>,
    /// The most recently active private chats, with their latest lines.
    pub private_chats: BTreeMap<String, Vec<ChatLine>>,
    /// Times `seekd` was offline, oldest first.
    pub gaps: Vec<Gap>,
    /// When `seekd` was last logged in to the server.
    pub last_link: Option<LinkEnd>,
    pub account: Option<Account>,
}

impl Restored {
    /// The event that hands the restored chat and gaps to every front-end.
    #[must_use]
    pub fn history_event(&self) -> Event {
        Event::HistoryRestored {
            rooms: self.rooms.clone(),
            private_chats: self.private_chats.clone(),
            gaps: self.gaps.clone(),
        }
    }
}

/// A page of older chat, oldest line first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History {
    pub lines: Vec<ChatLine>,
    /// Whether there are older lines still.
    pub more: bool,
    /// When the newest of those older lines was sent.
    pub next_older: Option<SystemTime>,
}
