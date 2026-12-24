//! The state and key handling of each screen. Drawing lives in `ui`.

pub mod browse;
pub mod chat;
pub mod connect;
pub mod list;
pub mod login;
pub mod rooms;
pub mod search;
pub mod settings;
pub mod transfers;
pub mod users;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Search,
    Transfers,
    Browse,
    Chat,
    Rooms,
    Users,
    Settings,
}

impl Section {
    pub const ALL: [Self; 7] = [
        Self::Search,
        Self::Transfers,
        Self::Browse,
        Self::Chat,
        Self::Rooms,
        Self::Users,
        Self::Settings,
    ];

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Search => "Search",
            Self::Transfers => "Transfers",
            Self::Browse => "Browse",
            Self::Chat => "Chat",
            Self::Rooms => "Rooms",
            Self::Users => "Users",
            Self::Settings => "Settings",
        }
    }

    /// The number shown next to the section and used with F1-F7 / Alt+1-7.
    #[must_use]
    pub fn number(self) -> u8 {
        match self {
            Self::Search => 1,
            Self::Transfers => 2,
            Self::Browse => 3,
            Self::Chat => 4,
            Self::Rooms => 5,
            Self::Users => 6,
            Self::Settings => 7,
        }
    }

    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|section| section.number() == number)
    }
}

/// Keys that work everywhere once logged in, for the help overlay.
pub const GLOBAL_KEYS: &[(&str, &str)] = &[
    ("F1-F7", "Switch section (also Alt+1-7)"),
    ("Tab", "Next pane or field"),
    ("Esc", "Leave a field, close a dialog"),
    ("?", "This help"),
    ("q", "Quit (Ctrl+C anywhere)"),
];

/// Keys for one section, for the help overlay.
#[must_use]
pub fn section_keys(section: Section) -> &'static [(&'static str, &'static str)] {
    match section {
        Section::Search => search::KEYS,
        Section::Chat => chat::KEYS,
        Section::Rooms => rooms::KEYS,
        Section::Transfers => transfers::KEYS,
        Section::Browse => browse::KEYS,
        Section::Users => users::KEYS,
        Section::Settings => settings::KEYS,
    }
}
