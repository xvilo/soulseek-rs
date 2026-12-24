//! Settings as one scrolling form. Every change is saved straight away
//! through `Command::UpdateSettings`; there is no separate save step.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use slsk_config::servers::SavedServer;
use slsk_config::settings::{
    Borders, BrowsePermission, Contrast, Density, Glyphs, Settings, TerminalAlert, TerminalColors,
};
use slsk_config::theme::{Color, ThemeLibrary};
use slsk_core::api::Command;

use crate::app::{Action, Context};
use crate::screens::list::move_selection;
use crate::widgets::text_field::TextField;

pub const KEYS: &[(&str, &str)] = &[
    ("↑ ↓", "Choose a setting"),
    ("Enter", "Edit, or run an action"),
    ("Space", "Turn a switch on or off"),
    ("← →", "Pick the previous / next choice"),
    ("x", "Remove a shared folder or a server"),
    ("Esc", "Cancel an edit"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    ThisComputer,
    Server(usize),
    AddServer,
    Username,
    ListenPort,
    PortMapping,
    CheckPort,
    SharedFolder(usize),
    AddShare,
    Rescan,
    BrowsableBy,
    DownloadFolder,
    IncompleteFolder,
    PerUserFolders,
    UploadSlots,
    UploadLimit,
    DownloadLimit,
    QueuedFilesPerUser,
    Theme,
    Accent,
    Contrast,
    Density,
    ReduceMotion,
    FontScale,
    Colors,
    Borders,
    Glyphs,
    NotifyPrivateMessages,
    NotifyMentions,
    NotifyBrowses,
    NotifyDownloads,
    NotifyUploads,
    TerminalAlert,
    CheckForUpdates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Switch,
    Choice,
    Button,
    /// Shown for completeness but only the desktop app uses it.
    Disabled,
}

impl Item {
    #[must_use]
    pub fn group(self) -> &'static str {
        match self {
            Self::ThisComputer | Self::Server(_) | Self::AddServer => "Servers",
            Self::Username => "Account",
            Self::ListenPort | Self::PortMapping | Self::CheckPort => "Network",
            Self::SharedFolder(_) | Self::AddShare | Self::Rescan | Self::BrowsableBy => "Shares",
            Self::DownloadFolder | Self::IncompleteFolder | Self::PerUserFolders => "Downloads",
            Self::UploadSlots
            | Self::UploadLimit
            | Self::DownloadLimit
            | Self::QueuedFilesPerUser => "Limits",
            Self::Theme
            | Self::Accent
            | Self::Contrast
            | Self::Density
            | Self::ReduceMotion
            | Self::FontScale => "Appearance",
            Self::Colors | Self::Borders | Self::Glyphs => "Terminal",
            Self::NotifyPrivateMessages
            | Self::NotifyMentions
            | Self::NotifyBrowses
            | Self::NotifyDownloads
            | Self::NotifyUploads
            | Self::TerminalAlert => "Notifications",
            Self::CheckForUpdates => "Updates",
        }
    }

    #[must_use]
    pub fn label(self, settings: &Settings, servers: Option<&ServerList>) -> String {
        let label = match self {
            Self::ThisComputer => "This computer",
            Self::Server(index) => {
                return servers
                    .and_then(|list| list.servers.get(index))
                    .map_or_else(String::new, |server| server.name.clone());
            }
            Self::AddServer => "Add a server…",
            Self::Username => "Username",
            Self::ListenPort => "Listen port",
            Self::PortMapping => "Port mapping (UPnP / NAT-PMP)",
            Self::CheckPort => "Check the port",
            Self::SharedFolder(index) => {
                return settings
                    .shares
                    .folders
                    .get(index)
                    .map_or_else(String::new, |folder| folder.display().to_string());
            }
            Self::AddShare => "Add a folder…",
            Self::Rescan => "Rescan shares",
            Self::BrowsableBy => "Who may browse",
            Self::DownloadFolder => "Download folder",
            Self::IncompleteFolder => "Incomplete downloads",
            Self::PerUserFolders => "A folder per user",
            Self::UploadSlots => "Upload slots",
            Self::UploadLimit => "Upload speed limit",
            Self::DownloadLimit => "Download speed limit",
            Self::QueuedFilesPerUser => "Queued files per user",
            Self::Theme => "Theme",
            Self::Accent => "Accent colour",
            Self::Contrast => "Contrast",
            Self::Density => "Density",
            Self::ReduceMotion => "Reduce motion",
            Self::FontScale => "Font scale",
            Self::Colors => "Colours",
            Self::Borders => "Borders",
            Self::Glyphs => "Characters",
            Self::NotifyPrivateMessages => "Private messages",
            Self::NotifyMentions => "My name said in a room",
            Self::NotifyBrowses => "Someone browses my shares",
            Self::NotifyDownloads => "Downloads finish or fail",
            Self::NotifyUploads => "Someone queues files from me",
            Self::TerminalAlert => "How to alert",
            Self::CheckForUpdates => "Check for updates at start",
        };
        label.to_owned()
    }

    #[must_use]
    pub fn kind(self) -> Kind {
        match self {
            Self::PortMapping
            | Self::PerUserFolders
            | Self::ReduceMotion
            | Self::NotifyPrivateMessages
            | Self::NotifyMentions
            | Self::NotifyBrowses
            | Self::NotifyDownloads
            | Self::NotifyUploads
            | Self::CheckForUpdates => Kind::Switch,
            Self::Theme
            | Self::Contrast
            | Self::Density
            | Self::Colors
            | Self::Borders
            | Self::Glyphs
            | Self::BrowsableBy
            | Self::TerminalAlert => Kind::Choice,
            Self::SharedFolder(_)
            | Self::Rescan
            | Self::CheckPort
            | Self::ThisComputer
            | Self::Server(_)
            | Self::AddServer => Kind::Button,
            Self::FontScale => Kind::Disabled,
            Self::Username
            | Self::ListenPort
            | Self::AddShare
            | Self::DownloadFolder
            | Self::IncompleteFolder
            | Self::UploadSlots
            | Self::UploadLimit
            | Self::DownloadLimit
            | Self::QueuedFilesPerUser
            | Self::Accent => Kind::Text,
        }
    }

    /// The value as shown next to the label.
    #[must_use]
    pub fn value(
        self,
        settings: &Settings,
        themes: &ThemeLibrary,
        servers: Option<&ServerList>,
    ) -> String {
        let switch = |on: bool| if on { "On" } else { "Off" }.to_owned();
        let limit = |kib: Option<u32>| {
            kib.map_or_else(|| "Unlimited".to_owned(), |kib| format!("{kib} KiB/s"))
        };
        let current = servers.and_then(|list| list.current.as_deref());
        let server_state = |url: Option<&str>| {
            if url == current {
                "In use".to_owned()
            } else if url.is_some() {
                "Enter to switch, x to forget".to_owned()
            } else {
                "Enter to switch".to_owned()
            }
        };
        match self {
            Self::ThisComputer => server_state(None),
            Self::Server(index) => server_state(
                servers
                    .and_then(|list| list.servers.get(index))
                    .map(|server| server.url.as_str()),
            ),
            Self::AddServer => "By address or pairing link".into(),
            Self::Username => settings.account.username.clone(),
            Self::ListenPort => settings.network.listen_port.to_string(),
            Self::PortMapping => switch(settings.network.port_mapping),
            Self::CheckForUpdates => switch(settings.updates.check_on_start),
            Self::SharedFolder(_) => "x to remove".into(),
            Self::AddShare | Self::Rescan | Self::CheckPort => String::new(),
            Self::BrowsableBy => match settings.shares.browsable_by {
                BrowsePermission::Everyone => "Everyone",
                BrowsePermission::Buddies => "Buddies only",
                BrowsePermission::Nobody => "Nobody",
            }
            .to_owned(),
            Self::NotifyPrivateMessages => switch(settings.notifications.private_messages),
            Self::NotifyMentions => switch(settings.notifications.mentions),
            Self::NotifyBrowses => switch(settings.notifications.browses),
            Self::NotifyDownloads => switch(settings.notifications.downloads),
            Self::NotifyUploads => switch(settings.notifications.uploads),
            Self::TerminalAlert => match settings.notifications.terminal {
                TerminalAlert::Off => "Notice line only",
                TerminalAlert::Bell => "Bell",
                TerminalAlert::Desktop => "Desktop notification",
            }
            .to_owned(),
            Self::DownloadFolder => settings.downloads.folder.display().to_string(),
            Self::IncompleteFolder => settings.downloads.incomplete_folder.display().to_string(),
            Self::PerUserFolders => switch(settings.downloads.per_user_folders),
            Self::UploadSlots => settings.limits.upload_slots.to_string(),
            Self::UploadLimit => limit(settings.limits.max_upload_kib_s),
            Self::DownloadLimit => limit(settings.limits.max_download_kib_s),
            Self::QueuedFilesPerUser => settings.limits.max_queued_files_per_user.to_string(),
            Self::Theme => themes.get(&settings.appearance.theme).map_or_else(
                || settings.appearance.theme.clone(),
                |theme| theme.name.clone(),
            ),
            Self::Accent => settings
                .appearance
                .accent
                .map_or_else(|| "Theme default".to_owned(), Color::to_hex),
            Self::Density => match settings.appearance.density {
                Density::Compact => "Compact",
                Density::Cozy => "Cozy",
                Density::Roomy => "Roomy",
            }
            .to_owned(),
            Self::ReduceMotion => switch(settings.appearance.reduce_motion),
            Self::Contrast => match settings.appearance.contrast {
                Contrast::Soft => "Soft",
                Contrast::Standard => "Standard",
                Contrast::High => "High",
            }
            .to_owned(),
            Self::Colors => match settings.appearance.terminal.colors {
                TerminalColors::Auto => "Automatic",
                TerminalColors::Truecolor => "Truecolour",
                TerminalColors::Ansi256 => "256 colours",
                TerminalColors::Terminal => "Terminal's own",
            }
            .to_owned(),
            Self::Borders => match settings.appearance.terminal.borders {
                Borders::Rules => "Rules",
                Borders::Boxes => "Boxes",
                Borders::None => "None",
            }
            .to_owned(),
            Self::Glyphs => match settings.appearance.terminal.glyphs {
                Glyphs::Unicode => "Unicode",
                Glyphs::Ascii => "ASCII",
            }
            .to_owned(),
            Self::FontScale => format!("{:.2}×  desktop app only", settings.appearance.font_scale),
        }
    }

    /// What goes in the text field when editing starts.
    fn edit_text(self, settings: &Settings) -> String {
        match self {
            Self::Username => settings.account.username.clone(),
            Self::ListenPort => settings.network.listen_port.to_string(),
            Self::DownloadFolder => settings.downloads.folder.display().to_string(),
            Self::IncompleteFolder => settings.downloads.incomplete_folder.display().to_string(),
            Self::UploadSlots => settings.limits.upload_slots.to_string(),
            Self::QueuedFilesPerUser => settings.limits.max_queued_files_per_user.to_string(),
            Self::UploadLimit => settings
                .limits
                .max_upload_kib_s
                .map_or_else(String::new, |kib| kib.to_string()),
            Self::DownloadLimit => settings
                .limits
                .max_download_kib_s
                .map_or_else(String::new, |kib| kib.to_string()),
            Self::Accent => settings
                .appearance
                .accent
                .map_or_else(String::new, Color::to_hex),
            Self::AddShare
            | Self::ThisComputer
            | Self::Server(_)
            | Self::AddServer
            | Self::PortMapping
            | Self::CheckPort
            | Self::SharedFolder(_)
            | Self::Rescan
            | Self::PerUserFolders
            | Self::Theme
            | Self::Contrast
            | Self::Density
            | Self::ReduceMotion
            | Self::FontScale
            | Self::Colors
            | Self::Borders
            | Self::Glyphs
            | Self::BrowsableBy
            | Self::NotifyPrivateMessages
            | Self::NotifyMentions
            | Self::NotifyBrowses
            | Self::NotifyDownloads
            | Self::NotifyUploads
            | Self::TerminalAlert
            | Self::CheckForUpdates => String::new(),
        }
    }

    /// Stores typed text into `settings`, or explains what's wrong with it.
    fn apply_text(self, settings: &mut Settings, text: &str) -> Result<(), String> {
        let text = text.trim();
        let number = |text: &str| {
            text.parse::<u32>()
                .map_err(|_| "Enter a whole number.".to_owned())
        };
        let optional_limit = |text: &str| {
            if text.is_empty() {
                Ok(None)
            } else {
                number(text).map(Some)
            }
        };
        match self {
            Self::Username => {
                if text.is_empty() {
                    return Err("The username can't be empty.".into());
                }
                text.clone_into(&mut settings.account.username);
            }
            Self::ListenPort => {
                settings.network.listen_port = text
                    .parse::<u16>()
                    .ok()
                    .filter(|port| *port > 0)
                    .ok_or("Enter a port from 1 to 65535.")?;
            }
            Self::AddShare => {
                if text.is_empty() {
                    return Err("Type the path of a folder to share.".into());
                }
                settings.shares.folders.push(expand_home(text));
            }
            Self::DownloadFolder => settings.downloads.folder = full_path(text)?,
            Self::IncompleteFolder => settings.downloads.incomplete_folder = full_path(text)?,
            Self::UploadSlots => {
                let slots = number(text)?;
                if !(1..=50).contains(&slots) {
                    return Err("Use between 1 and 50 upload slots.".into());
                }
                settings.limits.upload_slots = slots;
            }
            Self::UploadLimit => settings.limits.max_upload_kib_s = optional_limit(text)?,
            Self::DownloadLimit => settings.limits.max_download_kib_s = optional_limit(text)?,
            Self::QueuedFilesPerUser => settings.limits.max_queued_files_per_user = number(text)?,
            Self::Accent => {
                settings.appearance.accent = if text.is_empty() {
                    None
                } else {
                    Some(
                        Color::parse(text)
                            .map_err(|_| "Use the form #rrggbb, or leave it empty.".to_owned())?,
                    )
                };
            }
            Self::ThisComputer
            | Self::Server(_)
            | Self::AddServer
            | Self::PortMapping
            | Self::CheckPort
            | Self::SharedFolder(_)
            | Self::Rescan
            | Self::PerUserFolders
            | Self::Theme
            | Self::Contrast
            | Self::Density
            | Self::ReduceMotion
            | Self::FontScale
            | Self::Colors
            | Self::Borders
            | Self::Glyphs
            | Self::BrowsableBy
            | Self::NotifyPrivateMessages
            | Self::NotifyMentions
            | Self::NotifyBrowses
            | Self::NotifyDownloads
            | Self::NotifyUploads
            | Self::TerminalAlert
            | Self::CheckForUpdates => {}
        }
        Ok(())
    }
}

