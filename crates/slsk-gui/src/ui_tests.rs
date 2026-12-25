//! Tests that drive the root view through GPUI's test context, with a
//! detached client standing in for the engine.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{Entity, Focusable, TestAppContext, VisualTestContext, px};
use gpui_component::theme::{Theme as ComponentTheme, ThemeMode};
use slsk_config::credentials::{CredentialStore, MemoryStore};
use slsk_config::settings::Settings;
use slsk_core::Client;
use slsk_core::api::{Command, ConnectionState, Event, RemoteFile, SearchResult};
use slsk_proto::types::FileAttributes;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use slsk_config::servers::{SavedServer, ServerFiles, Servers};
use slsk_core::remote::PairingLink;

use crate::app::{SeekApp, Startup};
use crate::connect::ConnectServices;
use crate::inputs::Inputs;
use crate::screen::testing::screen_showing;
use crate::screen::{Access, ScreenReader, Screenshot};

struct Harness<'a> {
    app: Entity<SeekApp>,
    cx: &'a mut VisualTestContext,
    events: UnboundedSender<Event>,
    commands: UnboundedReceiver<Command>,
    credentials: Arc<MemoryStore>,
    outside: Arc<Outside>,
}

/// What the Connect view reaches outside the app: servers, the screen and
/// starting Seek again.
struct Outside {
    answer: Mutex<Result<(), String>>,
    tried: Mutex<Vec<PairingLink>>,
    restarts: Mutex<Vec<Vec<String>>>,
    access: Mutex<Access>,
    on_screen: Mutex<Vec<&'static str>>,
    captures: AtomicUsize,
    permission_asked: AtomicUsize,
    broken: AtomicBool,
}

impl Default for Outside {
    fn default() -> Self {
        Self {
            answer: Mutex::new(Ok(())),
            tried: Mutex::default(),
            restarts: Mutex::default(),
            access: Mutex::new(Access::Unavailable),
            on_screen: Mutex::default(),
            captures: AtomicUsize::default(),
            permission_asked: AtomicUsize::default(),
            broken: AtomicBool::default(),
        }
    }
}

impl ScreenReader for Outside {
    fn access(&self) -> Access {
        *self.access.lock().unwrap()
    }

    fn ask_permission(&self) {
        self.permission_asked.fetch_add(1, Ordering::SeqCst);
    }

    fn capture(&self) -> Result<Vec<Screenshot>, String> {
        self.captures.fetch_add(1, Ordering::SeqCst);
        if self.broken.load(Ordering::SeqCst) {
            return Err("no picture".into());
        }
        let codes = self.on_screen.lock().unwrap();
        Ok(vec![screen_showing(&codes)])
    }
}

impl Outside {
    fn services(self: &Arc<Self>) -> ConnectServices {
        let (servers, restarts) = (self.clone(), self.clone());
        ConnectServices {
            try_server: Arc::new(move |link| {
                servers.tried.lock().unwrap().push(link.clone());
                servers.answer.lock().unwrap().clone()
            }),
            screen: self.clone(),
            restart: Arc::new(move |args| {
                restarts.restarts.lock().unwrap().push(args);
                Ok(())
            }),
        }
    }

    fn captures(&self) -> usize {
        self.captures.load(Ordering::SeqCst)
    }
}

impl Harness<'_> {
    fn send(&mut self, event: Event) {
        self.events.send(event).unwrap();
        self.cx.run_until_parked();
    }

    fn sent(&mut self) -> Vec<Command> {
        std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
    }

    fn shows(&mut self, selector: &'static str) -> bool {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        self.cx.debug_bounds(selector).is_some()
    }
}

fn open(cx: &mut TestAppContext) -> Harness<'_> {
    open_with_themes(cx, PathBuf::from("/nonexistent/seek-themes"))
}

fn open_with_themes(cx: &mut TestAppContext, themes_dir: PathBuf) -> Harness<'_> {
    open_with(cx, |startup| startup.themes_dir = themes_dir)
}

fn open_with(cx: &mut TestAppContext, change: impl FnOnce(&mut Startup)) -> Harness<'_> {
    cx.update(gpui_component::init);
    let outside = Arc::new(Outside::default());
    let detached = Client::detached();
    let credentials = Arc::new(MemoryStore::default());
    let mut startup = Startup {
        client: detached.client,
        events: detached.event_receiver,
        credentials: credentials.clone(),
        themes_dir: PathBuf::from("/nonexistent/seek-themes"),
        watch_themes: false,
        remote: false,
        can_update: false,
        servers: None,
        current_server: None,
        connect: outside.services(),
        unreachable: None,
        notice: None,
        quit_with_daemon: false,
        desktop_notifications: false,
    };
    change(&mut startup);
    let (app, cx) = cx.add_window_view(|window, cx| SeekApp::new(startup, window, cx));
    cx.run_until_parked();
    Harness {
        app,
        cx,
        events: detached.events,
        commands: detached.commands,
        credentials,
        outside,
    }
}

/// The app binds its shortcuts to Command on macOS and Control elsewhere.
fn primary(key: &str) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    format!("{modifier}-{key}")
}

fn logged_in() -> Event {
    Event::Connection(ConnectionState::LoggedIn {
        username: "me".into(),
        motd: String::new(),
    })
}

#[gpui::test]
fn logged_out_shows_the_login_view(cx: &mut TestAppContext) {
    let mut h = open(cx);
    assert!(h.shows("login-view"));
    assert!(!h.shows("main-layout"));
}

#[gpui::test]
fn logging_in_switches_to_the_main_layout(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.send(logged_in());
    assert!(h.shows("main-layout"));
    assert!(!h.shows("login-view"));
}

#[gpui::test]
fn a_dropped_connection_keeps_the_main_layout_while_reconnecting(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.send(logged_in());
    h.send(Event::Connection(ConnectionState::Reconnecting {
        retry_in_secs: 5,
        reason: "Server closed the connection".into(),
    }));
    assert!(h.shows("main-layout"));
    h.send(Event::Connection(ConnectionState::Disconnected {
        reason: Some("Gave up".into()),
    }));
    assert!(h.shows("login-view"));
}

#[gpui::test]
fn settings_changed_event_changes_the_theme(cx: &mut TestAppContext) {
    let mut h = open(cx);
    let mut settings = Settings::default();
    settings.appearance.theme = "light".into();
    settings.appearance.font_scale = 1.25;
    h.send(Event::SettingsChanged(Box::new(settings)));

    let (id, body, is_dark) = h.app.read_with(h.cx, |app, _| {
        (app.theme.id.clone(), app.theme.text.body, app.theme.is_dark)
    });
    assert_eq!(id, "light");
    assert_eq!(body, px(17.5));
    assert!(!is_dark);
    let (mode, background) = h.cx.update(|_, cx| {
        let theme = ComponentTheme::global(cx);
        (theme.mode, theme.colors.background)
    });
    assert_eq!(mode, ThemeMode::Light);

    let mut settings = Settings::default();
    settings.appearance.reduce_motion = true;
    h.send(Event::SettingsChanged(Box::new(settings)));
    assert!(h.cx.update(|_, cx| cx.reduce_motion()));
    assert_eq!(background, gpui::rgb(0x00f6_f6f3).into());
}

#[gpui::test]
fn searching_sends_a_search_command(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.send(logged_in());
    h.app.update_in(h.cx, |app, window, cx| {
        Inputs::set(&app.inputs.search_query, "  boards of canada ", window, cx);
        app.start_search(window, cx);
    });
    let sent = h.sent();
    let [Command::Search { id, query }] = sent.as_slice() else {
        panic!("expected one search command, got {sent:?}");
    };
    assert_eq!(query, "boards of canada");
    let (tabs, active) = h.app.read_with(h.cx, |app, _| {
        (app.state.searches.len(), app.ui.active_search)
    });
    assert_eq!(tabs, 1);
    assert_eq!(active, Some(*id));
}

