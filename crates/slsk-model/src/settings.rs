//! User settings. Every field has a default, so an older or partly
//! hand-written file still loads. `slsk-config` reads and writes them as
//! `settings.toml`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::color::Color;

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
    pub notifications: Notifications,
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
            server_host: String::new(),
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
    pub browsable_by: BrowsePermission,
}

impl Default for Shares {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            rescan_on_start: true,
            browsable_by: BrowsePermission::Everyone,
        }
    }
}

/// Who may browse our shares. Anyone else gets an empty list, as banned
/// users do. Searches and downloads are not affected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum BrowsePermission {
    #[default]
    Everyone,
    Buddies,
    Nobody,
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

/// Which events notify. Uploads starting is off by default: on a busy
/// share it would notify all day.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Notifications {
    /// Someone browses our shares, or tries to.
    pub browses: bool,
    pub private_messages: bool,
    /// A room line that says our username.
    pub mentions: bool,
    /// Someone queues files to download from us.
    pub uploads: bool,
    /// One of our downloads, or a folder of them, finishes or fails.
    pub downloads: bool,
    /// How the terminal app gets our attention.
    pub terminal: TerminalAlert,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            browses: true,
            private_messages: true,
            mentions: true,
            uploads: false,
            downloads: true,
            terminal: TerminalAlert::Bell,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum TerminalAlert {
    /// Only the notice line.
    Off,
    /// The notice line and the terminal bell.
    #[default]
    Bell,
    /// The notice line and a desktop notification through OSC 9 or 777,
    /// for terminals that support them.
    Desktop,
}

impl Settings {
    pub fn validate(&mut self) {
        self.appearance.font_scale = self.appearance.font_scale.clamp(0.75, 1.5);
        self.limits.upload_slots = self.limits.upload_slots.clamp(1, 50);
        if self.network.listen_port == 0 {
            self.network.listen_port = DEFAULT_LISTEN_PORT;
        }
    }
}
