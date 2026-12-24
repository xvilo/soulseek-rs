//! The whole UI's state: what the engine told us (`AppState`) plus what only
//! the terminal cares about (focus, selections, typed text). Key presses and
//! engine events come in here; commands go out through the `Client`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::FixedOffset;
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use slsk_config::credentials::CredentialStore;
use slsk_config::resolved::ResolvedTheme;
pub use slsk_config::servers::ServerFiles;
use slsk_config::servers::{SavedServer, Servers};
use slsk_config::settings::Settings;
use slsk_config::theme::ThemeLibrary;
use slsk_core::Client;
use slsk_core::alert::{Alert, AlertTarget, alert_for};
use slsk_core::api::{Command, ConnectionState, Event, NoticeLevel};
use slsk_core::remote::{Launch, PairingLink, save_server};
use slsk_core::state::{AppState, Notice};
use slsk_core::throughput::{Speeds, ThroughputHistory};

use crate::alerts::{DesktopEscape, terminal_output};
use crate::screens::Section;
use crate::screens::browse::BrowseScreen;
use crate::screens::chat::ChatScreen;
use crate::screens::connect::{ConnectAction, ConnectForm, Place};
use crate::screens::login::{LoginFocus, LoginForm, LoginRequest};
use crate::screens::rooms::RoomsScreen;
use crate::screens::search::SearchScreen;
use crate::screens::settings::{ServerList, SettingsScreen};
use crate::screens::transfers::TransfersScreen;
use crate::screens::users::UsersScreen;
use crate::theme::{ColorMode, Theme};
use crate::ui::tabs;

const TOAST_DURATION: Duration = Duration::from_secs(6);
const SPEED_SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

/// Things a screen asks for that reach beyond itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Show(Section),
    Browse(String),
    OpenPrivateChat(String),
    OpenFolder(PathBuf),
    SaveSettings(Box<Settings>),
    /// Restart attached to this server, or on this computer for `None`.
    SwitchServer(Option<SavedServer>),
    OpenConnect,
    ForgetServer(SavedServer),
}

/// What a screen's key handler may touch.
pub struct Context<'a> {
    pub state: &'a mut AppState,
    pub client: &'a Client,
    pub themes: &'a ThemeLibrary,
    pub actions: &'a mut Vec<Action>,
}

impl Context<'_> {
    pub fn send(&self, command: Command) {
        self.client.send(command);
    }

    pub fn act(&mut self, action: Action) {
        self.actions.push(action);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Help,
    ConfirmQuit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub notice: Notice,
    /// Set on the first tick after the toast appears, so event handling
    /// never needs the clock.
    expires_at: Option<Instant>,
}

pub struct App {
    pub(crate) state: AppState,
    client: Client,
    credentials: Arc<dyn CredentialStore>,
    pub(crate) themes: ThemeLibrary,
    /// What the terminal announced; the colours setting may override it.
    color_mode: ColorMode,
    pub(crate) theme: Theme,
    pub(crate) utc_offset: FixedOffset,
    pub(crate) section: Section,
    pub(crate) overlay: Option<Overlay>,
    pub(crate) toast: Option<Toast>,
    pub(crate) throughput: ThroughputHistory,
    /// The width of the last frame drawn, so mouse clicks on the tabs can
    /// be matched to what was on screen.
    pub(crate) screen_width: u16,
    last_speed_sample: Option<Instant>,
    pub(crate) login: LoginForm,
    /// Shown over everything else while open.
    pub(crate) connect: Option<ConnectForm>,
    connect_request: Option<PairingLink>,
    /// The saved server that didn't answer at start.
    pub(crate) unreachable: Option<String>,
    pub(crate) search: SearchScreen,
    pub(crate) chat: ChatScreen,
    pub(crate) rooms: RoomsScreen,
    pub(crate) transfers: TransfersScreen,
    pub(crate) browse: BrowseScreen,
    pub(crate) users: UsersScreen,
    pub(crate) settings: SettingsScreen,
    pending_login: Option<LoginRequest>,
    has_logged_in: bool,
    open_folder_requests: Vec<PathBuf>,
    quit: bool,
    server_files: Option<ServerFiles>,
    relaunch: Option<Vec<String>>,
    daemon: DaemonTie,
    /// Terminals that report focus changes say when we're in the
    /// background; the others count as focused.
    focused: bool,
    desktop_escape: DesktopEscape,
    /// Bells and notification sequences to write between frames.
    terminal_output: Vec<String>,
}

/// Whether the app quits along with the seekd it runs against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DaemonTie {
    None,
    QuitsWithIt,
    Stopped,
}

