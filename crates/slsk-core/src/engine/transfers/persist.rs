//! The download queue on disk, as `transfers.json` in the data folder, so
//! the list and unfinished downloads survive a restart. Uploads are not
//! kept: the downloader queues them again.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use slsk_proto::types::FileAttributes;

use crate::api::{Direction, RemoteFile, Transfer, TransferId, TransferState};

pub(super) const FILE_NAME: &str = "transfers.json";

/// A download as it is saved and restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::engine) struct StoredDownload {
    pub transfer: Transfer,
    pub incomplete_path: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct SavedFile {
    version: u32,
    downloads: Vec<SavedDownload>,
}

#[derive(Serialize, Deserialize)]
struct SavedDownload {
    id: u64,
    username: String,
    remote_path: String,
    size: u64,
    #[serde(default)]
    bitrate: Option<u32>,
    #[serde(default)]
    duration_secs: Option<u32>,
    #[serde(default)]
    vbr: Option<bool>,
    #[serde(default)]
    sample_rate: Option<u32>,
    #[serde(default)]
    bit_depth: Option<u32>,
    local_path: PathBuf,
    incomplete_path: PathBuf,
    bytes_done: u64,
    state: SavedState,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
enum SavedState {
    Queued,
    Paused,
    Completed,
    Failed { reason: String },
}

const VERSION: u32 = 1;

pub(super) fn encode(downloads: &[StoredDownload]) -> String {
    let file = SavedFile {
        version: VERSION,
        downloads: downloads.iter().map(saved_download).collect(),
    };
    serde_json::to_string_pretty(&file).expect("the download list always serialises")
}

/// Unfinished downloads come back queued, to be asked for again after
/// login; paused ones stay paused.
pub(super) fn decode(text: &str) -> Result<Vec<StoredDownload>, String> {
    let file: SavedFile = serde_json::from_str(text).map_err(|err| err.to_string())?;
    Ok(file.downloads.into_iter().map(stored_download).collect())
}

fn saved_download(stored: &StoredDownload) -> SavedDownload {
    let transfer = &stored.transfer;
    let attributes = &transfer.file.attributes;
    SavedDownload {
        id: transfer.id.0,
        username: transfer.username.clone(),
        remote_path: transfer.file.path.clone(),
        size: transfer.file.size,
        bitrate: attributes.bitrate,
        duration_secs: attributes.duration_secs,
        vbr: attributes.vbr,
        sample_rate: attributes.sample_rate,
        bit_depth: attributes.bit_depth,
        local_path: transfer.local_path.clone(),
        incomplete_path: stored.incomplete_path.clone(),
        bytes_done: transfer.bytes_done,
        state: match &transfer.state {
            TransferState::Paused => SavedState::Paused,
            TransferState::Completed => SavedState::Completed,
            TransferState::Failed { reason } => SavedState::Failed {
                reason: reason.clone(),
            },
            TransferState::Queued { .. }
            | TransferState::Connecting
            | TransferState::InProgress { .. } => SavedState::Queued,
        },
    }
}

fn stored_download(saved: SavedDownload) -> StoredDownload {
    let state = match saved.state {
        SavedState::Queued => TransferState::Queued { place: None },
        SavedState::Paused => TransferState::Paused,
        SavedState::Completed => TransferState::Completed,
        SavedState::Failed { reason } => TransferState::Failed { reason },
    };
    StoredDownload {
        transfer: Transfer {
            id: TransferId(saved.id),
            direction: Direction::Download,
            username: saved.username,
            file: RemoteFile {
                path: saved.remote_path,
                size: saved.size,
                attributes: FileAttributes {
                    bitrate: saved.bitrate,
                    duration_secs: saved.duration_secs,
                    vbr: saved.vbr,
                    sample_rate: saved.sample_rate,
                    bit_depth: saved.bit_depth,
                },
            },
            local_path: saved.local_path,
            bytes_done: saved.bytes_done,
            state,
        },
        incomplete_path: saved.incomplete_path,
    }
}

/// Writes to a temporary file first, so a crash mid-save leaves the
/// previous list intact.
pub(super) fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let temp = path.with_extension("json.tmp");
    write_synced(&temp, text)?;
    std::fs::rename(&temp, path)?;
    sync_folder_of(path);
    Ok(())
}

/// Without the syncs, a power loss soon after the rename can leave an
/// empty file under the real name.
fn write_synced(path: &Path, text: &str) -> io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Makes the rename itself survive a power loss. Not every platform can
/// open a folder, and the rename has happened either way, so failures are
/// ignored.
fn sync_folder_of(path: &Path) {
    if let Some(folder) = path.parent()
        && let Ok(folder) = std::fs::File::open(folder)
    {
        let _ = folder.sync_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn download(id: u64, state: TransferState) -> StoredDownload {
        StoredDownload {
            transfer: Transfer {
                id: TransferId(id),
                direction: Direction::Download,
                username: "bob".into(),
                file: RemoteFile {
                    path: "Music\\Album\\a.mp3".into(),
                    size: 100,
                    attributes: FileAttributes {
                        bitrate: Some(320),
                        ..FileAttributes::default()
                    },
                },
                local_path: "/dl/bob/Album/a.mp3".into(),
                bytes_done: 40,
                state,
            },
            incomplete_path: format!("/inc/{id}-a.mp3").into(),
        }
    }

    #[test]
    fn finished_and_paused_downloads_round_trip() {
        let saved = vec![
            download(1, TransferState::Paused),
            download(2, TransferState::Completed),
            download(
                3,
                TransferState::Failed {
                    reason: "File not shared.".into(),
                },
            ),
            download(4, TransferState::Queued { place: None }),
        ];
        assert_eq!(decode(&encode(&saved)).unwrap(), saved);
    }

    #[test]
    fn running_downloads_come_back_queued() {
        let saved = vec![
            download(1, TransferState::Connecting),
            download(2, TransferState::InProgress { bytes_per_sec: 9 }),
            download(3, TransferState::Queued { place: Some(4) }),
        ];
        let restored = decode(&encode(&saved)).unwrap();
        for stored in &restored {
            assert_eq!(stored.transfer.state, TransferState::Queued { place: None });
            assert_eq!(stored.transfer.bytes_done, 40);
        }
    }

    #[test]
    fn a_broken_file_is_an_error() {
        assert!(decode("{ not json").is_err());
    }

    #[test]
    fn saving_replaces_the_file_in_one_step() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE_NAME);
        write_atomically(&path, "one").unwrap();
        write_atomically(&path, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        let leftovers: Vec<_> = std::fs::read_dir(folder.path()).unwrap().collect();
        assert_eq!(leftovers.len(), 1);
    }
}
