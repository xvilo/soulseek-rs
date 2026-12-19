//! Starts Seek: takes the single-instance lock, starts the engine (or the
//! demo with `--demo`), and opens the window.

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
use slsk_config::instance::{InstanceLock, LockError};
use slsk_config::paths::Paths;
use slsk_config::settings::Settings;
use slsk_core::Client;
use slsk_gui::app::{SeekApp, Startup};
use slsk_gui::components::button::{Variant, button};
use slsk_gui::demo;
use slsk_gui::theme::SeekTheme;
use slsk_update::Updater;

const ENGINE_STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

fn main() {
    let demo_mode = std::env::args().any(|arg| arg == "--demo");
    let Some(paths) = Paths::platform() else {
        eprintln!("Seek could not find your home folder.");
        std::process::exit(1);
    };

    // The demo never touches the real data folder, so it can run next to a
    // real session.
    let lock = if demo_mode {
        None
    } else {
        match InstanceLock::acquire(&paths) {
            Ok(lock) => Some(lock),
            Err(LockError::AlreadyRunning) => {
                show_already_running();
                return;
            }
            Err(error) => {
                eprintln!("Seek could not create its lock file, continuing without it: {error}");
                None
            }
        }
    };

    let (client, events, credentials): (_, _, Arc<dyn CredentialStore>) = if demo_mode {
        let (client, events) = demo::start();
        (client, events, Arc::new(MemoryStore::default()))
    } else {
        let (client, events) = Client::start(paths.clone());
        (client, events, Arc::new(KeychainStore))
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
    };

    gpui_platform::application()
        .with_assets(AllAssets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            // GPUI gives quit handlers only 200 ms, too little for releasing
            // the router port mapping, so this blocks the closing app instead.
            cx.on_app_quit(move |_| {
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
                if let Some(updater) = updater {
                    app.update(cx, |app, cx| app.check_for_update(updater, cx));
                }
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
    drop(lock);
}

struct AlreadyRunning {
    theme: SeekTheme,
}

impl Render for AlreadyRunning {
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
            .child(
                div()
                    .text_size(self.theme.text.title)
                    .child("Seek is already running"),
            )
            .child(
                div()
                    .text_color(c.text_muted)
                    .child("Switch to the open window, or quit it before starting another."),
            )
            .child(
                button("quit", "OK", Variant::Primary, &self.theme).on_click(|_, _, cx| cx.quit()),
            )
    }
}

fn show_already_running() {
    gpui_platform::application().run(|cx: &mut App| {
        let theme = SeekTheme::default_dark();
        let bounds = Bounds::centered(None, size(px(420.0), px(200.0)), cx);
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
            |_, cx| cx.new(|_| AlreadyRunning { theme }),
        )
        .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
