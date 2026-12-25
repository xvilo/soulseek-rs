//! The root view. It owns the engine handle, the `AppState` built from the
//! engine's events, and everything the screens need to remember between
//! frames (selected section, open search, filters, text inputs).

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use std::time::Duration;

use gpui::{
    AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable, IntoElement, Pixels, Point,
    Render, RenderImage, ScrollHandle, Subscription, Task, Window,
};
use image::Frame;
use slsk_config::credentials::CredentialStore;
use slsk_config::resolved::ResolvedTheme;
use slsk_config::servers::{SavedServer, ServerFiles, Servers, host_of};
use slsk_config::settings::Settings;
use slsk_config::theme::ThemeLibrary;
use slsk_config::watch::watch_themes;
use slsk_core::alert::{Alert, AlertTarget, alert_for};
use slsk_core::api::{
    Command, ConnectionState, Direction, Event, NoticeLevel, RemoteFile, SearchId,
};
use slsk_core::remote::{Launch, PairingLink};
use slsk_core::state::AppState;
use slsk_core::throughput::{Speeds, ThroughputHistory};
use slsk_core::{Client, EventReceiver};
use slsk_update::{Outcome, Updater};

use crate::connect::{ConnectEvent, ConnectPanel, ConnectServices};
use crate::emoji::EmojiUi;
use crate::inputs::Inputs;
use crate::model::picture;
use crate::model::search::{ResultRow, SearchFilters, Sort, result_rows};
use crate::theme::{SeekTheme, apply_to_components};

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

    pub fn title(self) -> &'static str {
        match self {
            Self::Search => "Search",
            Self::Transfers => "Transfers",
            Self::Browse => "Browse",
            Self::Chat => "Messages",
            Self::Rooms => "Rooms",
            Self::Users => "Users",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsersTab {
    Buddies,
    Banned,
    Ignored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    Servers,
    Account,
    Network,
    Shares,
    Downloads,
    Limits,
    Notifications,
    Appearance,
}

impl SettingsPage {
    pub const ALL: [Self; 8] = [
        Self::Shares,
        Self::Downloads,
        Self::Network,
        Self::Limits,
        Self::Notifications,
        Self::Appearance,
        Self::Account,
        Self::Servers,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Servers => "Servers",
            Self::Account => "Account",
            Self::Network => "Network",
            Self::Shares => "Shares",
            Self::Downloads => "Downloads",
            Self::Limits => "Limits",
            Self::Notifications => "Notifications",
            Self::Appearance => "Appearance",
        }
    }
}

/// What the user has chosen for one search tab. The rows are cached because
/// grouping thousands of results on every frame would be wasteful.
#[derive(Debug, Clone, Default)]
pub struct SearchView {
    pub filters: SearchFilters,
    pub sort: Sort,
    pub rows: Vec<ResultRow>,
}

/// Something the user can do from a right-click menu.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    DownloadFile { username: String, file: RemoteFile },
    DownloadFolder { username: String, folder: String },
    BrowseUser(String),
    MessageUser(String),
    AddBuddy(String),
    IgnoreUser(String),
    BanUser(String),
}

impl MenuAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::DownloadFile { .. } => "Download file",
            Self::DownloadFolder { .. } => "Download folder",
            Self::BrowseUser(_) => "Browse files",
            Self::MessageUser(_) => "Send message",
            Self::AddBuddy(_) => "Add to buddies",
            Self::IgnoreUser(_) => "Ignore",
            Self::BanUser(_) => "Ban",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ContextMenu {
    pub position: Point<Pixels>,
    pub actions: Vec<MenuAction>,
}

#[derive(Debug, Clone)]
pub struct UserCard {
    pub username: String,
    pub position: Point<Pixels>,
    pub picture: Option<Arc<RenderImage>>,
    /// [`USER_INFO_PATIENCE`] has passed since they were asked.
    pub waited_long: bool,
    pub confirm_ban: bool,
}

/// How long the user card waits before it says someone didn't answer. The
/// engine keeps waiting longer, and a late answer still shows.
const USER_INFO_PATIENCE: Duration = Duration::from_secs(20);

/// Twice the size it's drawn at, for sharp screens.
const PICTURE_PIXELS: u32 = 112;