/// `~/Music` is what people type; the engine needs the real path.
fn expand_home(text: &str) -> PathBuf {
    match (text.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(text),
    }
}

/// A relative folder would be resolved against wherever the terminal
/// happened to be when Seek started.
fn full_path(text: &str) -> Result<PathBuf, String> {
    let path = expand_home(text);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err("Use a full path, such as ~/Downloads/Seek.".into())
    }
}

/// The `seekd` servers this app knows, and the one it runs against.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerList {
    pub servers: Vec<SavedServer>,
    /// The URL of the server in use; `None` is this computer.
    pub current: Option<String>,
}

/// Every row, in the order shown. `settings_elsewhere` leaves out what only
/// this machine's settings file controls, for a front-end attached to a
/// `seekd` with its own. Without `servers` the app can't switch.
#[must_use]
pub fn items(
    settings: &Settings,
    settings_elsewhere: bool,
    servers: Option<&ServerList>,
) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(list) = servers {
        items.push(Item::ThisComputer);
        items.extend((0..list.servers.len()).map(Item::Server));
        items.push(Item::AddServer);
    }
    items.extend([
        Item::Username,
        Item::ListenPort,
        Item::PortMapping,
        Item::CheckPort,
    ]);
    items.extend((0..settings.shares.folders.len()).map(Item::SharedFolder));
    items.extend([
        Item::AddShare,
        Item::Rescan,
        Item::BrowsableBy,
        Item::DownloadFolder,
        Item::IncompleteFolder,
        Item::PerUserFolders,
        Item::UploadSlots,
        Item::UploadLimit,
        Item::DownloadLimit,
        Item::QueuedFilesPerUser,
        Item::Theme,
        Item::Accent,
        Item::Contrast,
        Item::Density,
        Item::ReduceMotion,
        Item::FontScale,
        Item::Colors,
        Item::Borders,
        Item::Glyphs,
        Item::NotifyPrivateMessages,
        Item::NotifyMentions,
        Item::NotifyBrowses,
        Item::NotifyDownloads,
        Item::NotifyUploads,
        Item::TerminalAlert,
    ]);
    if !settings_elsewhere {
        items.push(Item::CheckForUpdates);
    }
    items
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsScreen {
    pub selected: usize,
    pub offset: usize,
    pub editing: Option<TextField>,
    pub error: Option<String>,
    pub settings_elsewhere: bool,
    pub servers: Option<ServerList>,
}