impl App {
    #[must_use]
    pub fn new(
        client: Client,
        credentials: Arc<dyn CredentialStore>,
        themes: ThemeLibrary,
        color_mode: ColorMode,
        utc_offset: FixedOffset,
    ) -> Self {
        let resolved = ResolvedTheme::resolve(&themes, &Settings::default().appearance);
        Self {
            state: AppState::default(),
            client,
            credentials,
            theme: Theme::new(
                &resolved,
                ColorMode::choose(resolved.terminal.colors, color_mode),
            ),
            themes,
            color_mode,
            utc_offset,
            section: Section::Search,
            overlay: None,
            toast: None,
            throughput: ThroughputHistory::default(),
            screen_width: 80,
            last_speed_sample: None,
            login: LoginForm::default(),
            connect: None,
            connect_request: None,
            unreachable: None,
            search: SearchScreen::default(),
            chat: ChatScreen::default(),
            rooms: RoomsScreen::default(),
            transfers: TransfersScreen::default(),
            browse: BrowseScreen::default(),
            users: UsersScreen::default(),
            settings: SettingsScreen::default(),
            pending_login: None,
            has_logged_in: false,
            open_folder_requests: Vec::new(),
            quit: false,
            server_files: None,
            relaunch: None,
            daemon: DaemonTie::None,
            focused: true,
            desktop_escape: DesktopEscape::default(),
            terminal_output: Vec::new(),
        }
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    pub fn set_desktop_escape(&mut self, escape: DesktopEscape) {
        self.desktop_escape = escape;
    }

    /// What to write to the terminal after the next frame. Writing it
    /// between frames keeps it out of ratatui's drawing.
    pub fn take_terminal_output(&mut self) -> Vec<String> {
        std::mem::take(&mut self.terminal_output)
    }

    /// Lets the user switch between this computer and saved servers in the
    /// settings. `current` is the URL of the server in use.
    pub fn enable_servers(&mut self, files: ServerFiles, current: Option<String>) {
        let servers = Servers::load(&files.paths).servers;
        self.settings.servers = Some(ServerList { servers, current });
        self.server_files = Some(files);
    }

    /// Quits along with the seekd this app started or found on this
    /// computer, when that one is quit from its icon.
    pub fn quit_with_daemon(&mut self) {
        self.daemon = DaemonTie::QuitsWithIt;
    }

    /// True when the app quit because its seekd stopped.
    #[must_use]
    pub fn daemon_stopped(&self) -> bool {
        self.daemon == DaemonTie::Stopped
    }

    /// The arguments to start Seek again with after quitting, when the
    /// user switched servers.
    pub fn take_relaunch(&mut self) -> Option<Vec<String>> {
        self.relaunch.take()
    }

    fn switch_server(&mut self, server: Option<&SavedServer>) {
        let current = self
            .settings
            .servers
            .as_ref()
            .and_then(|list| list.current.clone());
        if server.map(|server| &server.url) == current.as_ref() {
            return;
        }
        self.relaunch = Some(Launch::args(server));
        self.request_quit();
    }

    /// Names the saved server that didn't answer, on the login screen.
    /// Logging in here instead could close the session it still has.
    pub fn set_unreachable(&mut self, name: &str) {
        self.unreachable = Some(name.to_owned());
    }

    fn open_connect(&mut self) {
        self.connect = self.settings.servers.as_ref().map(ConnectForm::new);
    }

    /// A server to try. `main` does that away from the drawing loop and
    /// answers with [`Self::connect_tried`].
    pub fn take_connect_request(&mut self) -> Option<PairingLink> {
        self.connect_request.take()
    }

    /// An answer that comes after the form was closed, or for another
    /// server, changes nothing.
    pub fn connect_tried(&mut self, link: &PairingLink, answer: Result<(), String>) {
        let Some(form) = self
            .connect
            .as_mut()
            .filter(|form| form.trying.as_ref() == Some(link))
        else {
            return;
        };
        let Some(files) = &self.server_files else {
            return;
        };
        let saved = answer.and_then(|()| {
            let (saved, servers) = save_server(files, link);
            if let Some(list) = &mut self.settings.servers {
                list.servers = servers;
            }
            saved
        });
        match saved {
            Ok(server) => {
                self.connect = None;
                self.switch_server(Some(&server));
            }
            Err(error) => form.failed(&error),
        }
    }

    fn handle_connect_key(&mut self, key: KeyEvent) {
        let Some(action) = self.connect.as_mut().and_then(|form| form.handle_key(key)) else {
            return;
        };
        match action {
            ConnectAction::Close => {
                self.connect = None;
                self.connect_request = None;
            }
            ConnectAction::Try(link) => self.connect_request = Some(link),
            ConnectAction::Switch(place) => {
                self.connect = None;
                match place {
                    Place::ThisComputer => self.switch_server(None),
                    Place::Server(server) => self.switch_server(Some(&server)),
                }
            }
        }
    }

    /// Runs `edit` on the saved list and stores it, then shows the result.
    fn edit_servers(
        &mut self,
        edit: impl FnOnce(&mut Servers, &dyn CredentialStore) -> Result<String, String>,
    ) {
        let Some(files) = &self.server_files else {
            return;
        };
        let (outcome, servers) = files.edit(edit);
        if let Some(list) = &mut self.settings.servers {
            list.servers = servers;
        }
        match outcome {
            Ok(message) => self.notify(NoticeLevel::Info, &message),
            Err(error) => self.notify(NoticeLevel::Error, &error),
        }
    }

    #[must_use]
    pub fn section(&self) -> Section {
        self.section
    }

    #[must_use]
    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// Folders the user asked to open in the file manager. `main` opens
    /// them, so tests never launch Finder.
    pub fn take_open_folder_requests(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.open_folder_requests)
    }

