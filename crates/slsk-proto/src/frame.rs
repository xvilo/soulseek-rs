//! Splits a byte stream into messages. Each message starts with a `u32`
//! length that counts the code and payload but not itself, followed by the
//! message code, which is a `u32` or a `u8` depending on the connection kind.

use bytes::{Buf, Bytes, BytesMut};
use thiserror::Error;

use crate::wire::Writer;

/// Real messages stay far below this; anything bigger is a broken or hostile
/// peer, and is refused before allocating a buffer for it.
pub const MAX_FRAME_LEN: u32 = 256 * 1024 * 1024;

const LENGTH_PREFIX_LEN: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeWidth {
    U32,
    U8,
}

impl CodeWidth {
    fn len(self) -> usize {
        match self {
            CodeWidth::U32 => 4,
            CodeWidth::U8 => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFrame {
    pub code: u32,
    pub payload: Bytes,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FrameError {
    #[error("frame of {0} bytes exceeds the limit")]
    TooLarge(u32),
    #[error("frame is too short to hold a message code")]
    Empty,
}

/// # Panics
/// If `code` doesn't fit `width`, or the payload is longer than `u32::MAX`.
#[must_use]
pub fn encode_frame(width: CodeWidth, code: u32, payload: &[u8]) -> Vec<u8> {
    let length = u32::try_from(width.len() + payload.len()).expect("payload longer than 4 GiB");
    let mut w = Writer::new();
    w.put_u32(length);
    match width {
        CodeWidth::U32 => w.put_u32(code),
        CodeWidth::U8 => w.put_u8(u8::try_from(code).expect("code does not fit in a u8")),
    }
    w.put_raw(payload);
    w.into_bytes()
}

/// Removes one complete frame from the front of `buf`, or returns `None` and
/// leaves `buf` untouched if the frame hasn't fully arrived yet.
pub fn take_frame(buf: &mut BytesMut, width: CodeWidth) -> Result<Option<RawFrame>, FrameError> {
    if buf.len() < LENGTH_PREFIX_LEN {
        return Ok(None);
    }
    let length = u32::from_le_bytes(buf[..LENGTH_PREFIX_LEN].try_into().expect("4 bytes"));
    if length > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge(length));
    }
    if (length as usize) < width.len() {
        return Err(FrameError::Empty);
    }
    if buf.len() < LENGTH_PREFIX_LEN + length as usize {
        return Ok(None);
    }

    buf.advance(LENGTH_PREFIX_LEN);
    let mut body = buf.split_to(length as usize);
    let code = match width {
        CodeWidth::U32 => body.get_u32_le(),
        CodeWidth::U8 => u32::from(body.get_u8()),
    };
    Ok(Some(RawFrame {
        code,
        payload: body.freeze(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::BytesMut;

    #[test]
    fn encodes_u32_code_frame() {
        assert_eq!(
            encode_frame(CodeWidth::U32, 7, b"x"),
            vec![5, 0, 0, 0, 7, 0, 0, 0, b'x']
        );
    }

    #[test]
    fn encodes_u8_code_frame() {
        assert_eq!(encode_frame(CodeWidth::U8, 1, b""), vec![1, 0, 0, 0, 1]);
    }

    #[test]
    fn waits_for_full_frame() {
        let frame = encode_frame(CodeWidth::U32, 7, b"abc");
        let mut buf = BytesMut::from(&frame[..6]);
        assert_eq!(take_frame(&mut buf, CodeWidth::U32), Ok(None));
        assert_eq!(&buf[..], &frame[..6]);

        buf.extend_from_slice(&frame[6..]);
        let taken = take_frame(&mut buf, CodeWidth::U32).unwrap().unwrap();
        assert_eq!(taken.code, 7);
        assert_eq!(&taken.payload[..], b"abc");
        assert!(buf.is_empty());
    }

    #[test]
    fn takes_two_frames_from_one_buffer() {
        let mut buf = BytesMut::new();
        buf.extend_from_slice(&encode_frame(CodeWidth::U8, 0, b"a"));
        buf.extend_from_slice(&encode_frame(CodeWidth::U8, 1, b"bc"));

        let first = take_frame(&mut buf, CodeWidth::U8).unwrap().unwrap();
        let second = take_frame(&mut buf, CodeWidth::U8).unwrap().unwrap();
        assert_eq!((first.code, &first.payload[..]), (0, &b"a"[..]));
        assert_eq!((second.code, &second.payload[..]), (1, &b"bc"[..]));
        assert_eq!(take_frame(&mut buf, CodeWidth::U8), Ok(None));
    }

    #[test]
    fn rejects_oversized_frame() {
        let mut buf = BytesMut::from(&(MAX_FRAME_LEN + 1).to_le_bytes()[..]);
        assert_eq!(
            take_frame(&mut buf, CodeWidth::U32),
            Err(FrameError::TooLarge(MAX_FRAME_LEN + 1))
        );
    }

    #[test]
    fn rejects_length_shorter_than_code() {
        let mut buf = BytesMut::from(&[2, 0, 0, 0, 7, 0][..]);
        assert_eq!(take_frame(&mut buf, CodeWidth::U32), Err(FrameError::Empty));
    }
}
