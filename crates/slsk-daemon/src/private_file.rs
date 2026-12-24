//! Small files in the data folder that only their owner may read.

use std::io::Write as _;
use std::path::Path;

/// Writes a new file and renames it over the old one, so a crash never
/// leaves half a file. It's synced first: without that, a power cut can keep
/// the rename and lose the contents.
pub fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("json.new");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&temporary, path)
}