#[gpui::test]
fn search_results_are_grouped_into_rows(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.send(logged_in());
    let id = h.app.update_in(h.cx, |app, window, cx| {
        Inputs::set(&app.inputs.search_query, "ambient", window, cx);
        app.start_search(window, cx);
        app.ui.active_search.unwrap()
    });
    let result = |path: &str| SearchResult {
        username: "bob".into(),
        file: RemoteFile {
            path: path.into(),
            size: 1,
            attributes: FileAttributes::default(),
        },
        slot_free: true,
        avg_speed: 1,
        queue_length: 0,
    };
    h.send(Event::SearchResults {
        id,
        results: vec![result("Music\\a.mp3"), result("Music\\b.mp3")],
    });
    let rows = h
        .app
        .read_with(h.cx, |app, _| app.ui.search_views[&id].rows.len());
    assert_eq!(rows, 4, "one user, one folder, two files");
}

#[gpui::test]
fn connecting_sends_credentials_and_remembers_the_password(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.app.update_in(h.cx, |app, window, cx| {
        Inputs::set(&app.inputs.login_username, "me", window, cx);
        Inputs::set(&app.inputs.login_password, "secret", window, cx);
        app.connect(window, cx);
    });
    let sent = h.sent();
    assert!(sent.contains(&Command::Connect {
        username: "me".into(),
        password: "secret".into()
    }));
    assert!(sent.iter().any(
        |command| matches!(command, Command::UpdateSettings(s) if s.account.username == "me")
    ));
    assert_eq!(h.credentials.password("me").unwrap(), None);

    h.send(logged_in());
    assert_eq!(
        h.credentials.password("me").unwrap().as_deref(),
        Some("secret")
    );
}

#[gpui::test]
fn a_refused_password_is_not_remembered(cx: &mut TestAppContext) {
    fn log_in_with(h: &mut Harness<'_>, password: &str) {
        h.app.update_in(h.cx, |app, window, cx| {
            Inputs::set(&app.inputs.login_username, "me", window, cx);
            Inputs::set(&app.inputs.login_password, password, window, cx);
            app.connect(window, cx);
        });
    }
    let mut h = open(cx);
    log_in_with(&mut h, "tpyo");
    h.send(Event::Connection(ConnectionState::Disconnected {
        reason: Some("Wrong password".into()),
    }));
    assert_eq!(h.credentials.password("me").unwrap(), None);

    log_in_with(&mut h, "secret");
    h.send(logged_in());
    assert_eq!(
        h.credentials.password("me").unwrap().as_deref(),
        Some("secret")
    );
}

#[gpui::test]
fn appearance_changes_apply_at_once_and_are_sent(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.app.update_in(h.cx, |app, window, cx| {
        app.update_settings(
            |settings| settings.appearance.theme = "midnight".into(),
            window,
            cx,
        );
    });
    assert_eq!(
        h.app.read_with(h.cx, |app, _| app.theme.id.clone()),
        "midnight"
    );
    let sent = h.sent();
    assert!(
        matches!(sent.as_slice(), [Command::UpdateSettings(s)] if s.appearance.theme == "midnight")
    );
}

#[gpui::test]
fn every_section_and_settings_page_renders(cx: &mut TestAppContext) {
    use crate::app::{Section, SettingsPage};
    use slsk_core::api::{
        ChatLine, Direction, PortStatus, RoomMember, RoomSummary, Transfer, TransferId,
        TransferState,
    };
    use slsk_proto::types::{SharedFolder, UserStats, UserStatus};

    let mut h = open(cx);
    h.send(Event::SettingsChanged(Box::default()));
    h.send(logged_in());
    h.send(Event::Port(PortStatus::Mapped {
        external_port: 2234,
    }));
    let id = h.app.update_in(h.cx, |app, window, cx| {
        Inputs::set(&app.inputs.search_query, "ambient", window, cx);
        app.start_search(window, cx);
        app.ui.show_filters = true;
        app.ui.active_search.unwrap()
    });
    h.send(Event::SearchResults {
        id,
        results: crate::demo::fake_results("ambient"),
    });
    h.send(Event::TransferUpdated(Transfer {
        id: TransferId(1),
        direction: Direction::Download,
        username: "bob".into(),
        file: RemoteFile {
            path: "Music\\a.flac".into(),
            size: 100,
            attributes: FileAttributes::default(),
        },
        local_path: "/tmp/a.flac".into(),
        bytes_done: 40,
        state: TransferState::InProgress {
            bytes_per_sec: 2000,
        },
    }));
    h.send(Event::BrowseResult {
        username: "bob".into(),
        folders: vec![SharedFolder {
            path: "Music\\Album".into(),
            files: Vec::new(),
        }],
    });
    let chat_line = ChatLine {
        username: "bob".into(),
        text: "hello".into(),
        time: std::time::SystemTime::now(),
        incoming: true,
    };
    h.send(Event::PrivateMessage {
        username: "bob".into(),
        line: chat_line.clone(),
    });
    h.send(Event::RoomList(vec![RoomSummary {
        name: "indie".into(),
        user_count: 3,
        private: false,
    }]));
    h.send(Event::RoomJoined {
        room: "indie".into(),
        members: vec![RoomMember {
            username: "bob".into(),
            status: UserStatus::Online,
            stats: UserStats::default(),
        }],
    });
    h.send(Event::RoomMessage {
        room: "indie".into(),
        line: chat_line,
    });

    for section in Section::ALL {
        h.app.update(h.cx, |app, cx| {
            app.select_section(section, cx);
            app.ui.browse_user = Some("bob".into());
            app.ui.browse_folder = Some("Music\\Album".into());
            app.ui.active_chat = Some("bob".into());
        });
        assert!(h.shows("main-layout"), "{section:?}");
    }
    for page in SettingsPage::ALL {
        h.app.update(h.cx, |app, cx| {
            app.ui.settings_page = page;
            cx.notify();
        });
        assert!(h.shows("main-layout"), "{page:?}");
    }
}

#[gpui::test]
fn reloading_themes_picks_up_a_new_theme_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let h = open_with_themes(cx, dir.path().to_path_buf());
    std::fs::write(
        dir.path().join("forest.toml"),
        "name = \"Forest\"\n\n[colors]\nbackground = \"#1b2420\"\n",
    )
    .unwrap();
    h.app.update_in(h.cx, |app, window, cx| {
        app.reload_themes(cx);
        app.update_settings(
            |settings| settings.appearance.theme = "forest".into(),
            window,
            cx,
        );
    });
    let (id, background) = h.app.read_with(h.cx, |app, _| {
        (app.theme.id.clone(), app.theme.colors.background)
    });
    assert_eq!(id, "forest");
    assert_eq!(background, gpui::rgb(0x001b_2420).into());
}

/// Counts keychain reads; each one can show a macOS prompt.
#[derive(Default)]
struct CountingStore {
    reads: std::sync::atomic::AtomicUsize,
}

impl CredentialStore for CountingStore {
    fn password(
        &self,
        _username: &str,
    ) -> Result<Option<String>, slsk_config::credentials::CredentialError> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(None)
    }

    fn set_password(
        &self,
        _username: &str,
        _password: &str,
    ) -> Result<(), slsk_config::credentials::CredentialError> {
        Ok(())
    }

    fn delete_password(
        &self,
        _username: &str,
    ) -> Result<(), slsk_config::credentials::CredentialError> {
        Ok(())
    }
}