#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches on separate screens, not one state"
)]
pub struct UiState {
    pub section: Section,
    pub active_search: Option<SearchId>,
    pub search_views: HashMap<SearchId, SearchView>,
    pub show_filters: bool,
    pub transfer_direction: Direction,
    pub transfer_filter: crate::model::transfers::TransferFilter,
    pub active_chat: Option<String>,
    pub active_room: Option<String>,
    pub show_room_browser: bool,
    pub show_members: bool,
    pub browse_user: Option<String>,
    pub browse_expanded: BTreeSet<String>,
    pub browse_folder: Option<String>,
    pub settings_page: SettingsPage,
    pub users_tab: UsersTab,
    pub context_menu: Option<ContextMenu>,
    pub user_card: Option<UserCard>,
    pub emoji: EmojiUi,
    /// The message just copied, which says so for a moment.
    pub copied_message: Option<String>,
    pub remember_password: bool,
    /// Set after the first login, so a dropped connection keeps the main
    /// layout (with a warning) instead of throwing the user back to login.
    pub has_logged_in: bool,
    pub dismissed_notices: usize,
    pub form_errors: HashMap<crate::model::settings_form::Field, String>,
    pub update_status: Option<UpdateStatus>,
    /// Asking whether to log a shared seekd out of Soulseek.
    pub confirm_log_out: bool,
}

/// How the last update check went, shown under Settings → Account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Checking,
    UpToDate,
    Installed(String),
    Failed(String),
    /// A local or demo build: there is no release to compare with.
    Unavailable,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            section: Section::Search,
            active_search: None,
            search_views: HashMap::new(),
            show_filters: false,
            transfer_direction: Direction::Download,
            transfer_filter: crate::model::transfers::TransferFilter::All,
            active_chat: None,
            active_room: None,
            show_room_browser: false,
            show_members: true,
            browse_user: None,
            browse_expanded: BTreeSet::new(),
            browse_folder: None,
            settings_page: SettingsPage::Account,
            users_tab: UsersTab::Buddies,
            context_menu: None,
            user_card: None,
            emoji: EmojiUi::default(),
            copied_message: None,
            remember_password: true,
            has_logged_in: false,
            dismissed_notices: 0,
            form_errors: HashMap::new(),
            update_status: None,
            confirm_log_out: false,
        }
    }
}

/// Everything `main` (or a test) hands to the root view.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches main sets once at start"
)]
pub struct Startup {
    pub client: Client,
    pub events: EventReceiver,
    pub credentials: Arc<dyn CredentialStore>,
    pub themes_dir: PathBuf,
    pub watch_themes: bool,
    /// Attached to a seekd: paths in settings and transfers are on the
    /// daemon's machine, so local folder pickers and Finder don't apply.
    pub remote: bool,
    /// False for the demo, which must never replace the installed app.
    pub can_update: bool,
    /// Where saved servers are kept; `None` hides switching, as in the demo.
    pub servers: Option<ServerFiles>,
    /// The URL of the saved server in use; `None` is this computer.
    pub current_server: Option<String>,
    pub connect: ConnectServices,
    /// The saved server that didn't answer, so Seek runs here instead;
    /// `notice` says why.
    pub unreachable: Option<SavedServer>,
    /// Shown once the window is up, such as why Seek didn't attach to the
    /// server it was on last.
    pub notice: Option<String>,
    /// Attached to a seekd on this computer: quit when it is quit from
    /// its menu-bar icon.
    pub quit_with_daemon: bool,
    /// Shows alerts as native notifications. Off for the demo and tests.
    pub desktop_notifications: bool,
}

