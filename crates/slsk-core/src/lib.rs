//! The Soulseek client engine. Front-ends talk to it through [`Client`],
//! sending [`api::Command`]s and folding the [`api::Event`]s they receive
//! into an [`state::AppState`].

pub mod api;
pub mod client;
mod engine;
pub mod remote;
mod serde_time;
pub mod state;
pub mod throughput;

pub use client::{Client, DetachedClient, EventReceiver};
pub use engine::{EngineConfig, PortMappingMode};