#[gpui::test]
fn the_keychain_is_read_once_per_username(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let detached = Client::detached();
    let credentials = Arc::new(CountingStore::default());
    let startup = Startup {
        client: detached.client,
        events: detached.event_receiver,
        credentials: credentials.clone(),
        themes_dir: PathBuf::from("/nonexistent/seek-themes"),
        watch_themes: false,
        remote: false,
        can_update: false,
        servers: None,
        current_server: None,
        connect: Arc::new(Outside::default()).services(),
        unreachable: None,
        notice: None,
        quit_with_daemon: false,
        desktop_notifications: false,
    };
    let (_app, cx) = cx.add_window_view(|window, cx| SeekApp::new(startup, window, cx));
    cx.run_until_parked();

    let mut settings = Settings::default();
    settings.account.username = "me".into();
    for step in 0..5_u8 {
        settings.appearance.font_scale = 1.0 + f32::from(step) / 10.0;
        detached
            .events
            .send(Event::SettingsChanged(Box::new(settings.clone())))
            .unwrap();
        cx.run_until_parked();
    }
    settings.account.username = "other".into();
    detached
        .events
        .send(Event::SettingsChanged(Box::new(settings)))
        .unwrap();
    cx.run_until_parked();

    assert_eq!(
        credentials.reads.load(std::sync::atomic::Ordering::SeqCst),
        2
    );
}

impl Harness<'_> {
    fn click(&mut self, selector: &'static str) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let bounds = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not on screen"));
        self.cx
            .simulate_click(bounds.center(), gpui::Modifiers::none());
        self.cx.run_until_parked();
    }

    fn section(&mut self) -> crate::app::Section {
        self.app.read_with(self.cx, |app, _| app.ui.section)
    }

    fn search_is_focused(&mut self) -> bool {
        let app = self.app.clone();
        self.cx.update(|window, cx| {
            app.read(cx)
                .inputs
                .search_query
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        })
    }
}

#[gpui::test]
fn the_top_bar_switches_sections(cx: &mut TestAppContext) {
    use crate::app::Section;
    let mut h = open(cx);
    h.send(logged_in());
    assert!(h.shows("top-bar"));
    assert!(!h.shows("rail"));
    h.click("section-tab-Transfers");
    assert_eq!(h.section(), Section::Transfers);
    h.click("section-tab-Rooms");
    assert_eq!(h.section(), Section::Rooms);
    h.click("section-tab-Settings");
    assert_eq!(h.section(), Section::Settings);
}

#[gpui::test]
fn command_k_and_slash_put_the_cursor_in_search(cx: &mut TestAppContext) {
    use crate::app::Section;
    let mut h = open(cx);
    h.send(logged_in());
    h.click("section-tab-Transfers");
    assert!(!h.search_is_focused());
    h.cx.simulate_keystrokes("cmd-k");
    assert!(h.search_is_focused());

    h.app.update_in(h.cx, |app, window, cx| {
        window.focus(&app.focus_handle, cx);
    });
    assert!(!h.search_is_focused());
    h.cx.simulate_keystrokes("/");
    assert!(h.search_is_focused());
    assert_eq!(h.section(), Section::Transfers, "focusing search stays put");

    // Inside the field, `/` is text, not a shortcut.
    h.cx.simulate_input("ac/dc");
    let text = h.app.read_with(h.cx, |app, cx| {
        app.inputs.search_query.read(cx).value().to_string()
    });
    assert_eq!(text, "ac/dc");
}

#[gpui::test]
fn the_deck_shows_speeds_and_the_leading_transfer(cx: &mut TestAppContext) {
    use crate::app::Section;
    use slsk_core::api::{Direction, Transfer, TransferId, TransferState};
    let mut h = open(cx);
    h.send(logged_in());
    assert!(h.shows("deck"));
    assert!(h.shows("trace-down"));
    assert!(h.shows("trace-up"));
    assert!(!h.shows("status-bar"));
    h.send(Event::TransferUpdated(Transfer {
        id: TransferId(7),
        direction: Direction::Download,
        username: "bob".into(),
        file: RemoteFile {
            path: "Music\\Album\\01 Intro.flac".into(),
            size: 100,
            attributes: FileAttributes::default(),
        },
        local_path: "/tmp/01 Intro.flac".into(),
        bytes_done: 40,
        state: TransferState::InProgress {
            bytes_per_sec: 4096,
        },
    }));
    h.app.update(h.cx, SeekApp::sample_speeds);
    let downloads = h.app.read_with(h.cx, |app, _| app.throughput.downloads());
    assert_eq!(downloads, [4096]);
    h.click("deck-now-moving");
    assert_eq!(h.section(), Section::Transfers);
}

#[gpui::test]
fn corners_contrast_and_font_apply_at_once(cx: &mut TestAppContext) {
    use slsk_config::settings::{Contrast, Corners, Font};
    let mut h = open(cx);
    h.send(logged_in());
    let before = h.app.read_with(h.cx, |app, _| app.theme.colors.surface);
    h.app.update_in(h.cx, |app, window, cx| {
        app.update_settings(
            |settings| {
                settings.appearance.corners = Corners::Square;
                settings.appearance.contrast = Contrast::High;
                settings.appearance.font = Font::Custom("Inter".into());
            },
            window,
            cx,
        );
    });
    let (radius, surface, font) = h.app.read_with(h.cx, |app, _| {
        (
            app.theme.radius,
            app.theme.colors.surface,
            app.theme.font.clone(),
        )
    });
    assert_eq!(radius, px(2.0));
    assert_ne!(surface, before);
    assert_eq!(font.as_ref(), "Inter");
    let component_font =
        h.cx.update(|_, cx| ComponentTheme::global(cx).font_family.clone());
    assert_eq!(component_font.as_ref(), "Inter");
    assert!(h.shows("main-layout"));
}

#[gpui::test]
fn the_top_bar_and_deck_fit_the_narrowest_window(cx: &mut TestAppContext) {
    use slsk_core::api::{Direction, Transfer, TransferId, TransferState};
    let mut h = open(cx);
    h.send(logged_in());
    h.send(Event::Connection(ConnectionState::Reconnecting {
        retry_in_secs: 30,
        reason: "Server closed the connection".into(),
    }));
    h.send(Event::TransferUpdated(Transfer {
        id: TransferId(1),
        direction: Direction::Download,
        username: "bob".into(),
        file: RemoteFile {
            path: "Music\\A very long album title\\01 A very long track title indeed.flac".into(),
            size: 100,
            attributes: FileAttributes::default(),
        },
        local_path: "/tmp/a.flac".into(),
        bytes_done: 40,
        state: TransferState::InProgress {
            bytes_per_sec: 2_000_000,
        },
    }));
    h.cx.simulate_resize(gpui::size(px(900.0), px(560.0)));
    for selector in [
        "section-tab-Users",
        "section-tab-Settings",
        "top-search",
        "deck-now-moving",
        "trace-up",
    ] {
        h.shows(selector);
        let bounds = h.cx.debug_bounds(selector).unwrap();
        assert!(
            bounds.right() <= px(900.0),
            "{selector} ends at {:?}",
            bounds.right()
        );
    }
}

#[gpui::test]
fn command_k_still_works_after_the_focused_field_goes_away(cx: &mut TestAppContext) {
    use crate::app::Section;
    let mut h = open(cx);
    h.send(logged_in());
    h.send(Event::PrivateMessage {
        username: "bob".into(),
        line: slsk_core::api::ChatLine {
            username: "bob".into(),
            text: "hello".into(),
            time: std::time::SystemTime::now(),
            incoming: true,
        },
    });
    h.app.update_in(h.cx, |app, window, cx| {
        app.select_section(Section::Chat, cx);
        app.ui.active_chat = Some("bob".into());
        let composer = app.inputs.chat_composer.read(cx).focus_handle(cx);
        window.focus(&composer, cx);
    });
    h.shows("main-layout");
    h.app
        .update(h.cx, |app, cx| app.select_section(Section::Transfers, cx));
    h.shows("main-layout");
    h.cx.simulate_keystrokes("cmd-k");
    assert!(h.search_is_focused());
}