impl SettingsScreen {
    #[must_use]
    pub fn is_typing(&self) -> bool {
        self.editing.is_some()
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) {
        let Some(mut settings) = cx.state.settings.clone() else {
            return;
        };
        let items = items(&settings, self.settings_elsewhere, self.servers.as_ref());
        if let Some(field) = &mut self.editing {
            let item = items[self.selected.min(items.len() - 1)];
            match key.code {
                KeyCode::Enter => match item.apply_text(&mut settings, field.value()) {
                    Ok(()) => {
                        self.editing = None;
                        self.error = None;
                        cx.act(Action::SaveSettings(Box::new(settings)));
                    }
                    Err(error) => self.error = Some(error),
                },
                KeyCode::Esc => {
                    self.editing = None;
                    self.error = None;
                }
                _ => {
                    field.handle_key(key);
                }
            }
            return;
        }
        if move_selection(&mut self.selected, items.len(), key.code) {
            self.error = None;
            return;
        }
        let item = items[self.selected.min(items.len() - 1)];
        let changed = match (item.kind(), key.code) {
            (Kind::Text, KeyCode::Enter) => {
                self.editing = Some(TextField::with_value(&item.edit_text(&settings)));
                false
            }
            (Kind::Switch, KeyCode::Enter | KeyCode::Char(' ')) => {
                toggle(item, &mut settings);
                true
            }
            (Kind::Choice, KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right) => {
                cycle(item, &mut settings, cx.themes, true);
                true
            }
            (Kind::Choice, KeyCode::Left) => {
                cycle(item, &mut settings, cx.themes, false);
                true
            }
            (Kind::Button, KeyCode::Enter) if item == Item::Rescan => {
                cx.send(Command::RescanShares);
                false
            }
            (Kind::Button, KeyCode::Enter) if item == Item::CheckPort => {
                // A seekd that can't check the port never reports a check.
                if cx.state.port_check.is_some() {
                    cx.send(Command::CheckPort);
                } else {
                    self.error = Some("The port can't be checked right now.".into());
                }
                false
            }
            (Kind::Button, KeyCode::Enter) if item == Item::ThisComputer => {
                cx.act(Action::SwitchServer(None));
                false
            }
            (Kind::Button, KeyCode::Enter) if item == Item::AddServer => {
                cx.act(Action::OpenConnect);
                false
            }
            (Kind::Button, KeyCode::Enter) => {
                if let Some(server) = self.server_at(item) {
                    cx.act(Action::SwitchServer(Some(server)));
                }
                false
            }
            (Kind::Button, KeyCode::Char('x') | KeyCode::Delete) => match item {
                Item::SharedFolder(index) => {
                    settings.shares.folders.remove(index);
                    true
                }
                Item::Server(_) => {
                    if let Some(server) = self.server_at(item) {
                        cx.act(Action::ForgetServer(server));
                    }
                    false
                }
                _ => false,
            },
            _ => false,
        };
        if changed {
            cx.act(Action::SaveSettings(Box::new(settings)));
        }
    }
}

