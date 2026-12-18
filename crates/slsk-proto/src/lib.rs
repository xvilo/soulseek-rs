//! Soulseek wire format: message types and their encoding.
//!
//! This crate does no I/O. `slsk-core` feeds it bytes from sockets and sends
//! the bytes it produces. See `docs/protocol.md` for the decisions made where
//! the protocol reference is unclear.

pub mod error;
pub mod frame;
pub mod types;
pub mod wire;