impl Harness<'_> {
    fn bounds(&mut self, selector: &str) -> gpui::Bounds<gpui::Pixels> {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not on screen"))
    }
}

fn download(id: u64, path: &str, state: slsk_core::api::TransferState) -> Event {
    use slsk_core::api::{Direction, Transfer, TransferId};
    Event::TransferUpdated(Transfer {
        id: TransferId(id),
        direction: Direction::Download,
        username: if id.is_multiple_of(2) { "bob" } else { "amy" }.into(),
        file: RemoteFile {
            path: path.into(),
            size: 38_000_000,
            attributes: FileAttributes::default(),
        },
        local_path: "/tmp/x".into(),
        bytes_done: 12_000_000,
        state,
    })
}

#[gpui::test]
fn transfer_columns_line_up_across_the_full_width(cx: &mut TestAppContext) {
    use crate::app::Section;
    use slsk_core::api::TransferState;
    let mut h = open(cx);
    h.cx.simulate_resize(gpui::size(px(1280.0), px(800.0)));
    h.send(logged_in());
    h.send(download(
        1,
        "Music\\A\\05 - Time.mp3",
        TransferState::Failed {
            reason: "User went offline".into(),
        },
    ));
    h.send(download(
        2,
        "Music\\B\\02 - A much longer track title than the other.flac",
        TransferState::InProgress {
            bytes_per_sec: 1_000_000,
        },
    ));
    h.app
        .update(h.cx, |app, cx| app.select_section(Section::Transfers, cx));
    let (size_1, size_2) = (h.bounds("transfer-size-1"), h.bounds("transfer-size-2"));
    assert_eq!(size_1.left(), size_2.left(), "size column");
    let (actions_1, actions_2) = (
        h.bounds("transfer-actions-1"),
        h.bounds("transfer-actions-2"),
    );
    assert_eq!(actions_1.right(), actions_2.right(), "actions column");
    let row = h.bounds("transfer-row-1");
    assert!(
        row.right() >= px(1280.0 - 2.0),
        "rows span the window, but end at {:?}",
        row.right()
    );
}

#[gpui::test]
fn the_social_tabs_follow_at_the_usual_spacing(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.cx.simulate_resize(gpui::size(px(1280.0), px(800.0)));
    h.send(logged_in());
    let search = h.bounds("section-tab-Search");
    let transfers = h.bounds("section-tab-Transfers");
    let browse = h.bounds("section-tab-Browse");
    let chat = h.bounds("section-tab-Chat");
    let usual = transfers.left() - search.right();
    let between = chat.left() - browse.right();
    assert!(
        between <= usual + px(2.0),
        "{between:?} between Browse and Messages, {usual:?} elsewhere"
    );
}

#[gpui::test]
fn the_speed_traces_are_compact(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.cx.simulate_resize(gpui::size(px(1280.0), px(800.0)));
    h.send(logged_in());
    for selector in ["trace-down", "trace-up"] {
        let width = h.bounds(selector).size.width;
        assert!(
            (px(120.0)..=px(160.0)).contains(&width),
            "{selector} is {width:?} wide"
        );
    }
}

#[gpui::test]
fn settings_inputs_are_sized_to_what_they_hold(cx: &mut TestAppContext) {
    use crate::app::{Section, SettingsPage};
    let mut h = open(cx);
    h.cx.simulate_resize(gpui::size(px(1280.0), px(800.0)));
    h.send(Event::SettingsChanged(Box::default()));
    h.send(logged_in());
    h.app.update(h.cx, |app, cx| {
        app.select_section(Section::Settings, cx);
        app.ui.settings_page = SettingsPage::Network;
    });
    let port = h.bounds("settings-field-ServerPort");
    assert!(
        port.size.width <= px(140.0),
        "port is {:?}",
        port.size.width
    );
    let host = h.bounds("settings-field-ServerHost");
    assert!(
        (px(300.0)..=px(400.0)).contains(&host.size.width),
        "address is {:?}",
        host.size.width
    );
}

#[gpui::test]
fn search_result_cells_sit_under_their_headers(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.cx.simulate_resize(gpui::size(px(1280.0), px(800.0)));
    h.send(logged_in());
    let id = h.app.update_in(h.cx, |app, window, cx| {
        Inputs::set(&app.inputs.search_query, "ambient", window, cx);
        app.start_search(window, cx);
        app.ui.active_search.unwrap()
    });
    h.send(Event::SearchResults {
        id,
        results: crate::demo::fake_results("ambient"),
    });
    let header = h.bounds("search-header-Size");
    for index in [2, 3] {
        let cell = h.bounds(&format!("result-size-{index}"));
        assert_eq!(cell.left(), header.left(), "row {index}");
    }
    let speed = h.bounds("search-header-Speed");
    assert_eq!(h.bounds("result-speed-0").left(), speed.left(), "user row");
    assert!(
        speed.right() >= px(1280.0 - 120.0),
        "the table spans the window"
    );
}

#[gpui::test]
fn browsed_files_keep_their_columns_beside_long_names(cx: &mut TestAppContext) {
    use crate::app::Section;
    use slsk_proto::types::{FileEntry, SharedFolder};
    let mut h = open(cx);
    h.cx.simulate_resize(gpui::size(px(900.0), px(600.0)));
    h.send(logged_in());
    let entry = |name: &str| FileEntry {
        name: name.into(),
        size: 9_000_000,
        attributes: FileAttributes::default(),
    };
    h.send(Event::BrowseResult {
        username: "bob".into(),
        folders: vec![SharedFolder {
            path: "Music\\Album".into(),
            files: vec![
                entry("01 - Short.flac"),
                entry(&format!("02 - {}.flac", "A very long title ".repeat(8))),
            ],
        }],
    });
    h.app.update(h.cx, |app, cx| {
        app.select_section(Section::Browse, cx);
        app.ui.browse_user = Some("bob".into());
        app.ui.browse_folder = Some("Music\\Album".into());
    });
    let (short, long) = (h.bounds("browse-size-0"), h.bounds("browse-size-1"));
    assert_eq!(short.left(), long.left());
    assert_eq!(long.size.width, px(80.0));
}

#[gpui::test]
fn the_transfers_toolbar_fits_the_narrowest_window(cx: &mut TestAppContext) {
    use crate::app::Section;
    use slsk_core::api::TransferState;
    let mut h = open(cx);
    h.cx.simulate_resize(gpui::size(px(900.0), px(560.0)));
    h.send(logged_in());
    h.send(download(
        1,
        "Music\\A\\01 - Intro.flac",
        TransferState::InProgress {
            bytes_per_sec: 1_000_000,
        },
    ));
    h.app
        .update(h.cx, |app, cx| app.select_section(Section::Transfers, cx));
    for selector in ["clear-finished", "transfer-actions-1"] {
        let right = h.bounds(selector).right();
        assert!(right <= px(900.0), "{selector} ends at {right:?}");
    }
}

