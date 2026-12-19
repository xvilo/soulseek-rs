//! Structures that several message kinds share.

use serde::{Deserialize, Serialize};

use crate::error::DecodeError;
use crate::wire::{Reader, Writer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum UserStatus {
    Offline = 0,
    Away = 1,
    Online = 2,
}

impl UserStatus {
    pub fn from_u32(value: u32) -> Result<Self, DecodeError> {
        match value {
            0 => Ok(Self::Offline),
            1 => Ok(Self::Away),
            2 => Ok(Self::Online),
            other => Err(DecodeError::InvalidValue {
                field: "user status",
                value: other,
            }),
        }
    }

    pub fn encode(self, w: &mut Writer) {
        w.put_u32(self as u32);
    }

    pub fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        Self::from_u32(r.get_u32()?)
    }
}

const ATTR_BITRATE: u32 = 0;
const ATTR_DURATION: u32 = 1;
const ATTR_VBR: u32 = 2;
const ATTR_SAMPLE_RATE: u32 = 4;
const ATTR_BIT_DEPTH: u32 = 5;

/// Audio details a client may attach to a file. Each client sends a
/// different subset, so every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FileAttributes {
    pub bitrate: Option<u32>,
    pub duration_secs: Option<u32>,
    pub vbr: Option<bool>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
}

impl FileAttributes {
    fn pairs(&self) -> Vec<(u32, u32)> {
        [
            (ATTR_BITRATE, self.bitrate),
            (ATTR_DURATION, self.duration_secs),
            (ATTR_VBR, self.vbr.map(u32::from)),
            (ATTR_SAMPLE_RATE, self.sample_rate),
            (ATTR_BIT_DEPTH, self.bit_depth),
        ]
        .into_iter()
        .filter_map(|(code, value)| value.map(|v| (code, v)))
        .collect()
    }

    pub fn encode(&self, w: &mut Writer) {
        w.put_list(&self.pairs(), |w, &(code, value)| {
            w.put_u32(code);
            w.put_u32(value);
        });
    }

    /// Code 3 (encoder) is obsolete and unknown codes come from newer
    /// clients; both are skipped.
    pub fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        let pairs = r.get_list(|r| Ok((r.get_u32()?, r.get_u32()?)))?;
        let mut attributes = Self::default();
        for (code, value) in pairs {
            match code {
                ATTR_BITRATE => attributes.bitrate = Some(value),
                ATTR_DURATION => attributes.duration_secs = Some(value),
                ATTR_VBR => attributes.vbr = Some(value != 0),
                ATTR_SAMPLE_RATE => attributes.sample_rate = Some(value),
                ATTR_BIT_DEPTH => attributes.bit_depth = Some(value),
                _ => {}
            }
        }
        Ok(attributes)
    }
}

/// `name` is the bare file name inside a folder listing and the full
/// backslash-separated path inside search results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FileEntry {
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub size: u64,
    pub attributes: FileAttributes,
}

impl FileEntry {
    pub fn encode(&self, w: &mut Writer) {
        w.put_u8(1);
        w.put_str(&self.name);
        w.put_u64(self.size);
        w.put_str("");
        self.attributes.encode(w);
    }

