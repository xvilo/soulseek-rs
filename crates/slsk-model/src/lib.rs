//! The model Seek's front-ends share with the engine and with `seekd`:
//! plain data with no sockets, files or Soulseek wire code, so a remote
//! front-end can link it without the engine.

pub mod alert;
pub mod api;
pub mod chat_content;
pub mod chat_log;
pub mod client;
pub mod color;
#[cfg(feature = "emoji")]
pub mod emoji;
pub mod pairing;
pub mod pending_browses;
pub mod remote;
mod serde_time;
pub mod settings;
pub mod state;
pub mod throughput;
pub mod types;