#[gpui::test]
fn transfer_rows_are_compact_and_columns_share_wide_windows(cx: &mut TestAppContext) {
    use crate::app::Section;
    use slsk_core::api::TransferState;
    let mut h = open(cx);
    h.cx.simulate_resize(gpui::size(px(1600.0), px(800.0)));
    h.send(logged_in());
    h.send(download(
        1,
        "Music\\A\\01 - Intro.flac",
        TransferState::Paused,
    ));
    h.send(download(
        2,
        "Music\\A\\02 - Outro.flac",
        TransferState::Paused,
    ));
    h.app
        .update(h.cx, |app, cx| app.select_section(Section::Transfers, cx));
    let row_height = h.app.read_with(h.cx, |app, _| app.theme.row_height);
    let row = h.bounds("transfer-row-1");
    assert_eq!(row.size.height, row_height);
    let file = h.bounds("transfer-file-1");
    assert!(
        file.size.width < row.size.width * 0.5,
        "the file column takes {:?} of {:?}",
        file.size.width,
        row.size.width
    );
    let (progress_1, progress_2) = (
        h.bounds("transfer-progress-1"),
        h.bounds("transfer-progress-2"),
    );
    assert!(
        progress_1.size.width > px(160.0),
        "{:?}",
        progress_1.size.width
    );
    assert_eq!(progress_1.left(), progress_2.left());
}

#[gpui::test]
fn the_browse_list_has_no_heading_until_someone_is_browsed(cx: &mut TestAppContext) {
    use crate::app::Section;
    use slsk_proto::types::SharedFolder;
    let mut h = open(cx);
    h.send(logged_in());
    h.app
        .update(h.cx, |app, cx| app.select_section(Section::Browse, cx));
    assert!(!h.shows("browse-shares-heading"));
    h.send(Event::BrowseResult {
        username: "bob".into(),
        folders: vec![SharedFolder {
            path: "Music".into(),
            files: Vec::new(),
        }],
    });
    assert!(h.shows("browse-shares-heading"));
}

#[gpui::test]
fn menu_shortcuts_switch_sections_once_logged_in(cx: &mut TestAppContext) {
    use crate::app::Section;
    let mut h = open(cx);
    h.cx.simulate_keystrokes(&primary(","));
    assert!(h.shows("login-view"), "the login screen has no settings");

    h.send(logged_in());
    h.cx.simulate_keystrokes(&primary("2"));
    assert_eq!(h.section(), Section::Transfers);
    h.cx.simulate_keystrokes(&primary(","));
    assert_eq!(h.section(), Section::Settings);
    h.cx.simulate_keystrokes(&primary("1"));
    assert_eq!(h.section(), Section::Search);
}

#[gpui::test]
fn check_for_updates_opens_the_account_page_and_reports_a_local_build(cx: &mut TestAppContext) {
    use crate::actions::CheckForUpdates;
    use crate::app::{Section, SettingsPage, UpdateStatus};
    let mut h = open(cx);
    h.send(logged_in());
    h.app.update_in(h.cx, |app, window, cx| {
        window.focus(&app.focus_handle, cx);
        window.dispatch_action(Box::new(CheckForUpdates), cx);
    });
    h.cx.run_until_parked();
    let (section, page, status) = h.app.read_with(h.cx, |app, _| {
        (
            app.ui.section,
            app.ui.settings_page,
            app.ui.update_status.clone(),
        )
    });
    assert_eq!(section, Section::Settings);
    assert_eq!(page, SettingsPage::Account);
    assert_eq!(status, Some(UpdateStatus::Unavailable));
}

#[gpui::test]
fn command_comma_opens_settings_with_nothing_focused(cx: &mut TestAppContext) {
    use crate::app::Section;
    let mut h = open(cx);
    h.send(logged_in());
    h.app.update_in(h.cx, |_, window, cx| window.blur(cx));
    h.cx.run_until_parked();
    h.cx.simulate_keystrokes(&primary(","));
    assert_eq!(h.section(), Section::Settings);
}

const HOME: &str = "seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=abc&name=Home";
const NAS: &str = "seek://pair?url=ws%3A%2F%2Fnas.local%3A2280%2Fapi%2Fws&token=def&name=NAS";

/// A folder for the saved servers, with `saved` already in it.
fn server_files(saved: &[&str]) -> (tempfile::TempDir, ServerFiles) {
    let root = tempfile::tempdir().unwrap();
    let files = ServerFiles {
        paths: slsk_config::paths::Paths::under(root.path()),
        tokens: Arc::new(MemoryStore::default()),
    };
    for link in saved {
        let link = PairingLink::parse(link).unwrap();
        slsk_core::remote::save_server(&files, &link).0.unwrap();
    }
    (root, files)
}

fn saved_names(files: &ServerFiles) -> Vec<String> {
    Servers::load(&files.paths)
        .servers
        .into_iter()
        .map(|server| server.name)
        .collect()
}

impl Harness<'_> {
    fn type_server(&mut self, address: &str, token: &str) {
        self.app.update_in(self.cx, |app, window, cx| {
            let panel = app.connect_panel().expect("the Connect view is open");
            let (address_field, token_field) = panel.read(cx).fields();
            Inputs::set(&address_field, address, window, cx);
            Inputs::set(&token_field, token, window, cx);
        });
    }

    fn restarts(&self) -> Vec<Vec<String>> {
        self.outside.restarts.lock().unwrap().clone()
    }

    /// Lets the Connect view look at the screen once more.
    fn next_look(&mut self) {
        self.cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(2));
        self.cx.run_until_parked();
    }
}

fn switched_to(url: &str) -> Vec<Vec<String>> {
    vec![vec!["--server".to_owned(), url.to_owned()]]
}

#[gpui::test]
fn connecting_to_a_server_works_before_login(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files.clone()));
    h.click("login-connect");
    assert!(h.shows("connect-view"));
    h.type_server("https://seek.example.com/settings", "abc");
    h.click("connect-submit");
    let saved = Servers::load(&files.paths);
    let server = saved.find("seek.example.com").unwrap();
    assert_eq!(
        Servers::token(server, files.tokens.as_ref())
            .unwrap()
            .as_deref(),
        Some("abc")
    );
    assert_eq!(h.restarts(), switched_to("wss://seek.example.com/api/ws"));
}

#[gpui::test]
fn a_refused_server_shows_why_and_saves_nothing(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files.clone()));
    h.click("login-connect");
    h.type_server("not an address", "abc");
    h.click("connect-submit");
    assert!(h.shows("connect-error"));
    assert!(h.outside.tried.lock().unwrap().is_empty());

    *h.outside.answer.lock().unwrap() = Err("seekd refused the token".into());
    h.type_server("seek.example.com", "wrong");
    h.click("connect-submit");
    assert!(h.shows("connect-error"));
    assert_eq!(h.outside.tried.lock().unwrap().len(), 1);
    assert_eq!(saved_names(&files), Vec::<String>::new());
    assert_eq!(h.restarts(), Vec::<Vec<String>>::new());
}

#[gpui::test]
fn closing_the_view_during_an_attempt_saves_nothing(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files.clone()));
    h.click("login-connect");
    h.type_server("seek.example.com", "abc");
    h.app.update_in(h.cx, |app, window, cx| {
        let panel = app.connect_panel().unwrap();
        panel.update(cx, |panel, cx| {
            panel.submit(window, cx);
            panel.close(cx);
        });
    });
    h.cx.run_until_parked();
    assert!(!h.shows("connect-view"));
    assert_eq!(saved_names(&files), Vec::<String>::new());
    assert_eq!(h.restarts(), Vec::<Vec<String>>::new());
}