    /// The login screen stays up until the first login succeeds. After that
    /// a dropped connection keeps the main screen and shows the reconnect in
    /// the status bar.
    #[must_use]
    pub fn showing_login(&self) -> bool {
        match self.state.connection {
            ConnectionState::Disconnected { .. } => true,
            ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => {
                !self.has_logged_in
            }
            ConnectionState::LoggedIn { .. } => false,
        }
    }

    pub fn tick(&mut self, now: Instant) {
        if self
            .last_speed_sample
            .is_none_or(|last| now.duration_since(last) >= SPEED_SAMPLE_INTERVAL)
        {
            self.throughput.record(Speeds::of(&self.state.transfers));
            self.last_speed_sample = Some(now);
        }
        if let Some(toast) = &mut self.toast {
            match toast.expires_at {
                None => toast.expires_at = Some(now + TOAST_DURATION),
                Some(expiry) if now >= expiry => self.toast = None,
                Some(_) => {}
            }
        }
    }

    /// Reloads the theme files, e.g. after one changed on disk.
    pub fn set_themes(&mut self, themes: ThemeLibrary) {
        self.themes = themes;
        self.apply_appearance();
    }

    pub fn handle_event(&mut self, event: &Event) {
        if self.daemon == DaemonTie::QuitsWithIt && slsk_core::remote::daemon_stopped(event) {
            self.daemon = DaemonTie::Stopped;
            self.quit = true;
        }
        let was_logged_in = self.state.is_logged_in();
        let alert = alert_for(&self.state, event);
        self.state.apply(event);
        match event {
            Event::Connection(ConnectionState::LoggedIn { username, .. }) if !was_logged_in => {
                self.on_logged_in(username);
            }
            Event::SettingsChanged(settings) => self.on_settings_changed(settings),
            Event::Notice { level, text } => self.notify(*level, text),
            Event::RoomJoined { room, .. } => self.rooms.room_joined(room),
            Event::RoomLeft(_) => self.rooms.room_left(self.state.rooms.len()),
            _ => {}
        }
        self.mark_visible_conversation_read();
        if let Some(alert) = alert {
            self.alert(&alert);
        }
    }

    /// Shows an alert in the notice line and gets the terminal's attention,
    /// unless what it is about is on screen in a focused terminal.
    fn alert(&mut self, alert: &Alert) {
        if self.focused && self.shows(&alert.target) {
            return;
        }
        self.notify(
            NoticeLevel::Info,
            &format!("{}: {}", alert.title, alert.body),
        );
        let setting = self
            .state
            .settings
            .as_ref()
            .map_or_else(Default::default, |settings| settings.notifications.terminal);
        if let Some(output) = terminal_output(setting, self.desktop_escape, alert) {
            self.terminal_output.push(output);
        }
    }

    fn shows(&self, target: &AlertTarget) -> bool {
        if self.showing_login() || self.overlay.is_some() || self.connect.is_some() {
            return false;
        }
        match target {
            AlertTarget::PrivateChat(user) => {
                self.section == Section::Chat
                    && self.chat.current(&names(&self.state.private_chats)) == Some(user.as_str())
            }
            AlertTarget::Room(room) => {
                self.section == Section::Rooms
                    && self.rooms.current(&names(&self.state.rooms)) == Some(room.as_str())
            }
            AlertTarget::Browse(user) => {
                self.section == Section::Browse
                    && self.browse.current(&names(&self.state.browses)) == Some(user.as_str())
            }
            AlertTarget::Transfers { .. } => self.section == Section::Transfers,
        }
    }

