use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::model::ScannedShares;

const MAGIC: &[u8] = b"slsk-shares";
/// Bump whenever the stored model changes shape, so old caches are ignored.
const FORMAT_VERSION: u32 = 1;

/// Reads a cache written by [`save_cache`]. A missing, corrupt or outdated
/// file gives `None`, and the caller falls back to a full scan.
#[must_use]
pub fn load_cache(path: &Path) -> Option<ScannedShares> {
    let bytes = fs::read(path).ok()?;
    let rest = bytes.strip_prefix(MAGIC)?;
    let (version, body) = rest.split_first_chunk::<4>()?;
    if u32::from_le_bytes(*version) != FORMAT_VERSION {
        return None;
    }
    match postcard::take_from_bytes(body) {
        Ok((scanned, [])) => Some(scanned),
        _ => None,
    }
}

/// Writes to a temporary file first, so a crash mid-save leaves the old cache
/// in place instead of a half-written one.
pub fn save_cache(path: &Path, scanned: &ScannedShares) -> io::Result<()> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    let bytes = postcard::to_extend(scanned, bytes).map_err(io::Error::other)?;

    let temporary = temporary_path(path);
    let mut file = fs::File::create(&temporary)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map_or_else(OsString::new, OsString::from);
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::model::{ScannedFile, ScannedFolder, ScannedShare, StoredAttributes, Timestamp};

    fn sample() -> ScannedShares {
        ScannedShares {
            shares: vec![ScannedShare {
                root: PathBuf::from("/home/me/Music"),
                virtual_name: "Music".to_string(),
                online: false,
                folders: vec![ScannedFolder {
                    relative_path: vec!["Sigur Rós".to_string()],
                    modified: Timestamp {
                        secs: 1_700_000_000,
                        nanos: 42,
                    },
                    files: vec![ScannedFile {
                        name: "01 Intro.flac".to_string(),
                        size: 12_345_678,
                        modified: Timestamp {
                            secs: 1_600_000_000,
                            nanos: 7,
                        },
                        attributes: StoredAttributes {
                            duration_secs: Some(95),
                            sample_rate: Some(44_100),
                            bit_depth: Some(24),
                            ..StoredAttributes::default()
                        },
                    }],
                }],
            }],
        }
    }

    #[test]
    fn round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shares.cache");

        save_cache(&path, &sample()).unwrap();

        assert_eq!(load_cache(&path), Some(sample()));
    }

    #[test]
    fn saving_replaces_the_previous_cache() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shares.cache");
        save_cache(&path, &sample()).unwrap();

        save_cache(&path, &ScannedShares::default()).unwrap();

        assert_eq!(load_cache(&path), Some(ScannedShares::default()));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn missing_file_loads_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_cache(&dir.path().join("nope")), None);
    }

    #[test]
    fn garbage_loads_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shares.cache");
        fs::write(&path, b"this is not a cache file at all").unwrap();
        assert_eq!(load_cache(&path), None);
    }

    #[test]
    fn truncated_file_loads_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shares.cache");
        save_cache(&path, &sample()).unwrap();
        let bytes = fs::read(&path).unwrap();

        for length in [0, 4, bytes.len() / 2, bytes.len() - 1] {
            fs::write(&path, &bytes[..length]).unwrap();
            assert_eq!(load_cache(&path), None, "length {length}");
        }
    }

    #[test]
    fn other_format_version_loads_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shares.cache");
        save_cache(&path, &sample()).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes[MAGIC.len()] ^= 0xff;
        fs::write(&path, &bytes).unwrap();

        assert_eq!(load_cache(&path), None);
    }

    #[test]
    fn trailing_bytes_load_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shares.cache");
        save_cache(&path, &sample()).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes.push(0);
        fs::write(&path, &bytes).unwrap();

        assert_eq!(load_cache(&path), None);
    }
}