impl SettingsScreen {
    fn server_at(&self, item: Item) -> Option<SavedServer> {
        let Item::Server(index) = item else {
            return None;
        };
        self.servers.as_ref()?.servers.get(index).cloned()
    }
}

fn toggle(item: Item, settings: &mut Settings) {
    let switch = match item {
        Item::PortMapping => &mut settings.network.port_mapping,
        Item::PerUserFolders => &mut settings.downloads.per_user_folders,
        Item::ReduceMotion => &mut settings.appearance.reduce_motion,
        Item::CheckForUpdates => &mut settings.updates.check_on_start,
        Item::NotifyPrivateMessages => &mut settings.notifications.private_messages,
        Item::NotifyMentions => &mut settings.notifications.mentions,
        Item::NotifyBrowses => &mut settings.notifications.browses,
        Item::NotifyDownloads => &mut settings.notifications.downloads,
        Item::NotifyUploads => &mut settings.notifications.uploads,
        _ => return,
    };
    *switch = !*switch;
}

fn cycle(item: Item, settings: &mut Settings, themes: &ThemeLibrary, forward: bool) {
    let step = |index: usize, len: usize| {
        if forward {
            (index + 1) % len
        } else {
            (index + len - 1) % len
        }
    };
    match item {
        Item::Theme => {
            let ids = themes.ids();
            let index = ids
                .iter()
                .position(|id| *id == settings.appearance.theme)
                .unwrap_or(0);
            ids[step(index, ids.len())].clone_into(&mut settings.appearance.theme);
        }
        Item::Density => {
            let densities = [Density::Compact, Density::Cozy, Density::Roomy];
            settings.appearance.density = next(&densities, settings.appearance.density, step);
        }
        Item::Contrast => {
            let levels = [Contrast::Soft, Contrast::Standard, Contrast::High];
            settings.appearance.contrast = next(&levels, settings.appearance.contrast, step);
        }
        Item::Colors => {
            let modes = [
                TerminalColors::Auto,
                TerminalColors::Truecolor,
                TerminalColors::Ansi256,
                TerminalColors::Terminal,
            ];
            let terminal = &mut settings.appearance.terminal;
            terminal.colors = next(&modes, terminal.colors, step);
        }
        Item::Borders => {
            let borders = [Borders::Rules, Borders::Boxes, Borders::None];
            let terminal = &mut settings.appearance.terminal;
            terminal.borders = next(&borders, terminal.borders, step);
        }
        Item::BrowsableBy => {
            let who = [
                BrowsePermission::Everyone,
                BrowsePermission::Buddies,
                BrowsePermission::Nobody,
            ];
            settings.shares.browsable_by = next(&who, settings.shares.browsable_by, step);
        }
        Item::TerminalAlert => {
            let ways = [
                TerminalAlert::Off,
                TerminalAlert::Bell,
                TerminalAlert::Desktop,
            ];
            let notifications = &mut settings.notifications;
            notifications.terminal = next(&ways, notifications.terminal, step);
        }
        Item::Glyphs => {
            let sets = [Glyphs::Unicode, Glyphs::Ascii];
            let terminal = &mut settings.appearance.terminal;
            terminal.glyphs = next(&sets, terminal.glyphs, step);
        }
        _ => {}
    }
}

fn next<T: Copy + PartialEq>(choices: &[T], current: T, step: impl Fn(usize, usize) -> usize) -> T {
    let index = choices
        .iter()
        .position(|choice| *choice == current)
        .unwrap_or(0);
    choices[step(index, choices.len())]
}
