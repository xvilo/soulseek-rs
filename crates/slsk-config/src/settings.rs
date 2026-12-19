//! User settings, stored as `settings.toml` in the config folder. Every
//! field has a default, so an older or partly hand-written file still loads.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use directories::UserDirs;
use serde::{Deserialize, Serialize};

use crate::paths::Paths;
use crate::theme::Color;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Settings {
    pub account: Account,
    pub network: Network,
    pub shares: Shares,
    pub downloads: Downloads,
    pub limits: Limits,
    pub appearance: Appearance,
    pub chat: Chat,
    pub users: Users,
    pub profile: Profile,
    pub updates: Updates,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Account {
    pub username: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Network {
    pub server_host: String,
    pub server_port: u16,
    pub listen_port: u16,
    pub port_mapping: bool,
}

pub const DEFAULT_LISTEN_PORT: u16 = 2234;

impl Default for Network {
    fn default() -> Self {
        Self {
            server_host: "server.slsknet.org".into(),
            server_port: 2242,
            listen_port: DEFAULT_LISTEN_PORT,
            port_mapping: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Shares {
    pub folders: Vec<PathBuf>,
    pub rescan_on_start: bool,
}

impl Default for Shares {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            rescan_on_start: true,
        }
    }
}

/// The folder paths depend on the machine, so they start empty here and are
/// filled in by `Settings::fill_path_defaults`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Downloads {
    pub folder: PathBuf,
    pub incomplete_folder: PathBuf,
    pub per_user_folders: bool,
}

impl Default for Downloads {
    fn default() -> Self {
        Self {
            folder: PathBuf::new(),
            incomplete_folder: PathBuf::new(),
            per_user_folders: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Limits {
    pub upload_slots: u32,
    pub max_upload_kib_s: Option<u32>,
    pub max_download_kib_s: Option<u32>,
    pub max_queued_files_per_user: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            upload_slots: 3,
            max_upload_kib_s: None,
            max_download_kib_s: None,
            max_queued_files_per_user: 500,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Cozy,
    Roomy,
}

/// How far apart the theme's background, surfaces and muted text sit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Contrast {
    Soft,
    #[default]
    Standard,
    High,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Corners {
    Square,
    #[default]
    Soft,
    Round,
}

/// The desktop app's typeface. `Custom` names any installed family.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Font {
    #[default]
    Bundled,
    System,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Appearance {
    pub theme: String,
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub accent: Option<Color>,
    pub density: Density,
    pub font_scale: f32,
    pub reduce_motion: bool,
    pub contrast: Contrast,
    pub corners: Corners,
    pub font: Font,
    pub terminal: Terminal,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            accent: None,
            density: Density::Cozy,
            font_scale: 1.0,
            reduce_motion: false,
            contrast: Contrast::Standard,
            corners: Corners::Soft,
            font: Font::Bundled,
            terminal: Terminal::default(),
        }
    }
}

/// Options only the terminal app reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Terminal {
    pub colors: TerminalColors,
    pub borders: Borders,
    pub glyphs: Glyphs,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum TerminalColors {
    /// Truecolour when the terminal says it has it, otherwise 256 colours.
    #[default]
    Auto,
    Truecolor,
    #[serde(rename = "256")]
    Ansi256,
    /// The terminal's own 16 colours and background, so its scheme shows.
    Terminal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Borders {
    #[default]
    Rules,
    Boxes,
    None,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Glyphs {
    #[default]
    Unicode,
    Ascii,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Chat {
    pub auto_join_rooms: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Users {
    pub buddies: Vec<String>,
    pub banned: Vec<String>,
    pub ignored: Vec<String>,
}

/// What other users see when they ask for our user info.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Profile {
    pub description: String,
    /// An image file sent along with the description.
    pub picture: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Updates {
    /// Release builds look for a newer version on GitHub at start and
    /// install it for the next start.
    pub check_on_start: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            check_on_start: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadOutcome {
    pub settings: Settings,
    /// Set when the file existed but couldn't be used. The UI shows it once.
    pub warning: Option<String>,
}

impl Settings {
    #[must_use]
    pub fn default_for(paths: &Paths) -> Self {
        let mut settings = Self::default();
        settings.fill_path_defaults(paths);
        settings
    }

    /// A broken file is kept as `settings.toml.bad` so the user's edits
    /// aren't lost when the defaults are saved over it.
    #[must_use]
    pub fn load(paths: &Paths) -> LoadOutcome {
        let file = paths.settings_file();
        let (mut settings, warning) = match std::fs::read_to_string(&file) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => (Self::default(), None),
            Err(err) => (
                Self::default(),
                Some(format!("Could not read {}: {err}", file.display())),
            ),
            Ok(text) => match toml::from_str::<Self>(&text) {
                Ok(settings) => (settings, None),
                Err(err) => {
                    let backup = file.with_extension("toml.bad");
                    let _ = std::fs::copy(&file, &backup);
                    (
                        Self::default(),
                        Some(format!(
                            "{} has an error and was set aside as {}: {err}",
                            file.display(),
                            backup.display()
                        )),
                    )
                }
            },
        };
        settings.fill_path_defaults(paths);
        settings.validate();
        LoadOutcome { settings, warning }
    }

    /// Writes to a temporary file first, so a crash mid-save leaves the
    /// previous settings intact.
    pub fn save(&self, paths: &Paths) -> io::Result<()> {
        let file = paths.settings_file();
        let temp = file.with_extension("toml.tmp");
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        write_synced(&temp, &text)?;
        std::fs::rename(&temp, &file)?;
        sync_folder_of(&file);
        Ok(())
    }

    pub fn validate(&mut self) {
        self.appearance.font_scale = self.appearance.font_scale.clamp(0.75, 1.5);
        self.limits.upload_slots = self.limits.upload_slots.clamp(1, 50);
        if self.network.listen_port == 0 {
            self.network.listen_port = DEFAULT_LISTEN_PORT;
        }
    }

    /// A relative folder, e.g. typed into the file by hand, would be
    /// resolved against wherever the app happened to start, so it is
    /// replaced like a missing one.
    pub fn fill_path_defaults(&mut self, paths: &Paths) {
        if !self.downloads.folder.is_absolute() {
            self.downloads.folder = UserDirs::new()
                .and_then(|dirs| dirs.download_dir().map(|dir| dir.join("Seek")))
                .unwrap_or_else(|| paths.data_dir.join("downloads"));
        }
        if !self.downloads.incomplete_folder.is_absolute() {
            self.downloads.incomplete_folder = paths.data_dir.join("incomplete");
        }
    }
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

    fn temp_paths() -> (tempfile::TempDir, Paths) {
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::under(root.path());
        paths.ensure_dirs().unwrap();
        (root, paths)
    }

    #[test]
    fn defaults_roundtrip_through_toml() {
        let (_root, paths) = temp_paths();
        let settings = Settings::default_for(&paths);
        let text = toml::to_string(&settings).unwrap();
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let (_root, paths) = temp_paths();
        std::fs::write(paths.settings_file(), "[account]\nusername = \"x\"\n").unwrap();
        let outcome = Settings::load(&paths);
        assert_eq!(outcome.warning, None);
        assert_eq!(outcome.settings.account.username, "x");
        assert_eq!(outcome.settings.network.server_port, 2242);
        assert_eq!(outcome.settings.limits.upload_slots, 3);
        assert_eq!(outcome.settings.appearance.theme, "dark");
    }

    #[test]
    fn updates_are_checked_unless_turned_off() {
        let (_root, paths) = temp_paths();
        assert!(Settings::load(&paths).settings.updates.check_on_start);
        std::fs::write(paths.settings_file(), "[updates]\ncheck_on_start = false\n").unwrap();
        assert!(!Settings::load(&paths).settings.updates.check_on_start);
    }

    #[test]
    fn a_dropped_translucent_option_is_ignored() {
        let (_root, paths) = temp_paths();
        std::fs::write(
            paths.settings_file(),
            "[appearance]\ntheme = \"ocean\"\ntranslucent = false\n",
        )
        .unwrap();
        let outcome = Settings::load(&paths);
        assert_eq!(outcome.warning, None);
        assert_eq!(outcome.settings.appearance.theme, "ocean");
    }

    #[test]
    fn appearance_written_before_the_redesign_still_loads() {
        let (_root, paths) = temp_paths();
        std::fs::write(
            paths.settings_file(),
            "[appearance]\ntheme = \"ocean\"\ndensity = \"compact\"\nfont_scale = 1.1\nreduce_motion = false\n",
        )
        .unwrap();
        let outcome = Settings::load(&paths);
        assert_eq!(outcome.warning, None);
        let appearance = outcome.settings.appearance;
        assert_eq!(appearance.theme, "ocean");
        assert_eq!(appearance.density, Density::Compact);
        assert_eq!(appearance.contrast, Contrast::Standard);
        assert_eq!(appearance.corners, Corners::Soft);
        assert_eq!(appearance.font, Font::Bundled);
        assert_eq!(appearance.terminal, Terminal::default());
    }

    #[test]
    fn new_appearance_options_parse() {
        let text = "theme = \"dark\"\ncontrast = \"high\"\ncorners = \"round\"\nfont = { custom = \"Inter\" }\n[terminal]\ncolors = \"256\"\nborders = \"boxes\"\nglyphs = \"ascii\"\n";
        let appearance: Appearance = toml::from_str(text).unwrap();
        assert_eq!(appearance.contrast, Contrast::High);
        assert_eq!(appearance.corners, Corners::Round);
        assert_eq!(appearance.font, Font::Custom("Inter".into()));
        assert_eq!(
            appearance.terminal,
            Terminal {
                colors: TerminalColors::Ansi256,
                borders: Borders::Boxes,
                glyphs: Glyphs::Ascii,
            }
        );
        let again: Appearance = toml::from_str(&toml::to_string(&appearance).unwrap()).unwrap();
        assert_eq!(again, appearance);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let (_root, paths) = temp_paths();
        let outcome = Settings::load(&paths);
        assert_eq!(outcome.warning, None);
        assert_eq!(outcome.settings, Settings::default_for(&paths));
    }

    #[test]
    fn relative_download_folders_fall_back_to_the_defaults() {
        let (_root, paths) = temp_paths();
        std::fs::write(
            paths.settings_file(),
            "[downloads]\nfolder = \"Downloads\"\nincomplete_folder = \"\"\n",
        )
        .unwrap();
        let defaults = Settings::default_for(&paths).downloads;

        let loaded = Settings::load(&paths).settings.downloads;

        assert_eq!(loaded.folder, defaults.folder);
        assert_eq!(loaded.incomplete_folder, defaults.incomplete_folder);
    }

    #[test]
    fn invalid_file_falls_back_and_keeps_copy() {
        let (_root, paths) = temp_paths();
        std::fs::write(paths.settings_file(), "[network]\nlisten_port = \"abc\"\n").unwrap();
        let outcome = Settings::load(&paths);
        assert!(outcome.warning.is_some());
        assert_eq!(outcome.settings, Settings::default_for(&paths));
        assert!(paths.settings_file().with_extension("toml.bad").exists());
    }

    #[test]
    fn save_is_atomic_rename() {
        let (_root, paths) = temp_paths();
        let mut settings = Settings::default_for(&paths);
        settings.account.username = "saved".into();
        settings.appearance.accent = Some(Color { r: 1, g: 2, b: 3 });
        settings.save(&paths).unwrap();

        assert!(!paths.settings_file().with_extension("toml.tmp").exists());
        assert_eq!(Settings::load(&paths).settings, settings);
    }

    #[test]
    fn validate_clamps_font_scale() {
        let (_root, paths) = temp_paths();
        let mut settings = Settings::default_for(&paths);
        settings.appearance.font_scale = 3.0;
        settings.limits.upload_slots = 0;
        settings.network.listen_port = 0;
        settings.validate();
        assert!((settings.appearance.font_scale - 1.5).abs() < f32::EPSILON);
        assert_eq!(settings.limits.upload_slots, 1);
        assert_eq!(settings.network.listen_port, 2234);
    }
}
