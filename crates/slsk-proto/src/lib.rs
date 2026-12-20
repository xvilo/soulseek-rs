//! Soulseek wire format: message types and their encoding.
//!
//! This crate does no I/O. `slsk-core` feeds it bytes from sockets and sends
//! the bytes it produces. See `docs/protocol.md` for the decisions made where
//! the protocol reference is unclear.

pub mod error;
pub mod frame;
pub mod login;
pub mod server;
pub mod types;
pub use types::Wire;
pub mod wire;

use error::DecodeError;
use frame::{CodeWidth, encode_frame};
use wire::Writer;

/// A message type for one connection kind and direction. `slsk-core` and the
/// test fake server both use these, so every message can be encoded and
/// decoded in both directions.
pub trait Message: Sized {
    const WIDTH: CodeWidth;

    fn code(&self) -> u32;

    fn encode_payload(&self, w: &mut Writer);

    /// Bytes left over after the known fields are ignored, since newer
    /// clients append fields that older ones don't know about.
    fn decode(code: u32, payload: &[u8]) -> Result<Self, DecodeError>;

    fn to_frame(&self) -> Vec<u8> {
        let mut w = Writer::new();
        self.encode_payload(&mut w);
        encode_frame(Self::WIDTH, self.code(), &w.into_bytes())
    }
}
pub mod compress;
pub mod distributed;
pub mod file;
pub mod peer;
pub mod peer_init;
