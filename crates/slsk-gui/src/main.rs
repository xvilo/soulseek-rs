//! Starts Seek: takes the single-instance lock, starts the engine (or the
//! demo with `--demo`, or attaches to `seekd`), and opens the window.

// Without this, Windows opens a console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use gpui::{
    App, AppContext, Bounds, Context, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, TaskExt as _, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, point, px, size,
};
use gpui_component::Root;
use gpui_kit_assets::AllAssets;
use slsk_config::credentials::{CredentialStore, KeychainStore, MemoryStore};
use slsk_config::paths::Paths;
use slsk_config::servers::ServerFiles;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::remote::{AttachError, Launch, Launched, PairingLink, find_seekd, launch};
use slsk_gui::app::{SeekApp, Startup};
use slsk_gui::components::button::{Variant, button};
use slsk_gui::connect::{ConnectEvent, ConnectPanel, ConnectServices};
use slsk_gui::demo;
use slsk_gui::theme::{SeekTheme, apply_to_components};
use slsk_update::Updater;

const ENGINE_STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

fn main() {
    let demo_mode = std::env::args().any(|arg| arg == "--demo");
    let Some(paths) = Paths::platform() else {
        eprintln!("Seek could not find your home folder.");
        std::process::exit(1);
    };

    let choice = match Launch::from_args(std::env::args().skip(1), std::env::var("SEEK_TOKEN").ok())
    {
        Ok(choice) => choice,
        Err(error) => {
            show_message("Seek could not start", error);
            return;
        }
    };

    let choice = match choice {
        // Windows and Linux start a second copy of Seek for a link. It only
        // asks about the server, so it needs no engine and can run next to
        // the first one.
        Launch::Open(link) => {
            show_offer(paths, link);
            return;
        }
        choice => choice,
    };

    // A debug build would leave links pointing into a build folder.
    if !demo_mode && !cfg!(debug_assertions) {
        std::thread::spawn(|| {
            let registered =
                std::env::current_exe().and_then(|exe| slsk_gui::link_scheme::register(&exe));
            if let Err(err) = registered {
                eprintln!("Seek won't open seek:// links: {err}");
            }
        });
    }

    // macOS hands over seek:// links to a running app as events, not
    // arguments.
    let (link_sender, mut links) = tokio::sync::mpsc::unbounded_channel::<Vec<String>>();
    let application = gpui_platform::application().with_assets(AllAssets);
    application.on_open_urls(move |urls| {
        let _ = link_sender.send(urls);
    });
    // Only once the app runs does macOS know it as Seek. A seekd started
    // before that would be taken for it, and get its links.
    application.run(move |cx: &mut App| {
        let connect = ConnectServices::real();
        // The demo never touches the real data folder, so it can run next to a
        // real session.
        let mut remote = false;
        let mut notice = None;
        let mut current_server = None;
        let mut unreachable = None;
        let mut quit_with_daemon = false;
        let (client, events, credentials, lock): (_, _, Arc<dyn CredentialStore>, _) = if demo_mode
        {
            let (client, events) = demo::start();
            (client, events, Arc::new(MemoryStore::default()), None)
        } else {
            match launch(&paths, choice, &KeychainStore, find_seekd().as_deref()) {
                // Attached to a daemon elsewhere, the password belongs to that machine.
                Ok(Launched {
                    session,
                    notice: launched_notice,
                    server,
                    ..
                }) if session.paths_are_elsewhere() => {
                    remote = true;
                    notice = launched_notice;
                    current_server = server.map(|server| server.url).or(session.remote);
                    (
                        session.client,
                        session.events,
                        Arc::new(MemoryStore::default()),
                        None,
                    )
                }
                Ok(Launched {
                    session,
                    notice: launched_notice,
                    server,
                    unreachable: unreachable_server,
                }) => {
                    notice = launched_notice;
                    unreachable = unreachable_server;
                    quit_with_daemon = session.found_locally;
                    current_server = server.map(|server| server.url);
                    (
                        session.client,
                        session.events,
                        Arc::new(KeychainStore),
                        session.lock,
                    )
                }
                Err(AttachError::AlreadyRunning) => {
                    open_message(
                        cx,
                        "Seek is already running",
                        "Switch to the open window, or quit it before starting another.".into(),
                    );
                    return;
                }
                Err(AttachError::Lock(error)) => {
                    eprintln!(
                        "Seek could not create its lock file, continuing without it: {error}"
                    );
                    let (client, events) = slsk_core::start_engine(paths.clone());
                    (client, events, Arc::new(KeychainStore), None)
                }
                Err(error) => {
                    open_message(cx, "Seek could not start", error.to_string());
                    return;
                }
            }
        };
        let updater = (!demo_mode && Settings::load(&paths).settings.updates.check_on_start)
            .then(|| Updater::for_running_app(slsk_update::asset::Variant::Gui))
            .flatten();
        let engine = client.clone();
        let startup = Startup {
            client,
            events,
            credentials,
            themes_dir: paths.themes_dir(),
            watch_themes: !demo_mode,
            remote,
            can_update: !demo_mode,
            servers: (!demo_mode).then(|| ServerFiles {
                paths: paths.clone(),
                tokens: Arc::new(KeychainStore),
            }),
            current_server,
            connect,
            unreachable,
            notice,
            quit_with_daemon,
            desktop_notifications: !demo_mode,
        };

        gpui_component::init(cx);
        slsk_gui::menus::handle_app_actions(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        // GPUI gives quit handlers only 200 ms, too little for releasing
        // the router port mapping, so this blocks the closing app instead.
        cx.on_app_quit(move |_| {
            let _held_until_quit = &lock;
            if !engine.shutdown(ENGINE_STOP_TIMEOUT) {
                eprintln!("Seek quit before it finished saving the download queue.");
            }
            async {}
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1280.0), px(820.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Seek".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.0), px(16.0))),
            }),
            window_min_size: Some(size(px(900.0), px(560.0))),
            ..WindowOptions::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            let app = SeekApp::new_entity(startup, window, cx);
            // After the app has bound its keys, so the menus show them.
            if cfg!(target_os = "macos") {
                cx.set_menus(slsk_gui::menus::menus());
            }
            if let Some(updater) = updater {
                app.update(cx, |app, cx| app.check_for_update(updater, cx));
            }
            let weak = app.downgrade();
            window
                .spawn(cx, async move |cx| {
                    while let Some(urls) = links.recv().await {
                        let shown = weak.update_in(cx, |app, window, cx| {
                            app.open_links(&urls, window, cx);
                        });
                        if shown.is_err() {
                            break;
                        }
                    }
                })
                .detach();
            cx.new(|cx| Root::new(app, window, cx))
        });
        cx.spawn(async move |_| {
            if let Err(error) = opened.await {
                eprintln!("Seek could not open its window: {error:#}");
                std::process::exit(1);
            }
        })
        .detach();
        cx.activate(true);
    });
}

