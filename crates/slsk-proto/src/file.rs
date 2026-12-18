//! A file connection carries no framed messages. The uploader sends the
//! transfer token, the downloader answers with the byte offset to start
//! from, and then raw file data follows.

#[must_use]
pub fn encode_transfer_init(token: u32) -> [u8; 4] {
    token.to_le_bytes()
}

#[must_use]
pub fn decode_transfer_init(bytes: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*bytes)
}

#[must_use]
pub fn encode_file_offset(offset: u64) -> [u8; 8] {
    offset.to_le_bytes()
}

#[must_use]
pub fn decode_file_offset(bytes: &[u8; 8]) -> u64 {
    u64::from_le_bytes(*bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_offset_is_le_u64() {
        assert_eq!(encode_file_offset(0x0102), [2, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(decode_file_offset(&encode_file_offset(1 << 40)), 1 << 40);
    }

    #[test]
    fn transfer_init_is_le_u32() {
        assert_eq!(encode_transfer_init(7), [7, 0, 0, 0]);
        assert_eq!(decode_transfer_init(&[7, 0, 0, 0]), 7);
    }
}