#[gpui::test]
fn a_code_on_screen_is_offered_and_waits_for_a_click(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files.clone()));
    *h.outside.access.lock().unwrap() = Access::Ready;
    h.click("login-connect");
    assert!(!h.shows("connect-offer"));
    *h.outside.on_screen.lock().unwrap() = vec![HOME, NAS];
    h.next_look();
    assert!(h.shows("connect-offer"));
    assert!(h.outside.tried.lock().unwrap().is_empty());
    assert_eq!(saved_names(&files), Vec::<String>::new());

    let first = h.offered();
    h.click("connect-offer-refuse");
    h.next_look();
    let second = h.offered();
    assert_ne!(first, second);
    h.click("connect-offer-refuse");
    h.next_look();
    assert!(!h.shows("connect-offer"));
    assert!(h.shows("connect-address"));

    h.click("connect-back");
    h.click("login-connect");
    h.next_look();
    h.click("connect-offer-accept");
    assert_eq!(h.restarts(), switched_to(&first));
    assert_eq!(saved_names(&files).len(), 1);
}

impl Harness<'_> {
    fn offered(&mut self) -> String {
        self.app.read_with(self.cx, |app, cx| {
            let panel = app.connect_panel().expect("the Connect view is open");
            panel
                .read(cx)
                .offered()
                .expect("a server is offered")
                .url
                .clone()
        })
    }
}

#[gpui::test]
fn the_screen_is_read_only_while_the_view_looks_for_a_code(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files));
    *h.outside.access.lock().unwrap() = Access::Ready;
    h.next_look();
    assert_eq!(h.outside.captures(), 0);
    h.click("login-connect");
    h.next_look();
    let looks = h.outside.captures();
    assert!(looks >= 2, "{looks}");
    h.click("connect-back");
    let looks = h.outside.captures();
    h.next_look();
    h.next_look();
    assert_eq!(h.outside.captures(), looks);

    *h.outside.on_screen.lock().unwrap() = vec![HOME];
    h.click("login-connect");
    h.next_look();
    let looks = h.outside.captures();
    h.next_look();
    assert_eq!(h.outside.captures(), looks);
}

#[gpui::test]
fn the_server_in_use_is_not_offered_again(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[HOME]);
    let mut h = open_with(cx, |startup| {
        startup.servers = Some(files);
        startup.current_server = Some("wss://seek.example.com/api/ws".into());
    });
    *h.outside.access.lock().unwrap() = Access::Ready;
    *h.outside.on_screen.lock().unwrap() = vec![HOME];
    h.click("login-connect");
    h.next_look();
    assert!(!h.shows("connect-offer"));
    assert!(h.shows("connect-already"));
    h.type_server("seek.example.com", "abc");
    h.click("connect-submit");
    assert!(h.shows("connect-error"));
    assert!(h.outside.tried.lock().unwrap().is_empty());
}

#[gpui::test]
fn without_permission_nothing_is_captured_until_it_is_given(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files));
    *h.outside.access.lock().unwrap() = Access::NeedsPermission;
    *h.outside.on_screen.lock().unwrap() = vec![HOME];
    h.click("login-connect");
    h.next_look();
    assert_eq!(h.outside.permission_asked.load(Ordering::SeqCst), 0);
    h.click("connect-find-code");
    h.next_look();
    assert_eq!(h.outside.permission_asked.load(Ordering::SeqCst), 1);
    assert_eq!(h.outside.captures(), 0);
    assert!(h.shows("connect-screen-settings"));
    *h.outside.access.lock().unwrap() = Access::Ready;
    h.next_look();
    assert!(h.shows("connect-offer"));
}

#[gpui::test]
fn a_desktop_that_asks_each_time_is_read_once_per_click(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files));
    *h.outside.access.lock().unwrap() = Access::AsksEachTime;
    h.click("login-connect");
    h.next_look();
    assert_eq!(h.outside.captures(), 0);
    h.click("connect-find-code");
    h.next_look();
    assert_eq!(h.outside.captures(), 1);
    *h.outside.on_screen.lock().unwrap() = vec![HOME];
    h.click("connect-find-code");
    assert_eq!(h.outside.captures(), 2);
    assert!(h.shows("connect-offer"));

    h.click("connect-offer-refuse");
    h.click("connect-find-code");
    assert!(h.shows("connect-offer"), "asking again shows it again");
}

#[gpui::test]
fn a_failed_look_is_retried_by_itself_not_by_a_button(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files));
    *h.outside.access.lock().unwrap() = Access::Ready;
    h.outside.broken.store(true, Ordering::SeqCst);
    h.click("login-connect");
    h.next_look();
    assert!(!h.shows("connect-find-code"));
    h.outside.broken.store(false, Ordering::SeqCst);
    *h.outside.on_screen.lock().unwrap() = vec![HOME];
    h.next_look();
    assert!(h.shows("connect-offer"));
}

#[gpui::test]
fn a_message_behind_the_connect_view_stays_unread_until_it_closes(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files));
    h.send(logged_in());
    h.app.update_in(h.cx, |app, window, cx| {
        app.open_chat("friend", cx);
        app.open_connect(None, window, cx);
    });
    h.send(Event::PrivateMessage {
        username: "friend".into(),
        line: slsk_core::api::ChatLine {
            username: "friend".into(),
            text: "hello".into(),
            time: std::time::SystemTime::now(),
            incoming: true,
        },
    });
    let unread = |h: &mut Harness| {
        h.app
            .read_with(h.cx, |app, _| app.state.private_chats["friend"].unread)
    };
    assert_eq!(unread(&mut h), 1);
    h.click("connect-back");
    assert_eq!(unread(&mut h), 0);
}

#[gpui::test]
fn a_link_from_the_os_is_offered_not_saved(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files.clone()));
    h.app.update_in(h.cx, |app, window, cx| {
        app.open_links(&["seek://nonsense".into(), HOME.into()], window, cx);
    });
    assert!(h.shows("connect-offer"));
    assert_eq!(saved_names(&files), Vec::<String>::new());
    h.click("connect-offer-refuse");
    assert!(!h.shows("connect-view"));
    assert_eq!(saved_names(&files), Vec::<String>::new());
}

#[gpui::test]
fn a_saved_server_can_be_picked_before_login(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[HOME]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files));
    h.click("login-connect");
    h.click("connect-saved-0");
    assert_eq!(h.restarts(), switched_to("wss://seek.example.com/api/ws"));
}

#[gpui::test]
fn an_unreachable_server_is_named_on_the_login_card_with_a_retry(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[HOME]);
    let mut h = open_with(cx, |startup| {
        startup.servers = Some(files);
        startup.unreachable = Some(SavedServer {
            name: "Home".into(),
            url: "wss://seek.example.com/api/ws".into(),
        });
        startup.notice = Some("Could not reach Home".into());
    });
    assert!(h.shows("login-unreachable"));
    h.click("login-retry");
    assert_eq!(h.restarts(), switched_to("wss://seek.example.com/api/ws"));
}

#[gpui::test]
fn the_login_card_leads_back_to_this_computer(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[HOME]);
    let mut h = open_with(cx, |startup| {
        startup.servers = Some(files);
        startup.current_server = Some("wss://seek.example.com/api/ws".into());
    });
    h.click("login-use-local");
    assert_eq!(h.restarts(), vec![vec!["--local".to_owned()]]);
}

#[gpui::test]
fn a_connected_server_can_be_left_without_logging_it_out(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[HOME]);
    let mut h = open_with(cx, |startup| {
        startup.servers = Some(files);
        startup.current_server = Some("wss://seek.example.com/api/ws".into());
    });
    h.send(logged_in());
    h.app.update_in(h.cx, |app, _, cx| {
        app.open_settings(crate::app::SettingsPage::Account, cx);
    });
    assert!(!h.shows("account-log-out"));
    h.sent();

    h.click("server-log-out");
    assert!(h.shows("log-out-confirm"));
    h.click("log-out-cancel");
    assert!(!h.shows("log-out-confirm"));
    h.click("server-disconnect");
    assert_eq!(h.restarts(), vec![vec!["--local".to_owned()]]);
    assert!(!h.sent().contains(&Command::Disconnect));

    h.click("server-log-out");
    h.click("log-out-confirm");
    assert!(h.sent().contains(&Command::Disconnect));
}