/// A window with nothing but the question whether to connect to the server
/// in `link`.
fn show_offer(paths: Paths, link: PairingLink) {
    let application = gpui_platform::application().with_assets(AllAssets);
    application.run(move |cx: &mut App| {
        gpui_component::init(cx);
        slsk_gui::fonts::register(cx);
        let theme = SeekTheme::default_dark();
        apply_to_components(&theme, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(520.0), px(420.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Seek".into()),
                ..TitlebarOptions::default()
            }),
            ..WindowOptions::default()
        };
        cx.open_window(options, |window, cx| {
            let files = ServerFiles {
                paths,
                tokens: Arc::new(KeychainStore),
            };
            let services = ConnectServices::real();
            let restart = services.restart.clone();
            let panel = cx
                .new(|cx| ConnectPanel::new(files, None, services, Some(link), theme, window, cx));
            cx.subscribe(&panel, move |panel, event, cx| match event {
                ConnectEvent::Closed => cx.quit(),
                ConnectEvent::Chosen(server) => match restart(Launch::args(Some(server))) {
                    Ok(()) => cx.quit(),
                    Err(err) => panel.update(cx, |panel, cx| {
                        panel.error = Some(format!("Seek could not start: {err}"));
                        cx.notify();
                    }),
                },
            })
            .detach();
            cx.new(|cx| Root::new(panel, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

struct Message {
    theme: SeekTheme,
    title: &'static str,
    body: String,
}

impl Render for Message {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.theme.colors;
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.0))
            .bg(c.background)
            .text_color(c.text)
            .child(div().text_size(self.theme.text.title).child(self.title))
            .child(
                div()
                    .px(px(24.0))
                    .text_center()
                    .text_color(c.text_muted)
                    .child(self.body.clone()),
            )
            .child(
                button("quit", "OK", Variant::Primary, &self.theme).on_click(|_, _, cx| cx.quit()),
            )
    }
}

fn show_message(title: &'static str, body: String) {
    gpui_platform::application().run(move |cx: &mut App| open_message(cx, title, body));
}

fn open_message(cx: &mut App, title: &'static str, body: String) {
    let theme = SeekTheme::default_dark();
    let bounds = Bounds::centered(None, size(px(480.0), px(220.0)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Seek".into()),
                ..TitlebarOptions::default()
            }),
            is_resizable: false,
            ..WindowOptions::default()
        },
        move |_, cx| cx.new(|_| Message { theme, title, body }),
    )
    .detach_and_log_err(cx);
    cx.on_window_closed(|cx, _| cx.quit()).detach();
    cx.activate(true);
}
