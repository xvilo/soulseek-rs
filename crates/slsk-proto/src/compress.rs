//! zlib for the peer messages that carry file lists.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

use crate::error::DecodeError;

/// A share of a million files inflates to well under this. Anything larger
/// is treated as a decompression bomb.
pub const MAX_INFLATED_LEN: usize = 512 * 1024 * 1024;

/// # Panics
/// Never in practice: writing into a `Vec` can't fail.
#[must_use]
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).expect("writing to a Vec");
    encoder.finish().expect("writing to a Vec")
}

pub fn inflate(data: &[u8]) -> Result<Vec<u8>, DecodeError> {
    inflate_limited(data, MAX_INFLATED_LEN)
}

pub fn inflate_limited(data: &[u8], limit: usize) -> Result<Vec<u8>, DecodeError> {
    let mut out = Vec::new();
    ZlibDecoder::new(data)
        .take(limit as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|err| DecodeError::Decompress(err.to_string()))?;
    if out.len() > limit {
        return Err(DecodeError::Decompress("too large".into()));
    }
    Ok(out)
}