#[gpui::test]
fn the_port_can_be_checked_again_from_the_settings(cx: &mut TestAppContext) {
    use slsk_core::api::PortCheck;

    let mut h = open(cx);
    h.send(logged_in());
    h.app.update_in(h.cx, |app, _, cx| {
        app.open_settings(crate::app::SettingsPage::Network, cx);
    });
    assert!(!h.shows("check-port"));

    h.send(Event::PortCheck(Some(PortCheck::Closed {
        port: 2234,
        checked_at: std::time::SystemTime::now(),
    })));
    h.sent();
    h.click("check-port");
    assert_eq!(h.sent(), vec![Command::CheckPort]);

    h.send(Event::PortCheck(Some(PortCheck::Checking)));
    assert!(!h.shows("check-port"));
}

#[gpui::test]
fn on_this_computer_log_out_needs_no_question(cx: &mut TestAppContext) {
    let mut h = open(cx);
    h.send(logged_in());
    h.app.update_in(h.cx, |app, _, cx| {
        app.open_settings(crate::app::SettingsPage::Account, cx);
    });
    assert!(!h.shows("server-disconnect"));
    h.sent();
    h.click("account-log-out");
    assert!(h.sent().contains(&Command::Disconnect));
}

#[gpui::test]
fn settings_add_a_server_from_a_pasted_link_and_forget_it(cx: &mut TestAppContext) {
    let (_root, files) = server_files(&[NAS]);
    let mut h = open_with(cx, |startup| startup.servers = Some(files.clone()));
    h.send(logged_in());
    h.app.update_in(h.cx, |app, _, cx| {
        app.open_settings(crate::app::SettingsPage::Servers, cx);
    });
    h.click("settings-add-server");
    h.type_server(HOME, "");
    h.click("connect-submit");
    assert!(h.shows("connect-offer"));
    h.click("connect-offer-refuse");
    assert!(h.shows("connect-address"));
    h.click("connect-submit");
    h.click("connect-offer-accept");
    assert_eq!(saved_names(&files), ["NAS", "Home"]);

    let nas = Servers::load(&files.paths).find("NAS").unwrap().clone();
    h.app.update(h.cx, |app, cx| app.forget_server(&nas, cx));
    assert_eq!(saved_names(&files), ["Home"]);
}

#[gpui::test]
fn a_private_message_elsewhere_is_due_a_notification_unless_turned_off(cx: &mut TestAppContext) {
    let message = |text: &str| Event::PrivateMessage {
        username: "erin".into(),
        line: slsk_core::api::ChatLine {
            username: "erin".into(),
            text: text.into(),
            time: std::time::SystemTime::now(),
            incoming: true,
        },
    };
    let mut h = open(cx);
    h.send(logged_in());
    h.send(message("hi"));
    let alert = h
        .app
        .read_with(h.cx, |app, _| app.last_alert.clone())
        .unwrap();
    assert_eq!(alert.title, "Message from erin");

    let mut settings = slsk_config::settings::Settings::default();
    settings.notifications.private_messages = false;
    h.app.update_in(h.cx, |app, _, _| app.last_alert = None);
    h.send(Event::SettingsChanged(Box::new(settings)));
    h.send(message("still there?"));
    assert_eq!(h.app.read_with(h.cx, |app, _| app.last_alert.clone()), None);
}

#[gpui::test]
fn opening_an_alerts_target_shows_the_conversation(cx: &mut TestAppContext) {
    use crate::app::Section;
    let mut h = open(cx);
    h.send(logged_in());
    h.app.update_in(h.cx, |app, _, cx| {
        app.open_alert_target(
            &slsk_core::alert::AlertTarget::PrivateChat("erin".into()),
            cx,
        );
    });
    let (section, chat) = h
        .app
        .read_with(h.cx, |app, _| (app.ui.section, app.ui.active_chat.clone()));
    assert_eq!(section, Section::Chat);
    assert_eq!(chat.as_deref(), Some("erin"));
}

mod people {
    use std::time::Duration;

    use slsk_core::api::{ChatLine, Gap, GapReason, RoomMember, UserInfo};
    use slsk_proto::types::{UserStats, UserStatus};

    use super::*;
    use crate::app::Section;

    fn room_line(username: &str, text: &str) -> ChatLine {
        ChatLine {
            username: username.into(),
            text: text.into(),
            time: std::time::SystemTime::now(),
            incoming: true,
        }
    }

    fn in_a_room_with_bob<'a>(cx: &'a mut TestAppContext, texts: &[&str]) -> Harness<'a> {
        let mut h = open(cx);
        h.send(logged_in());
        h.send(Event::SettingsChanged(Box::default()));
        h.send(Event::RoomJoined {
            room: "indie".into(),
            members: vec![RoomMember {
                username: "bob".into(),
                status: UserStatus::Online,
                stats: UserStats::default(),
            }],
        });
        for text in texts {
            h.send(Event::RoomMessage {
                room: "indie".into(),
                line: room_line("bob", text),
            });
        }
        h.app
            .update(h.cx, |app, cx| app.select_section(Section::Rooms, cx));
        h.sent();
        h
    }

    #[gpui::test]
    fn time_offline_shows_after_the_messages_before_it(cx: &mut TestAppContext) {
        let mut h = in_a_room_with_bob(cx, &["hi"]);
        assert!(!h.shows("missing-1"));
        let now = std::time::SystemTime::now();
        h.send(Event::GapRecorded(Gap {
            from: now + Duration::from_mins(1),
            to: now + Duration::from_mins(9),
            reason: GapReason::DaemonDown,
        }));
        assert!(h.shows("missing-1"));
    }

    #[gpui::test]
    fn clicking_a_name_opens_a_card_that_asks_about_them(cx: &mut TestAppContext) {
        let mut h = in_a_room_with_bob(cx, &["hi"]);
        h.click("member-0");
        assert!(h.shows("user-card"));
        assert_eq!(h.section(), Section::Rooms);
        assert_eq!(
            h.sent(),
            [
                Command::WatchUser("bob".into()),
                Command::GetUserInfo("bob".into())
            ]
        );
        h.cx.simulate_keystrokes("escape");
        assert!(!h.shows("user-card"));

        h.click("author-0");
        assert!(h.shows("user-card"));
        h.cx.simulate_click(
            gpui::point(gpui::px(3.0), gpui::px(300.0)),
            gpui::Modifiers::none(),
        );
        assert!(!h.shows("user-card"));

        h.click("author-0");
        h.click("user-card-message");
        assert_eq!(h.section(), Section::Chat);
        assert!(!h.shows("user-card"));
        h.click("chat-title");
        assert!(h.shows("user-card"));
    }

    #[gpui::test]
    fn banning_from_the_card_asks_first(cx: &mut TestAppContext) {
        let mut h = in_a_room_with_bob(cx, &[]);
        h.click("member-0");
        h.sent();
        h.click("user-card-ban");
        assert_eq!(h.sent(), []);
        h.click("user-card-ban-confirm");
        assert_eq!(h.sent(), [Command::BanUser("bob".into())]);
        assert!(!h.shows("user-card"));
    }

    #[gpui::test]
    fn the_card_fills_in_when_they_answer_late(cx: &mut TestAppContext) {
        let mut h = in_a_room_with_bob(cx, &[]);
        h.click("member-0");
        let waited_long = |h: &mut Harness<'_>| {
            h.app.read_with(h.cx, |app, _| {
                app.ui.user_card.as_ref().unwrap().waited_long
            })
        };
        assert!(!waited_long(&mut h));
        h.cx.executor().advance_clock(Duration::from_secs(21));
        h.cx.run_until_parked();
        assert!(waited_long(&mut h));

        let mut picture = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(40, 20)
            .write_to(&mut picture, image::ImageFormat::Png)
            .unwrap();
        h.send(Event::UserInfo {
            username: "bob".into(),
            info: UserInfo {
                description: "hi".into(),
                picture: Some(picture.into_inner()),
                upload_slots: 2,
                queue_size: 0,
                slots_free: true,
            },
        });
        assert!(h.shows("user-card"));
        let has_picture = h.app.read_with(h.cx, |app, _| {
            app.ui.user_card.as_ref().unwrap().picture.is_some()
        });
        assert!(has_picture);
    }

    #[gpui::test]
    fn a_message_seek_cannot_show_copies_the_original(cx: &mut TestAppContext) {
        let poll = "!SS1!eNqrVipTsjLUUSpRslJS0lEqULKqVsoGsgvyc3L08lLLgWKFQG54RmZyhkJiTlJprkJaZlFxib1SbS0A8kwR+A==";
        let mut h = in_a_room_with_bob(cx, &["/me waves", poll]);
        assert!(h.shows("action-0"));
        h.click("unsupported-1");
        let copied = h.cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some(poll));
    }
}