    /// `AppState::apply` counts every incoming line as unread, including
    /// those in the conversation on screen, so that one is cleared here.
    fn mark_visible_conversation_read(&mut self) {
        if self.showing_login() {
            return;
        }
        match self.section {
            Section::Chat => {
                let names: Vec<&str> = self
                    .state
                    .private_chats
                    .keys()
                    .map(String::as_str)
                    .collect();
                if let Some(current) = self.chat.current(&names).map(str::to_owned) {
                    self.state.mark_private_chat_read(&current);
                }
            }
            Section::Rooms => {
                let names: Vec<&str> = self.state.rooms.keys().map(String::as_str).collect();
                if let Some(current) = self.rooms.current(&names).map(str::to_owned) {
                    self.state.mark_room_read(&current);
                }
            }
            _ => {}
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.request_quit();
            return;
        }
        if let Some(overlay) = self.overlay {
            self.handle_overlay_key(overlay, key);
            return;
        }
        if self.connect.is_some() {
            self.handle_connect_key(key);
            return;
        }
        if self.showing_login() {
            if key.code == KeyCode::Enter && self.login.focus == LoginFocus::Server {
                self.open_connect();
                return;
            }
            if key.code == KeyCode::Char('q') && !self.login.is_typing() {
                self.request_quit();
                return;
            }
            let connecting = matches!(self.state.connection, ConnectionState::Connecting);
            if let Some(request) = self.login.handle_key(key)
                && !connecting
            {
                self.connect(request);
            }
            return;
        }
        if let Some(section) = section_shortcut(key) {
            self.section = section;
            self.mark_visible_conversation_read();
            return;
        }
        if !self.is_typing() {
            match key.code {
                KeyCode::Char('?') => {
                    self.overlay = Some(Overlay::Help);
                    return;
                }
                KeyCode::Char('q') => {
                    self.request_quit();
                    return;
                }
                _ => {}
            }
        }
        let mut actions = Vec::new();
        let mut context = Context {
            state: &mut self.state,
            client: &self.client,
            themes: &self.themes,
            actions: &mut actions,
        };
        match self.section {
            Section::Search => self.search.handle_key(key, &mut context),
            Section::Chat => self.chat.handle_key(key, &mut context),
            Section::Rooms => self.rooms.handle_key(key, &mut context),
            Section::Transfers => self.transfers.handle_key(key, &mut context),
            Section::Browse => self.browse.handle_key(key, &mut context),
            Section::Users => self.users.handle_key(key, &mut context),
            Section::Settings => self.settings.handle_key(key, &mut context),
        }
        for action in actions {
            self.run(action);
        }
        self.mark_visible_conversation_read();
    }