pub struct SeekApp {
    pub client: Client,
    pub remote: bool,
    /// Shows a native notification; the receiver resolves on a click.
    notify: Option<fn(&Alert) -> tokio::sync::oneshot::Receiver<()>>,
    /// The last alert that was due a notification, shown or not.
    pub last_alert: Option<Alert>,
    pub(crate) server_files: Option<ServerFiles>,
    quit_with_daemon: bool,
    pub servers: Option<Vec<SavedServer>>,
    pub current_server: Option<String>,
    /// The saved server that didn't answer at start, and why.
    pub unreachable: Option<(SavedServer, String)>,
    connect_services: ConnectServices,
    connect_panel: Option<Entity<ConnectPanel>>,
    connect_events: Option<Subscription>,
    can_update: bool,
    pub credentials: Arc<dyn CredentialStore>,
    /// Each keychain read can show a macOS prompt, so it is read once per
    /// username rather than on every settings change.
    keychain_read_for: Option<String>,
    /// The password of the login under way and whether to remember it. It
    /// is stored only once the server accepts it, so a typo is never kept.
    pending_login: Option<(String, bool)>,
    pub state: AppState,
    pub library: ThemeLibrary,
    pub theme: SeekTheme,
    pub ui: UiState,
    pub inputs: Inputs,
    pub chat_scroll: ScrollHandle,
    pub throughput: ThroughputHistory,
    /// Held by the main layout so its shortcuts work before anything
    /// inside it has been clicked.
    pub focus_handle: FocusHandle,
    themes_dir: PathBuf,
    _event_pump: Task<()>,
    _speed_sampler: Task<()>,
    _theme_watch: Option<(notify::RecommendedWatcher, Task<()>)>,
    _subscriptions: Vec<Subscription>,
}

impl SeekApp {
    pub fn new(startup: Startup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::fonts::register(cx);
        crate::actions::bind_keys(cx);
        crate::menus::handle_main_actions(&cx.weak_entity(), cx);
        let (library, theme_errors) = ThemeLibrary::load(&startup.themes_dir);
        let theme = SeekTheme::from_resolved(&ResolvedTheme::resolve(
            &library,
            &Settings::default().appearance,
        ));
        apply_to_components(&theme, cx);

        let (inputs, mut subscriptions) = Inputs::new(window, cx);
        // When a section switch removes the focused field, the main layout
        // takes focus back, or its shortcuts would stop working.
        subscriptions.push(cx.on_focus_lost(window, |app, window, cx| {
            window.focus(&app.focus_handle, cx);
        }));
        let event_pump = Self::pump_events(startup.events, window, cx);
        let speed_sampler = Self::sample_speeds_every_second(window, cx);
        let theme_watch = startup
            .watch_themes
            .then(|| Self::watch_theme_files(&startup.themes_dir, window, cx))
            .flatten();

        let servers = startup
            .servers
            .as_ref()
            .map(|files| Servers::load(&files.paths).servers);
        let mut app = Self {
            client: startup.client,
            remote: startup.remote,
            notify: startup
                .desktop_notifications
                .then_some(crate::notifier::show as fn(&Alert) -> _),
            last_alert: None,
            server_files: startup.servers,
            quit_with_daemon: startup.quit_with_daemon,
            servers,
            current_server: startup.current_server,
            unreachable: startup.unreachable.zip(startup.notice.clone()),
            connect_services: startup.connect,
            connect_panel: None,
            connect_events: None,
            can_update: startup.can_update,
            credentials: startup.credentials,
            keychain_read_for: None,
            pending_login: None,
            state: AppState::default(),
            library,
            theme,
            ui: UiState::default(),
            inputs,
            chat_scroll: ScrollHandle::new(),
            throughput: ThroughputHistory::default(),
            focus_handle: cx.focus_handle(),
            themes_dir: startup.themes_dir,
            _event_pump: event_pump,
            _speed_sampler: speed_sampler,
            _theme_watch: theme_watch,
            _subscriptions: subscriptions,
        };
        app.load_recent_emoji();
        for error in theme_errors {
            app.notice(NoticeLevel::Warning, error.to_string());
        }
        if let Some(notice) = startup.notice {
            app.notice(NoticeLevel::Warning, notice);
        }
        app
    }

