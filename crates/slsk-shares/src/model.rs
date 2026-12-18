//! What a scan produces and what the cache stores.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use slsk_proto::types::FileAttributes;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannedShares {
    pub shares: Vec<ScannedShare>,
}

/// One configured folder. An offline share keeps the folders it had when it
/// was last seen, so plugging the volume back in costs no tag reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannedShare {
    pub root: PathBuf,
    pub virtual_name: String,
    pub online: bool,
    pub folders: Vec<ScannedFolder>,
}

/// A directory and the files directly inside it. `relative_path` is empty for
/// the share's root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannedFolder {
    pub relative_path: Vec<String>,
    pub modified: Timestamp,
    pub files: Vec<ScannedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannedFile {
    pub name: String,
    pub size: u64,
    pub modified: Timestamp,
    pub attributes: StoredAttributes,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timestamp {
    pub secs: u64,
    pub nanos: u32,
}

impl From<SystemTime> for Timestamp {
    fn from(time: SystemTime) -> Self {
        let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or_default();
        Self {
            secs: since_epoch.as_secs(),
            nanos: since_epoch.subsec_nanos(),
        }
    }
}

/// A serde-friendly copy of [`FileAttributes`], which lives in the protocol
/// crate and has no serde support.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAttributes {
    pub bitrate: Option<u32>,
    pub duration_secs: Option<u32>,
    pub vbr: Option<bool>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
}

impl From<FileAttributes> for StoredAttributes {
    fn from(attributes: FileAttributes) -> Self {
        Self {
            bitrate: attributes.bitrate,
            duration_secs: attributes.duration_secs,
            vbr: attributes.vbr,
            sample_rate: attributes.sample_rate,
            bit_depth: attributes.bit_depth,
        }
    }
}

impl From<&StoredAttributes> for FileAttributes {
    fn from(attributes: &StoredAttributes) -> Self {
        Self {
            bitrate: attributes.bitrate,
            duration_secs: attributes.duration_secs,
            vbr: attributes.vbr,
            sample_rate: attributes.sample_rate,
            bit_depth: attributes.bit_depth,
        }
    }
}
