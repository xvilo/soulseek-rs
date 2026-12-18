//! OS-specific actions, kept in one place for the Windows and Linux ports.

use std::io;
use std::path::Path;

/// Opens the folder in Finder (or the platform's file manager).
pub fn open_folder(path: &Path) -> io::Result<()> {
    open::that_detached(path)
}