    /// Events arrive in bursts (a search answer is hundreds of results), so
    /// everything already waiting is applied before the view redraws once.
    fn pump_events(
        mut events: EventReceiver,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(first) = events.recv().await {
                let mut batch = vec![first];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                let applied = this.update_in(cx, |app, window, cx| {
                    for event in &batch {
                        app.handle_event(event, window, cx);
                    }
                    app.refresh_searches_answered_in(&batch);
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        })
    }

    fn sample_speeds_every_second(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, SeekApp::sample_speeds).is_err() {
                    break;
                }
            }
        })
    }

    pub fn sample_speeds(&mut self, cx: &mut Context<Self>) {
        self.throughput.record(Speeds::of(&self.state.transfers));
        cx.notify();
    }

    /// Puts the cursor in the search field in the top bar.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.inputs.search_query.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn watch_theme_files(
        dir: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(notify::RecommendedWatcher, Task<()>)> {
        let (changed_tx, mut changed_rx) = tokio::sync::mpsc::unbounded_channel();
        let watcher = watch_themes(dir, move || {
            let _ = changed_tx.send(());
        })
        .ok()?;
        let task = cx.spawn_in(window, async move |this, cx| {
            while changed_rx.recv().await.is_some() {
                while changed_rx.try_recv().is_ok() {}
                if this.update(cx, SeekApp::reload_themes).is_err() {
                    break;
                }
            }
        });
        Some((watcher, task))
    }

    pub fn reload_themes(&mut self, cx: &mut Context<Self>) {
        let (library, errors) = ThemeLibrary::load(&self.themes_dir);
        self.library = library;
        for error in errors {
            self.notice(NoticeLevel::Warning, error.to_string());
        }
        self.refresh_theme(cx);
    }

    pub fn settings(&self) -> Settings {
        self.state.settings.clone().unwrap_or_default()
    }

    fn refresh_theme(&mut self, cx: &mut Context<Self>) {
        let appearance = self.settings().appearance;
        let theme = SeekTheme::from_resolved(&ResolvedTheme::resolve(&self.library, &appearance));
        if theme != self.theme {
            apply_to_components(&theme, cx);
            self.theme = theme;
        }
        cx.notify();
    }

    /// Runs on its own thread, so a slow network or a long download never
    /// holds up the window.
    /// The check Seek runs at start when the setting is on: it stays quiet
    /// unless it installed something or failed in a way worth reporting.
    pub fn check_for_update(&mut self, updater: Updater, cx: &mut Context<Self>) {
        self.run_update_check(updater, false, cx);
    }

    /// Check for Updates from the menu or Settings. The result shows under
    /// Settings → Account.
    pub fn check_for_update_now(&mut self, cx: &mut Context<Self>) {
        let updater = self
            .can_update
            .then(|| Updater::for_running_app(slsk_update::asset::Variant::Gui))
            .flatten();
        if let Some(updater) = updater {
            self.run_update_check(updater, true, cx);
        } else {
            self.ui.update_status = Some(UpdateStatus::Unavailable);
            cx.notify();
        }
    }

    fn run_update_check(&mut self, updater: Updater, manual: bool, cx: &mut Context<Self>) {
        // A second run would download and install the same release again.
        if self.ui.update_status == Some(UpdateStatus::Checking) {
            return;
        }
        self.ui.update_status = Some(UpdateStatus::Checking);
        cx.notify();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let _ = sender.send(updater.run());
        });
        cx.spawn(async move |this, cx| {
            let (status, notice) = match receiver.await {
                Ok(Ok(outcome)) => {
                    let notice = outcome.notice().map(|text| (NoticeLevel::Info, text));
                    let status = match outcome {
                        Outcome::UpToDate => UpdateStatus::UpToDate,
                        Outcome::Installed { version } => UpdateStatus::Installed(version),
                    };
                    (Some(status), notice)
                }
                Ok(Err(error)) => {
                    let notice = if manual {
                        None
                    } else if error.is_quiet() {
                        eprintln!("{error}");
                        None
                    } else {
                        Some((NoticeLevel::Warning, error.to_string()))
                    };
                    (Some(UpdateStatus::Failed(error.to_string())), notice)
                }
                Err(_) => (None, None),
            };
            let _ = this.update(cx, |app, cx| {
                app.ui.update_status = status;
                if let Some((level, text)) = notice {
                    app.notice(level, text);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_settings(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.ui.settings_page = page;
        self.ui.confirm_log_out = false;
        self.select_section(Section::Settings, cx);
    }

    fn notice(&mut self, level: NoticeLevel, text: String) {
        self.state.apply(&Event::Notice { level, text });
    }

    /// What the server in use is called; `None` on this computer.
    pub fn current_server_name(&self) -> Option<String> {
        let url = self.current_server.as_ref()?;
        let saved = self
            .servers
            .iter()
            .flatten()
            .find(|server| server.url == *url);
        Some(saved.map_or_else(|| host_of(url), |server| server.name.clone()))
    }

    /// Starts Seek again attached to `server`, or on this computer for
    /// `None`, and quits this copy.
    pub fn switch_server(&mut self, server: Option<&SavedServer>, cx: &mut Context<Self>) {
        if server.map(|server| &server.url) == self.current_server.as_ref() {
            return;
        }
        match (self.connect_services.restart)(Launch::args(server)) {
            Ok(()) => cx.quit(),
            Err(err) => {
                let text = format!("Seek could not start again: {err}");
                if let Some(panel) = &self.connect_panel {
                    panel.update(cx, |panel, cx| {
                        panel.error = Some(text.clone());
                        cx.notify();
                    });
                }
                self.notice(NoticeLevel::Error, text);
                cx.notify();
            }
        }
    }

    pub fn connect_panel(&self) -> Option<Entity<ConnectPanel>> {
        self.connect_panel.clone()
    }

    /// Shows the Connect view over whatever is on screen, asking about
    /// `link` if there is one.
    pub fn open_connect(
        &mut self,
        link: Option<PairingLink>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(files) = self.server_files.clone() else {
            return;
        };
        if let (Some(panel), Some(link)) = (&self.connect_panel, link.clone()) {
            panel.update(cx, |panel, cx| panel.offer_link(link, cx));
            return;
        }
        let (current, services) = (self.current_server.clone(), self.connect_services.clone());
        let theme = self.theme.clone();
        let panel =
            cx.new(|cx| ConnectPanel::new(files, current, services, link, theme, window, cx));
        self.connect_events = Some(
            cx.subscribe_in(&panel, window, |app, _, event, window, cx| match event {
                ConnectEvent::Closed => {
                    app.connect_panel = None;
                    app.mark_visible_conversation_read();
                    window.focus(&app.focus_handle, cx);
                    cx.notify();
                }
                ConnectEvent::Chosen(server) => {
                    app.reload_servers();
                    app.switch_server(Some(server), cx);
                }
            }),
        );
        self.connect_panel = Some(panel);
        cx.notify();
    }

    /// Pairing links the OS opened Seek with. Only offered: a link from a
    /// web page could otherwise move Seek to a stranger's seekd, which
    /// would then see the account password at the next login.
    pub fn open_links(&mut self, links: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let link = links.iter().find_map(|text| PairingLink::parse(text).ok());
        if link.is_some() {
            self.open_connect(link, window, cx);
        }
    }

    fn reload_servers(&mut self) {
        self.servers = self
            .server_files
            .as_ref()
            .map(|files| Servers::load(&files.paths).servers);
    }

    pub fn forget_server(&mut self, server: &SavedServer, cx: &mut Context<Self>) {
        let server = server.clone();
        self.edit_servers(
            move |servers, tokens| {
                servers
                    .remove(&server.url, tokens)
                    .map(|()| format!("Forgot {}.", server.name))
                    .map_err(|err| err.to_string())
            },
            cx,
        );
    }

    fn edit_servers(
        &mut self,
        edit: impl FnOnce(&mut Servers, &dyn CredentialStore) -> Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(files) = &self.server_files else {
            return;
        };
        let (outcome, servers) = files.edit(edit);
        self.servers = Some(servers);
        match outcome {
            Ok(message) => self.notice(NoticeLevel::Info, message),
            Err(error) => self.notice(NoticeLevel::Error, error),
        }
        cx.notify();
    }

    pub fn handle_event(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        if self.quit_with_daemon && slsk_core::remote::daemon_stopped(event) {
            cx.quit();
            return;
        }
        let was_logged_in = self.state.is_logged_in();
        let alert = alert_for(&self.state, event);
        self.state.apply(event);
        if let Some(alert) = alert {
            self.alert(alert, window, cx);
        }
        match event {
            Event::SettingsChanged(settings) => {
                self.inputs.fill_from_settings(settings, window, cx);
                self.fill_saved_password(&settings.account.username, window, cx);
                self.refresh_theme(cx);
            }
            Event::Connection(ConnectionState::LoggedIn { username, .. }) if !was_logged_in => {
                self.ui.has_logged_in = true;
                self.remember_login(username);
                if self.connect_panel.is_none() {
                    window.focus(&self.focus_handle, cx);
                }
            }
            Event::PrivateMessage { username, .. } => {
                if self.ui.section == Section::Chat
                    && self.ui.active_chat.as_ref() == Some(username)
                {
                    self.mark_visible_conversation_read();
                    self.chat_scroll.scroll_to_bottom();
                }
            }
            Event::RoomMessage { room, .. } => {
                if self.ui.section == Section::Rooms && self.ui.active_room.as_ref() == Some(room) {
                    self.mark_visible_conversation_read();
                    self.chat_scroll.scroll_to_bottom();
                }
            }
            Event::RoomJoined { room, .. } => {
                if self.ui.active_room.is_none() {
                    self.ui.active_room = Some(room.clone());
                }
            }
            Event::RoomLeft(room) if self.ui.active_room.as_ref() == Some(room) => {
                self.ui.active_room = self.state.rooms.keys().next().cloned();
            }
            Event::UserInfo { username, .. } => self.load_card_picture(username, cx),
            _ => {}
        }
    }

    /// Notifies unless the window is in front showing what the alert is
    /// about.
    fn alert(&mut self, alert: Alert, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() && self.shows(&alert.target) {
            return;
        }
        self.last_alert = Some(alert.clone());
        let Some(notify) = self.notify else {
            return;
        };
        let clicked = notify(&alert);
        cx.spawn_in(window, async move |this, cx| {
            if clicked.await.is_ok() {
                let _ = this.update_in(cx, |app, window, cx| {
                    window.activate_window();
                    app.open_alert_target(&alert.target, cx);
                });
            }
        })
        .detach();
    }

    fn shows(&self, target: &AlertTarget) -> bool {
        if !self.shows_main_layout() {
            return false;
        }
        let section = self.ui.section;
        match target {
            AlertTarget::PrivateChat(user) => {
                section == Section::Chat && self.ui.active_chat.as_ref() == Some(user)
            }
            AlertTarget::Room(room) => {
                section == Section::Rooms && self.ui.active_room.as_ref() == Some(room)
            }
            AlertTarget::Browse(user) => {
                section == Section::Browse && self.ui.browse_user.as_ref() == Some(user)
            }
            AlertTarget::Transfers { .. } => section == Section::Transfers,
        }
    }

    pub fn open_alert_target(&mut self, target: &AlertTarget, cx: &mut Context<Self>) {
        match target {
            AlertTarget::PrivateChat(user) => self.open_chat(user, cx),
            AlertTarget::Room(room) => self.open_room(room, cx),
            AlertTarget::Browse(user) => self.browse_user(user, cx),
            AlertTarget::Transfers { .. } => self.select_section(Section::Transfers, cx),
        }
    }

    fn fill_saved_password(&mut self, username: &str, window: &mut Window, cx: &mut Context<Self>) {
        if username.is_empty() || self.keychain_read_for.as_deref() == Some(username) {
            return;
        }
        self.keychain_read_for = Some(username.to_owned());
        if !self.inputs.text(&self.inputs.login_password, cx).is_empty() {
            return;
        }
        if let Ok(Some(password)) = self.credentials.password(username) {
            Inputs::set(&self.inputs.login_password, &password, window, cx);
        }
    }

    /// Regrouping is the costly part of a search answer, so it runs once per
    /// batch of events rather than once per event.
    fn refresh_searches_answered_in(&mut self, batch: &[Event]) {
        let answered: BTreeSet<SearchId> = batch
            .iter()
            .filter_map(|event| match event {
                Event::SearchResults { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        for id in answered {
            self.refresh_search_rows(id);
        }
    }

    pub fn refresh_search_rows(&mut self, id: SearchId) {
        let Some(tab) = self.state.searches.iter().find(|tab| tab.id == id) else {
            return;
        };
        let view = self.ui.search_views.entry(id).or_default();
        view.rows = result_rows(&tab.results, &view.filters, view.sort);
    }

    /// Writes the change locally first: the engine stores settings but a
    /// detached client never answers, and appearance has to change at once.
    pub fn update_settings(
        &mut self,
        edit: impl FnOnce(&mut Settings),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.settings();
        edit(&mut settings);
        settings.validate();
        self.handle_event(
            &Event::SettingsChanged(Box::new(settings.clone())),
            window,
            cx,
        );
        self.client
            .send(Command::UpdateSettings(Box::new(settings)));
        cx.notify();
    }

    /// Shows a change without saving it, for values that change
    /// continuously such as a slider being dragged.
    pub fn preview_settings(
        &mut self,
        edit: impl FnOnce(&mut Settings),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.settings();
        edit(&mut settings);
        settings.validate();
        self.handle_event(&Event::SettingsChanged(Box::new(settings)), window, cx);
        cx.notify();
    }

    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = self
            .inputs
            .text(&self.inputs.login_username, cx)
            .trim()
            .to_owned();
        let password = self.inputs.text(&self.inputs.login_password, cx);
        if username.is_empty() || password.is_empty() {
            return;
        }
        self.pending_login = Some((password.clone(), self.ui.remember_password));
        if self.settings().account.username != username {
            let name = username.clone();
            self.update_settings(|settings| settings.account.username = name, window, cx);
        }
        self.state.logged_in_elsewhere = false;
        self.client.send(Command::Connect { username, password });
        cx.notify();
    }

    /// A remembered password is a convenience; failing to store it must not
    /// stop the login, so keychain errors are only reported.
    fn remember_login(&mut self, username: &str) {
        let Some((password, remember)) = self.pending_login.take() else {
            return;
        };
        let stored = if remember {
            self.credentials.set_password(username, &password)
        } else {
            self.credentials.delete_password(username)
        };
        if let Err(error) = stored {
            self.notice(NoticeLevel::Warning, error.to_string());
        }
    }

    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.ui.has_logged_in = false;
        self.ui.confirm_log_out = false;
        self.client.send(Command::Disconnect);
        cx.notify();
    }

    pub fn start_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self
            .inputs
            .text(&self.inputs.search_query, cx)
            .trim()
            .to_owned();
        if query.is_empty() {
            return;
        }
        let id = self.client.search(&query);
        self.state.start_search(id, &query);
        self.ui.search_views.insert(id, SearchView::default());
        self.ui.active_search = Some(id);
        self.ui.section = Section::Search;
        self.ui.emoji.picker = None;
        Inputs::set(&self.inputs.search_query, "", window, cx);
        self.inputs
            .show_filters(&SearchFilters::default(), window, cx);
        cx.notify();
    }

    pub fn close_search(&mut self, id: SearchId, cx: &mut Context<Self>) {
        self.client.send(Command::CancelSearch(id));
        self.state.close_search(id);
        self.ui.search_views.remove(&id);
        if self.ui.active_search == Some(id) {
            self.ui.active_search = self.state.searches.last().map(|tab| tab.id);
        }
        cx.notify();
    }

    pub fn browse_user(&mut self, username: &str, cx: &mut Context<Self>) {
        if !self.state.browses.contains_key(username) {
            self.state.start_browse(username);
            self.client.send(Command::BrowseUser(username.to_owned()));
        }
        self.ui.browse_user = Some(username.to_owned());
        self.ui.browse_expanded.clear();
        self.ui.browse_folder = None;
        self.ui.section = Section::Browse;
        self.ui.emoji.picker = None;
        cx.notify();
    }

    pub fn open_chat(&mut self, username: &str, cx: &mut Context<Self>) {
        self.state
            .private_chats
            .entry(username.to_owned())
            .or_default();
        self.state.mark_private_chat_read(username);
        self.ui.active_chat = Some(username.to_owned());
        self.ui.section = Section::Chat;
        self.ui.emoji.picker = None;
        self.chat_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn open_room(&mut self, room: &str, cx: &mut Context<Self>) {
        self.state.mark_room_read(room);
        self.ui.active_room = Some(room.to_owned());
        self.ui.show_room_browser = false;
        self.ui.section = Section::Rooms;
        self.ui.emoji.picker = None;
        self.chat_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.ui.section = section;
        self.ui.emoji.picker = None;
        self.ui.context_menu = None;
        self.ui.user_card = None;
        self.mark_visible_conversation_read();
        cx.notify();
    }

    fn mark_visible_conversation_read(&mut self) {
        if self.connect_panel.is_some() {
            return;
        }
        match self.ui.section {
            Section::Chat => {
                if let Some(user) = self.ui.active_chat.clone() {
                    self.state.mark_private_chat_read(&user);
                }
            }
            Section::Rooms => {
                if let Some(room) = self.ui.active_room.clone() {
                    self.state.mark_room_read(&room);
                }
            }
            _ => {}
        }
    }

    pub fn run_menu_action(&mut self, action: MenuAction, cx: &mut Context<Self>) {
        self.ui.context_menu = None;
        match action {
            MenuAction::DownloadFile { username, file } => {
                self.client.send(Command::Download { username, file });
            }
            MenuAction::DownloadFolder { username, folder } => {
                self.client
                    .send(Command::DownloadFolder { username, folder });
            }
            MenuAction::BrowseUser(username) => self.browse_user(&username, cx),
            MenuAction::MessageUser(username) => self.open_chat(&username, cx),
            MenuAction::AddBuddy(username) => self.client.send(Command::AddBuddy(username)),
            MenuAction::IgnoreUser(username) => self.client.send(Command::IgnoreUser(username)),
            MenuAction::BanUser(username) => self.client.send(Command::BanUser(username)),
        }
        cx.notify();
    }

    pub fn open_context_menu(
        &mut self,
        position: Point<Pixels>,
        actions: Vec<MenuAction>,
        cx: &mut Context<Self>,
    ) {
        self.ui.context_menu = Some(ContextMenu { position, actions });
        cx.notify();
    }

    pub fn open_user_card(
        &mut self,
        username: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ui.context_menu = None;
        self.ui.user_card = Some(UserCard {
            username: username.to_owned(),
            position,
            picture: None,
            waited_long: false,
            confirm_ban: false,
        });
        cx.notify();
        if self.state.own_username() == Some(username) {
            return;
        }
        self.client.send(Command::WatchUser(username.to_owned()));
        if self.state.user_infos.contains_key(username) {
            self.load_card_picture(username, cx);
            return;
        }
        self.state.user_info_failures.remove(username);
        self.client.send(Command::GetUserInfo(username.to_owned()));
        let asked = username.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(USER_INFO_PATIENCE).await;
            let _ = this.update(cx, |app, cx| {
                if let Some(card) = &mut app.ui.user_card
                    && card.username == asked
                {
                    card.waited_long = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn close_user_card(&mut self, cx: &mut Context<Self>) {
        self.ui.user_card = None;
        cx.notify();
    }

    fn load_card_picture(&mut self, username: &str, cx: &mut Context<Self>) {
        let on_card = |app: &Self| {
            app.ui
                .user_card
                .as_ref()
                .is_some_and(|card| card.username == username)
        };
        if !on_card(self) {
            return;
        }
        let Some(bytes) = self
            .state
            .user_infos
            .get(username)
            .and_then(|info| info.picture.clone())
        else {
            return;
        };
        let username = username.to_owned();
        let decoded = cx.background_spawn(async move { picture::square(&bytes, PICTURE_PIXELS) });
        cx.spawn(async move |this, cx| {
            let Some(mut picture) = decoded.await else {
                return;
            };
            // GPUI draws BGRA.
            for pixel in picture.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            let picture = Arc::new(RenderImage::new(vec![Frame::new(picture)]));
            let _ = this.update(cx, |app, cx| {
                if let Some(card) = &mut app.ui.user_card
                    && card.username == username
                {
                    card.picture = Some(picture);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn copy_message(&mut self, text: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.ui.copied_message = Some(text.to_owned());
        cx.notify();
        let copied = text.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |app, cx| {
                if app.ui.copied_message.as_ref() == Some(&copied) {
                    app.ui.copied_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The main layout is shown once logged in, and stays up while the
    /// engine reconnects after a drop.
    pub fn shows_main_layout(&self) -> bool {
        if self.connect_panel.is_some() {
            return false;
        }
        match &self.state.connection {
            ConnectionState::LoggedIn { .. } => true,
            ConnectionState::Reconnecting { .. } => self.ui.has_logged_in,
            _ => false,
        }
    }

    pub fn new_entity(startup: Startup, window: &mut Window, cx: &mut gpui::App) -> Entity<Self> {
        cx.new(|cx| Self::new(startup, window, cx))
    }
}

impl Render for SeekApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::views::root(self, window, cx)
    }
}