    pub fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        let code = r.get_u8()?;
        if code != 1 {
            return Err(DecodeError::InvalidValue {
                field: "file entry code",
                value: u32::from(code),
            });
        }
        let name = r.get_string()?;
        let size = r.get_u64()?;
        let _extension = r.get_string()?;
        let attributes = FileAttributes::decode(r)?;
        Ok(Self {
            name,
            size,
            attributes,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SharedFolder {
    pub path: String,
    pub files: Vec<FileEntry>,
}

impl SharedFolder {
    pub fn encode(&self, w: &mut Writer) {
        w.put_str(&self.path);
        w.put_list(&self.files, |w, file| file.encode(w));
    }

    pub fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        Ok(Self {
            path: r.get_string()?,
            files: r.get_list(FileEntry::decode)?,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UserStats {
    pub avg_speed: u32,
    pub upload_num: u32,
    pub unknown: u32,
    pub files: u32,
    pub dirs: u32,
}

impl UserStats {
    pub fn encode(&self, w: &mut Writer) {
        w.put_u32(self.avg_speed);
        w.put_u32(self.upload_num);
        w.put_u32(self.unknown);
        w.put_u32(self.files);
        w.put_u32(self.dirs);
    }

    pub fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        Ok(Self {
            avg_speed: r.get_u32()?,
            upload_num: r.get_u32()?,
            unknown: r.get_u32()?,
            files: r.get_u32()?,
            dirs: r.get_u32()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    Download = 0,
    Upload = 1,
}

impl TransferDirection {
    pub fn encode(self, w: &mut Writer) {
        w.put_u32(self as u32);
    }

    pub fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        match r.get_u32()? {
            0 => Ok(Self::Download),
            1 => Ok(Self::Upload),
            other => Err(DecodeError::InvalidValue {
                field: "transfer direction",
                value: other,
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionType {
    Peer,
    File,
    Distributed,
}

impl ConnectionType {
    #[must_use]
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Peer => "P",
            Self::File => "F",
            Self::Distributed => "D",
        }
    }

    pub fn encode(self, w: &mut Writer) {
        w.put_str(self.as_wire());
    }

    pub fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        match r.get_string()?.as_str() {
            "P" => Ok(Self::Peer),
            "F" => Ok(Self::File),
            "D" => Ok(Self::Distributed),
            _ => Err(DecodeError::InvalidValue {
                field: "connection type",
                value: 0,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Reader, Writer};

    fn encode(entry: &FileEntry) -> Vec<u8> {
        let mut w = Writer::new();
        entry.encode(&mut w);
        w.into_bytes()
    }

    #[test]
    fn file_entry_roundtrip() {
        let entry = FileEntry {
            name: "Music\\Artist\\song.mp3".into(),
            size: 4_000_000,
            attributes: FileAttributes {
                bitrate: Some(320),
                duration_secs: Some(200),
                vbr: Some(false),
                ..FileAttributes::default()
            },
        };
        let bytes = encode(&entry);
        assert_eq!(FileEntry::decode(&mut Reader::new(&bytes)).unwrap(), entry);
    }

    #[test]
    fn file_entry_golden_bytes() {
        let entry = FileEntry {
            name: "a.mp3".into(),
            size: 3,
            attributes: FileAttributes::default(),
        };
        assert_eq!(
            encode(&entry),
            vec![
                1, 5, 0, 0, 0, b'a', b'.', b'm', b'p', b'3', 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 0, 0
            ]
        );
    }

    #[test]
    fn file_entry_skips_unknown_attribute() {
        let mut w = Writer::new();
        w.put_u8(1);
        w.put_str("x.flac");
        w.put_u64(10);
        w.put_str("");
        w.put_u32(2);
        w.put_u32(9);
        w.put_u32(123);
        w.put_u32(4);
        w.put_u32(44_100);
        let bytes = w.into_bytes();

        let entry = FileEntry::decode(&mut Reader::new(&bytes)).unwrap();
        assert_eq!(entry.attributes.sample_rate, Some(44_100));
        assert_eq!(entry.attributes.bitrate, None);
    }

    #[test]
    fn file_entry_rejects_code_zero() {
        let mut bytes = encode(&FileEntry {
            name: "a".into(),
            size: 1,
            attributes: FileAttributes::default(),
        });
        bytes[0] = 0;
        assert_eq!(
            FileEntry::decode(&mut Reader::new(&bytes)),
            Err(DecodeError::InvalidValue {
                field: "file entry code",
                value: 0
            })
        );
    }

    #[test]
    fn user_status_rejects_3() {
        assert_eq!(
            UserStatus::from_u32(3),
            Err(DecodeError::InvalidValue {
                field: "user status",
                value: 3
            })
        );
    }

    #[test]
    fn connection_type_uses_single_letters() {
        let mut w = Writer::new();
        ConnectionType::Distributed.encode(&mut w);
        let bytes = w.into_bytes();
        assert_eq!(bytes, vec![1, 0, 0, 0, b'D']);
        assert_eq!(
            ConnectionType::decode(&mut Reader::new(&bytes)).unwrap(),
            ConnectionType::Distributed
        );
    }

    #[test]
    fn shared_folder_roundtrip() {
        let folder = SharedFolder {
            path: "Music\\Album".into(),
            files: vec![FileEntry {
                name: "01.flac".into(),
                size: 9,
                attributes: FileAttributes {
                    duration_secs: Some(60),
                    sample_rate: Some(48_000),
                    bit_depth: Some(24),
                    ..FileAttributes::default()
                },
            }],
        };
        let mut w = Writer::new();
        folder.encode(&mut w);
        let bytes = w.into_bytes();
        assert_eq!(
            SharedFolder::decode(&mut Reader::new(&bytes)).unwrap(),
            folder
        );
    }
}
