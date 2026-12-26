//! The Soulseek client engine. Front-ends talk to it through [`Client`],
//! sending [`api::Command`]s and folding the [`api::Event`]s they receive
//! into an [`state::AppState`]. Those types live in `slsk-model`, so a
//! front-end that only attaches to `seekd` doesn't need this crate.

mod client;
mod engine;
pub mod remote;
pub mod stats;

pub use client::{start_engine, start_engine_with};
pub use engine::{EngineConfig, PortMappingMode};
pub use slsk_model::client::{Client, DetachedClient, EventReceiver};
#[cfg(feature = "emoji")]
pub use slsk_model::emoji;
pub use slsk_model::{alert, api, chat_content, chat_log, state, throughput};
