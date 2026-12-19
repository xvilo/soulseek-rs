//! Keeps a second copy of the app from running against the same files.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Write};

use thiserror::Error;

use crate::paths::Paths;

#[derive(Debug, Error)]
pub enum LockError {
    #[error("Seek is already running")]
    AlreadyRunning,
    #[error("could not create the lock file: {0}")]
    Io(#[from] io::Error),
}

/// Held for as long as the app runs. The OS releases the lock when the
/// process exits, so a crash never leaves a stale lock behind.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

impl InstanceLock {
    pub fn acquire(paths: &Paths) -> Result<Self, LockError> {
        std::fs::create_dir_all(&paths.data_dir)?;
        // Not truncated on open: if another instance holds the lock, its PID
        // must stay readable.
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(paths.lock_file())?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(LockError::AlreadyRunning),
            Err(TryLockError::Error(err)) => return Err(LockError::Io(err)),
        }
        file.set_len(0)?;
        writeln!(file, "{}", std::process::id())?;
        Ok(Self { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> (tempfile::TempDir, Paths) {
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::under(root.path());
        (root, paths)
    }

    #[test]
    fn second_lock_is_refused() {
        let (_root, paths) = temp_paths();
        let _first = InstanceLock::acquire(&paths).unwrap();
        assert!(matches!(
            InstanceLock::acquire(&paths),
            Err(LockError::AlreadyRunning)
        ));
    }

    #[test]
    fn lock_is_released_on_drop() {
        let (_root, paths) = temp_paths();
        drop(InstanceLock::acquire(&paths).unwrap());
        assert!(InstanceLock::acquire(&paths).is_ok());
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "Windows locks are mandatory: no other handle can read the file while it is locked"
    )]
    fn lock_file_holds_pid() {
        let (_root, paths) = temp_paths();
        let _lock = InstanceLock::acquire(&paths).unwrap();
        let text = std::fs::read_to_string(paths.lock_file()).unwrap();
        assert_eq!(text.trim(), std::process::id().to_string());
    }
}
