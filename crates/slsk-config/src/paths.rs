use std::io;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl Paths {
    /// The standard per-user folders for this OS, e.g.
    /// `~/Library/Application Support/org.soulseek-rs.Seek` on macOS.
    #[must_use]
    pub fn platform() -> Option<Self> {
        let dirs = ProjectDirs::from("org", "soulseek-rs", "Seek")?;
        Some(Self {
            config_dir: dirs.config_dir().to_path_buf(),
            data_dir: dirs.data_dir().to_path_buf(),
            cache_dir: dirs.cache_dir().to_path_buf(),
        })
    }

    /// Keeps everything under one folder, for tests and separate profiles.
    #[must_use]
    pub fn under(root: &Path) -> Self {
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            cache_dir: root.join("cache"),
        }
    }

    #[must_use]
    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.toml")
    }

    #[must_use]
    pub fn themes_dir(&self) -> PathBuf {
        self.config_dir.join("themes")
    }

    #[must_use]
    pub fn lock_file(&self) -> PathBuf {
        self.data_dir.join("seek.lock")
    }

    pub fn ensure_dirs(&self) -> io::Result<()> {
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.cache_dir,
            &self.themes_dir(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_puts_files_in_expected_places() {
        let paths = Paths::under(Path::new("/x"));
        assert_eq!(paths.settings_file(), Path::new("/x/config/settings.toml"));
        assert_eq!(paths.themes_dir(), Path::new("/x/config/themes"));
        assert_eq!(paths.lock_file(), Path::new("/x/data/seek.lock"));
    }

    #[test]
    fn ensure_dirs_creates_all() {
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::under(root.path());
        paths.ensure_dirs().unwrap();
        for dir in [
            &paths.config_dir,
            &paths.data_dir,
            &paths.cache_dir,
            &paths.themes_dir(),
        ] {
            assert!(dir.is_dir(), "{} missing", dir.display());
        }
    }
}
