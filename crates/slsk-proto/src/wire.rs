//! The primitive types every Soulseek message is built from. Integers are
//! little-endian; strings and byte blobs carry a `u32` length prefix.

use crate::error::DecodeError;

#[derive(Debug, Default)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put_u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub fn put_u16(&mut self, value: u16) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn put_u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn put_i32(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn put_u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn put_bool(&mut self, value: bool) {
        self.buf.push(u8::from(value));
    }

    pub fn put_str(&mut self, value: &str) {
        self.put_bytes(value.as_bytes());
    }

    /// # Panics
    /// If `value` is longer than `u32::MAX` bytes, which the protocol can't express.
    pub fn put_bytes(&mut self, value: &[u8]) {
        self.put_u32(u32::try_from(value.len()).expect("field longer than 4 GiB"));
        self.buf.extend_from_slice(value);
    }

    pub fn put_raw(&mut self, value: &[u8]) {
        self.buf.extend_from_slice(value);
    }

    /// # Panics
    /// If `items` has more than `u32::MAX` entries.
    pub fn put_list<T>(&mut self, items: &[T], mut put_item: impl FnMut(&mut Writer, &T)) {
        self.put_u32(u32::try_from(items.len()).expect("list longer than u32::MAX"));
        for item in items {
            put_item(self, item);
        }
    }

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

#[derive(Debug, Clone)]
pub struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    #[must_use]
    pub fn remaining(&self) -> usize {
        self.bytes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    #[must_use]
    pub fn rest(&self) -> &'a [u8] {
        self.bytes
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], DecodeError> {
        if count > self.bytes.len() {
            return Err(DecodeError::UnexpectedEnd {
                needed: count,
                remaining: self.bytes.len(),
            });
        }
        let (taken, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        Ok(taken)
    }

    fn take_array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        Ok(self.take(N)?.try_into().expect("take returned N bytes"))
    }

    pub fn get_u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    pub fn get_u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.take_array()?))
    }

    pub fn get_u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.take_array()?))
    }

    pub(crate) fn peek_u32(&self) -> Result<u32, DecodeError> {
        self.clone().get_u32()
    }

    pub fn get_i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_le_bytes(self.take_array()?))
    }

    pub fn get_u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.take_array()?))
    }

    pub fn get_bool(&mut self) -> Result<bool, DecodeError> {
        match self.get_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(DecodeError::InvalidValue {
                field: "bool",
                value: u32::from(other),
            }),
        }
    }

    /// Old Windows clients send Latin-1, so text that isn't valid UTF-8 is
    /// read as Latin-1 rather than rejected.
    pub fn get_string(&mut self) -> Result<String, DecodeError> {
        let bytes = self.get_bytes_slice()?;
        Ok(match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
        })
    }

    pub fn get_bytes(&mut self) -> Result<Vec<u8>, DecodeError> {
        Ok(self.get_bytes_slice()?.to_vec())
    }

    fn get_bytes_slice(&mut self) -> Result<&'a [u8], DecodeError> {
        let len = self.get_u32()? as usize;
        self.take(len)
    }

    /// Every list element takes at least one byte, so a count above the
    /// bytes left is rejected before allocating for it.
    pub fn get_list<T>(
        &mut self,
        mut get_item: impl FnMut(&mut Reader<'a>) -> Result<T, DecodeError>,
    ) -> Result<Vec<T>, DecodeError> {
        let count = self.get_u32()?;
        if count as usize > self.remaining() {
            return Err(DecodeError::ListTooLong(count));
        }
        (0..count).map(|_| get_item(self)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DecodeError;

    #[test]
    fn u32_is_little_endian() {
        let mut w = Writer::new();
        w.put_u32(0x0102_0304);
        assert_eq!(w.into_bytes(), vec![4, 3, 2, 1]);
    }

    #[test]
    fn string_is_length_prefixed() {
        let mut w = Writer::new();
        w.put_str("bob");
        assert_eq!(w.into_bytes(), vec![3, 0, 0, 0, b'b', b'o', b'b']);
    }

    #[test]
    fn roundtrip_all_primitives() {
        let mut w = Writer::new();
        w.put_u8(7);
        w.put_u16(513);
        w.put_u32(70_000);
        w.put_i32(-5);
        w.put_u64(1 << 40);
        w.put_bool(true);
        w.put_str("héllo");
        w.put_bytes(&[9, 8]);
        let bytes = w.into_bytes();

        let mut r = Reader::new(&bytes);
        assert_eq!(r.get_u8().unwrap(), 7);
        assert_eq!(r.get_u16().unwrap(), 513);
        assert_eq!(r.get_u32().unwrap(), 70_000);
        assert_eq!(r.get_i32().unwrap(), -5);
        assert_eq!(r.get_u64().unwrap(), 1 << 40);
        assert!(r.get_bool().unwrap());
        assert_eq!(r.get_string().unwrap(), "héllo");
        assert_eq!(r.get_bytes().unwrap(), vec![9, 8]);
        assert!(r.is_empty());
    }

    #[test]
    fn list_roundtrip() {
        let mut w = Writer::new();
        w.put_list(&["a", "bc"], |w, s| w.put_str(s));
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        assert_eq!(r.get_list(Reader::get_string).unwrap(), vec!["a", "bc"]);
    }

    #[test]
    fn truncated_string_is_error() {
        let bytes = [50, 0, 0, 0, b'a'];
        let mut r = Reader::new(&bytes);
        assert_eq!(
            r.get_string(),
            Err(DecodeError::UnexpectedEnd {
                needed: 50,
                remaining: 1
            })
        );
    }

    #[test]
    fn latin1_string_falls_back() {
        let bytes = [1, 0, 0, 0, 0xE9];
        let mut r = Reader::new(&bytes);
        assert_eq!(r.get_string().unwrap(), "é");
    }

    #[test]
    fn list_count_larger_than_input_is_error() {
        let mut w = Writer::new();
        w.put_u32(1_000_000);
        w.put_u32(0);
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        assert_eq!(
            r.get_list(Reader::get_u32),
            Err(DecodeError::ListTooLong(1_000_000))
        );
    }

    #[test]
    fn bool_rejects_values_above_one() {
        let mut r = Reader::new(&[2]);
        assert_eq!(
            r.get_bool(),
            Err(DecodeError::InvalidValue {
                field: "bool",
                value: 2
            })
        );
    }

    #[test]
    fn rest_returns_unread_bytes() {
        let bytes = [1, 2, 3];
        let mut r = Reader::new(&bytes);
        r.get_u8().unwrap();
        assert_eq!(r.rest(), &[2, 3]);
        assert_eq!(r.remaining(), 2);
    }
}