    /// The number shown next to a section tab, if any.
    #[must_use]
    pub(crate) fn badge(&self, section: Section) -> Option<usize> {
        let count = match section {
            Section::Transfers => self.active_transfer_count(),
            Section::Chat => self
                .state
                .private_chats
                .values()
                .map(|chat| chat.unread as usize)
                .sum(),
            Section::Rooms => self
                .state
                .rooms
                .values()
                .map(|room| room.unread as usize)
                .sum(),
            _ => 0,
        };
        (count > 0).then_some(count)
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.showing_login() || self.overlay.is_some() || self.connect.is_some() {
            return;
        }
        let key = match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if mouse.row == tabs::ROW
                    && let Some(section) = tabs::section_at(self, mouse.column)
                {
                    self.section = section;
                    self.mark_visible_conversation_read();
                }
                return;
            }
            MouseEventKind::ScrollUp => KeyCode::Up,
            MouseEventKind::ScrollDown => KeyCode::Down,
            _ => return,
        };
        if !self.is_typing() {
            self.handle_key(KeyEvent::new(key, KeyModifiers::NONE));
        }
    }

    fn is_typing(&self) -> bool {
        match self.section {
            Section::Search => self.search.is_typing(),
            Section::Chat => self.chat.is_typing(),
            Section::Rooms => self.rooms.is_typing(),
            Section::Browse => self.browse.is_typing(),
            Section::Users => self.users.is_typing(),
            Section::Settings => self.settings.is_typing(),
            Section::Transfers => false,
        }
    }

    fn handle_overlay_key(&mut self, overlay: Overlay, key: KeyEvent) {
        match overlay {
            Overlay::Help => self.overlay = None,
            Overlay::ConfirmQuit => match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => self.quit = true,
                _ => self.overlay = None,
            },
        }
    }

    fn request_quit(&mut self) {
        if self.active_transfer_count() > 0 {
            self.overlay = Some(Overlay::ConfirmQuit);
        } else {
            self.quit = true;
        }
    }

    #[must_use]
    pub(crate) fn active_transfer_count(&self) -> usize {
        self.state
            .transfers
            .values()
            .filter(|transfer| !transfer.state.is_finished())
            .count()
    }

    fn run(&mut self, action: Action) {
        match action {
            Action::Show(section) => self.section = section,
            Action::OpenFolder(path) => self.open_folder_requests.push(path),
            Action::SaveSettings(settings) => self.save_settings(*settings),
            Action::SwitchServer(server) => self.switch_server(server.as_ref()),
            Action::OpenConnect => self.open_connect(),
            Action::ForgetServer(server) => self.edit_servers(|servers, tokens| {
                servers
                    .remove(&server.url, tokens)
                    .map(|()| format!("Forgot {}.", server.name))
                    .map_err(|err| err.to_string())
            }),
            Action::Browse(username) => {
                self.client.send(Command::BrowseUser(username.clone()));
                self.state.start_browse(&username);
                self.browse.open(&username);
                self.section = Section::Browse;
            }
            Action::OpenPrivateChat(username) => {
                self.state
                    .private_chats
                    .entry(username.clone())
                    .or_default();
                self.chat.open(&username);
                self.section = Section::Chat;
            }
        }
    }

    fn connect(&mut self, request: LoginRequest) {
        self.state.logged_in_elsewhere = false;
        self.client.send(Command::Connect {
            username: request.username.clone(),
            password: request.password.clone(),
        });
        self.pending_login = Some(request);
    }

    fn on_logged_in(&mut self, username: &str) {
        self.has_logged_in = true;
        if let Some(request) = self.pending_login.take() {
            let saved = if request.remember {
                self.credentials.set_password(username, &request.password)
            } else {
                self.credentials.delete_password(username)
            };
            if let Err(err) = saved {
                self.notify(NoticeLevel::Warning, &err.to_string());
            }
        }
        if let Some(settings) = &self.state.settings
            && settings.account.username != username
        {
            let mut settings = settings.clone();
            username.clone_into(&mut settings.account.username);
            self.save_settings(settings);
        }
        self.client.send(Command::RefreshRoomList);
    }

    fn on_settings_changed(&mut self, settings: &Settings) {
        // Each Keychain read can show a macOS prompt, so only the first
        // settings event, which fills in the login form, reads it.
        if !self.login.is_prefilled() {
            let username = &settings.account.username;
            let saved_password = if username.is_empty() {
                None
            } else {
                self.credentials.password(username).ok().flatten()
            };
            self.login.prefill(username, saved_password.as_deref());
        }
        self.apply_appearance();
    }

    /// The engine echoes `SettingsChanged`, but applying the change here too
    /// makes the theme picker feel instant. Applying it twice is harmless.
    fn save_settings(&mut self, settings: Settings) {
        self.client
            .send(Command::UpdateSettings(Box::new(settings.clone())));
        self.state.settings = Some(settings);
        self.apply_appearance();
    }

    fn apply_appearance(&mut self) {
        let appearance = self
            .state
            .settings
            .as_ref()
            .map_or_else(Default::default, |settings| settings.appearance.clone());
        let resolved = ResolvedTheme::resolve(&self.themes, &appearance);
        let mode = ColorMode::choose(resolved.terminal.colors, self.color_mode);
        self.theme = Theme::new(&resolved, mode);
    }

    /// Shows a message in the corner, the same way engine notices appear.
    /// For a front-end attached to a `seekd` on another machine, whose
    /// settings file this machine's update check never reads.
    pub fn hide_local_settings(&mut self) {
        self.settings.settings_elsewhere = true;
    }

    pub fn notify(&mut self, level: NoticeLevel, text: &str) {
        self.toast = Some(Toast {
            notice: Notice {
                level,
                text: text.to_owned(),
            },
            expires_at: None,
        });
    }
}

fn names<V>(map: &std::collections::BTreeMap<String, V>) -> Vec<&str> {
    map.keys().map(String::as_str).collect()
}

/// F1-F7, or Alt+1-7 for terminals that pass Option through as Meta.
fn section_shortcut(key: KeyEvent) -> Option<Section> {
    match key.code {
        KeyCode::F(number) => Section::from_number(number),
        KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::ALT) => c
            .to_digit(10)
            .and_then(|digit| u8::try_from(digit).ok())
            .and_then(Section::from_number),
        _ => None,
    }
}
