//! What a front-end needs to drive a Seek engine that runs in `seekd`,
//! here or on another machine, without linking the engine itself.

mod client;

pub use client::{RemoteError, connect};
pub use slsk_model::pairing::{self, PairingError, PairingLink, websocket_url};
pub use slsk_model::remote::WEBSOCKET_PATH;