mod emoji {
    use slsk_config::paths::Paths;
    use slsk_config::recent_emoji::RecentEmoji;

    use super::*;
    use crate::app::Section;

    /// In a room, with the cursor in the message box.
    fn writing(cx: &mut TestAppContext, change: impl FnOnce(&mut Startup)) -> Harness<'_> {
        let mut h = open_with(cx, change);
        h.send(logged_in());
        h.send(Event::RoomJoined {
            room: "indie".into(),
            members: Vec::new(),
        });
        h.app
            .update(h.cx, |app, cx| app.select_section(Section::Rooms, cx));
        h.app.update_in(h.cx, |app, window, cx| {
            let composer = app.inputs.room_composer.clone();
            composer.update(cx, |composer, cx| composer.focus(window, cx));
        });
        h.cx.run_until_parked();
        h.sent();
        h
    }

    impl Harness<'_> {
        fn types(&mut self, text: &str) {
            self.cx.simulate_input(text);
            self.cx.run_until_parked();
        }

        fn presses(&mut self, keys: &str) {
            self.cx.simulate_keystrokes(keys);
            self.cx.run_until_parked();
        }

        fn message(&mut self) -> String {
            self.app.read_with(self.cx, |app, cx| {
                app.inputs.text(&app.inputs.room_composer, cx)
            })
        }

        fn said(&mut self) -> Vec<String> {
            self.sent()
                .into_iter()
                .filter_map(|command| match command {
                    Command::SayInRoom { text, .. } => Some(text),
                    _ => None,
                })
                .collect()
        }
    }

    #[gpui::test]
    fn enter_picks_the_match_and_only_then_sends(cx: &mut TestAppContext) {
        let mut h = writing(cx, |_| {});
        h.types("nice :smi");
        assert!(h.shows("emoji-matches"));
        h.presses("enter");
        assert_eq!(h.message(), "nice 😄");
        assert!(!h.shows("emoji-matches"));
        assert_eq!(h.said(), [""; 0]);
        h.presses("enter");
        assert_eq!(h.said(), ["nice 😄"]);
    }

    #[gpui::test]
    fn arrows_choose_a_match_and_escape_leaves_the_text(cx: &mut TestAppContext) {
        let mut h = writing(cx, |_| {});
        h.types(":smi");
        h.presses("down tab");
        assert_eq!(h.message(), "😏");
        h.types(":smi");
        h.presses("up up enter");
        assert_eq!(h.message(), "😏😈");
        h.types(" :smi");
        h.presses("escape");
        assert!(!h.shows("emoji-matches"));
        h.types("l");
        assert!(!h.shows("emoji-matches"), "still the same code");
        h.presses("enter");
        assert_eq!(h.said(), ["😏😈 :smil"]);
        h.types(":smi");
        h.click("emoji-match-2");
        assert_eq!(h.message(), "😃");
    }

    #[gpui::test]
    fn a_whole_code_becomes_an_emoji(cx: &mut TestAppContext) {
        let mut h = writing(cx, |_| {});
        h.types("at 10:30 :fire: :DD");
        assert_eq!(h.message(), "at 10:30 🔥 :DD");
        assert!(!h.shows("emoji-matches"));
        h.app.update_in(h.cx, |app, window, cx| {
            Inputs::set(&app.inputs.room_composer, "pasted :cat:", window, cx);
        });
        h.presses("enter");
        assert_eq!(h.said(), ["pasted 🐱"]);
    }

    #[gpui::test]
    fn the_picker_inserts_at_the_cursor(cx: &mut TestAppContext) {
        let mut h = writing(cx, |_| {});
        h.types("ab");
        h.presses("left");
        h.click("emoji-button");
        assert!(h.shows("emoji-picker"));
        h.presses("right down shift-enter");
        assert!(h.shows("emoji-picker"), "shift keeps it open");
        let first = h.message();
        assert!(first.starts_with('a') && first.ends_with('b') && first.len() > 2);
        h.types("headph");
        h.presses("enter");
        assert!(!h.shows("emoji-picker"));
        assert_eq!(h.message(), first.replace('b', "🎧b"));
        h.types("c");
        assert_eq!(
            h.message(),
            first.replace('b', "🎧cb"),
            "back in the message"
        );
        assert_eq!(h.said(), [""; 0]);
    }

    #[gpui::test]
    fn the_picker_closes_without_changing_the_message(cx: &mut TestAppContext) {
        let mut h = writing(cx, |_| {});
        h.click("emoji-button");
        h.click("emoji-button");
        assert!(!h.shows("emoji-picker"), "a second click closes it");
        h.click("emoji-button");
        h.types("qwerty");
        h.presses("enter escape");
        assert!(!h.shows("emoji-picker"));
        h.click("emoji-button");
        h.cx.simulate_click(gpui::point(px(400.0), px(80.0)), gpui::Modifiers::none());
        h.cx.run_until_parked();
        assert!(!h.shows("emoji-picker"));
        h.click("emoji-button");
        h.app
            .update(h.cx, |app, cx| app.select_section(Section::Users, cx));
        h.app
            .update(h.cx, |app, cx| app.select_section(Section::Rooms, cx));
        assert!(!h.shows("emoji-picker"));
        assert_eq!(h.message(), "");
    }

    #[gpui::test]
    fn categories_jump_and_follow_the_keys(cx: &mut TestAppContext) {
        let mut h = writing(cx, |_| {});
        h.click("emoji-button");
        h.click("emoji-category-8");
        h.presses("shift-enter tab shift-tab enter");
        assert_eq!(h.message(), "🏁🏧", "the first flag, then the first symbol");
    }

    #[gpui::test]
    fn recent_emoji_are_kept_on_this_computer(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::under(folder.path());
        let files = ServerFiles {
            paths: paths.clone(),
            tokens: Arc::new(MemoryStore::default()),
        };
        let mut h = writing(cx, |startup| startup.servers = Some(files));
        h.types(":headph");
        h.presses("enter");
        assert_eq!(RecentEmoji::load(&paths).recent, ["🎧"]);
        h.click("emoji-button");
        h.presses("enter");
        assert_eq!(h.message(), "🎧🎧", "it's the first in the picker now");
    }
}
