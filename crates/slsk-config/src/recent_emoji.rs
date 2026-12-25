//! The emoji picked last on this computer, kept in `emoji.toml` in the
//! config folder.

use std::io;

use serde::{Deserialize, Serialize};

use crate::paths::Paths;

/// Two rows of the picker.
const MAX: usize = 18;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentEmoji {
    /// Newest first.
    pub recent: Vec<String>,
}

impl RecentEmoji {
    fn file(paths: &Paths) -> std::path::PathBuf {
        paths.config_dir.join("emoji.toml")
    }

    /// A missing or unreadable file is an empty list.
    #[must_use]
    pub fn load(paths: &Paths) -> Self {
        std::fs::read_to_string(Self::file(paths))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        std::fs::create_dir_all(&paths.config_dir)?;
        std::fs::write(Self::file(paths), text)
    }

    pub fn add(&mut self, emoji: &str) {
        self.recent.retain(|other| other != emoji);
        self.recent.insert(0, emoji.to_owned());
        self.recent.truncate(MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_comes_first_and_only_once() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::under(folder.path());
        let mut recent = RecentEmoji::load(&paths);
        assert_eq!(recent, RecentEmoji::default());
        for emoji in ["🎧", "🔥", "🎧"] {
            recent.add(emoji);
        }
        recent.save(&paths).unwrap();
        assert_eq!(RecentEmoji::load(&paths).recent, ["🎧", "🔥"]);

        for number in 0..30 {
            recent.add(&number.to_string());
        }
        assert_eq!(recent.recent.len(), MAX);
        assert_eq!(recent.recent[0], "29");
    }
}
