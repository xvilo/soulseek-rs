//! The menu-bar (macOS) or notification-area (Windows) icon of a seekd the
//! apps started in the background: what it's doing, and a way to quit it.
//! The icon needs the main thread's event loop, so seekd itself runs on a
//! second thread with its own async runtime.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use slsk_daemon::{Options, Status};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

const STATUS_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug)]
enum TrayEvent {
    Menu(MenuEvent),
    Status(Status),
    Stopped(ExitCode),
}

struct Items {
    status: MenuItem,
    open_app: Option<MenuItem>,
    quit: MenuItem,
}

pub fn run(options: Options) -> ExitCode {
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut event_loop = EventLoopBuilder::<TrayEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let proxy = event_loop.create_proxy();
    let menu_proxy = std::sync::Mutex::new(proxy.clone());
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        if let Ok(proxy) = menu_proxy.lock() {
            let _ = proxy.send_event(TrayEvent::Menu(event));
        }
    })));

    let (quit_sender, quit) = tokio::sync::oneshot::channel::<()>();
    let daemon = std::thread::Builder::new()
        .name("seekd".into())
        .spawn(move || run_daemon(options, quit, &proxy))
        .expect("failed to start the seekd thread");

    let app = std::env::current_exe()
        .ok()
        .and_then(|exe| desktop_app(&exe));
    let mut quit_sender = Some(quit_sender);
    let mut daemon = Some(daemon);
    let mut tray: Option<(TrayIcon, Items)> = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            // macOS wants the icon made once the event loop runs.
            Event::NewEvents(StartCause::Init) => match build_tray(app.is_some()) {
                Ok(built) => tray = Some(built),
                Err(err) => tracing::warn!("could not show the tray icon: {err}"),
            },
            Event::UserEvent(TrayEvent::Status(status)) => {
                if let Some((icon, items)) = &tray {
                    let text = status_text(&status);
                    items.status.set_text(&text);
                    let _ = icon.set_tooltip(Some(format!("Seek — {text}")));
                }
            }
            Event::UserEvent(TrayEvent::Menu(event)) => {
                let Some((_, items)) = &tray else { return };
                if event.id == items.quit.id() {
                    items.quit.set_enabled(false);
                    items.status.set_text("Stopping…");
                    if let Some(sender) = quit_sender.take() {
                        let _ = sender.send(());
                    }
                } else if items
                    .open_app
                    .as_ref()
                    .is_some_and(|item| event.id == item.id())
                    && let Some(app) = &app
                {
                    open_desktop_app(app);
                }
            }
            Event::UserEvent(TrayEvent::Stopped(code)) => {
                if let Some(daemon) = daemon.take() {
                    let _ = daemon.join();
                }
                tray = None;
                *control_flow = ControlFlow::ExitWithCode(i32::from(code != ExitCode::SUCCESS));
            }
            _ => {}
        }
    })
}

fn run_daemon(
    options: Options,
    quit: tokio::sync::oneshot::Receiver<()>,
    proxy: &EventLoopProxy<TrayEvent>,
) {
    let code = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime.block_on(async {
            let status_proxy = proxy.clone();
            let stop = async move {
                let _ = quit.await;
            };
            crate::serve(options, stop, move |running| {
                let hub = running.hub();
                tokio::spawn(async move {
                    let mut last = None;
                    loop {
                        let status = hub.status();
                        if last.as_ref() != Some(&status) {
                            last = Some(status.clone());
                            if status_proxy.send_event(TrayEvent::Status(status)).is_err() {
                                break;
                            }
                        }
                        tokio::time::sleep(STATUS_INTERVAL).await;
                    }
                });
            })
            .await
        }),
        Err(err) => {
            tracing::error!("seekd could not start its async runtime: {err}");
            ExitCode::FAILURE
        }
    };
    let _ = proxy.send_event(TrayEvent::Stopped(code));
}

fn build_tray(can_open_app: bool) -> Result<(TrayIcon, Items), String> {
    let status = MenuItem::new("Starting…", false, None);
    let open_app = can_open_app.then(|| MenuItem::new("Open Seek", true, None));
    let quit = MenuItem::new("Quit Seek", true, None);
    let menu = Menu::new();
    menu.append(&status).map_err(|err| err.to_string())?;
    menu.append(&PredefinedMenuItem::separator())
        .map_err(|err| err.to_string())?;
    if let Some(item) = &open_app {
        menu.append(item).map_err(|err| err.to_string())?;
    }
    menu.append(&quit).map_err(|err| err.to_string())?;
    let builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Seek");
    // macOS draws a template icon in the menu bar's own colour.
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon()?);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon()?);
    let icon = builder.build().map_err(|err| err.to_string())?;
    Ok((
        icon,
        Items {
            status,
            open_app,
            quit,
        },
    ))
}

fn status_text(status: &Status) -> String {
    let who = status.logged_in_as.as_ref().map_or_else(
        || "Not logged in".to_owned(),
        |name| format!("Logged in as {name}"),
    );
    match status.active_transfers {
        0 => who,
        1 => format!("{who} · 1 transfer"),
        n => format!("{who} · {n} transfers"),
    }
}

/// A ring with a handle, the shape of a magnifying glass. macOS draws it as
/// a template, in the menu bar's own colour.
fn icon() -> Result<Icon, String> {
    const SIZE: u32 = 44;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let center = 18.0_f32;
    for y in 0..SIZE {
        for x in 0..SIZE {
            #[allow(clippy::cast_precision_loss, reason = "the icon is 44 pixels wide")]
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let distance = ((fx - center).powi(2) + (fy - center).powi(2)).sqrt();
            let ring = (11.0..=15.5).contains(&distance);
            let on_handle_line = ((fx - fy).abs() / std::f32::consts::SQRT_2) <= 2.6;
            let handle =
                on_handle_line && (28.0..=40.0).contains(&fx) && (28.0..=40.0).contains(&fy);
            let alpha = if ring || handle { 255 } else { 0 };
            rgba.extend_from_slice(&[0xf2, 0xb3, 0x3d, alpha]);
        }
    }
    Icon::from_rgba(rgba, SIZE, SIZE).map_err(|err| err.to_string())
}

/// The desktop app that came with this seekd: on macOS the outermost `.app`
/// it sits in, since seekd has one of its own inside `Seek.app`, or
/// `slsk-gui` next to it.
fn desktop_app(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    #[cfg(target_os = "macos")]
    if let Some(bundle) = dir
        .ancestors()
        .filter(|at| at.extension().is_some_and(|ext| ext == "app"))
        .last()
    {
        return Some(bundle.to_path_buf());
    }
    let name = if cfg!(windows) {
        "slsk-gui.exe"
    } else {
        "slsk-gui"
    };
    Some(dir.join(name)).filter(|path| path.is_file())
}

fn open_desktop_app(app: &Path) {
    let started = if cfg!(target_os = "macos") && app.extension().is_some_and(|ext| ext == "app") {
        std::process::Command::new("open").arg(app).spawn()
    } else {
        std::process::Command::new(app).spawn()
    };
    if let Err(err) = started {
        tracing::warn!("could not open {}: {err}", app.display());
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_app_is_seek_not_the_helper_inside_it() {
        let seek = Some(PathBuf::from("/Applications/Seek.app"));
        for exe in [
            "/Applications/Seek.app/Contents/Helpers/Seek Helper.app/Contents/MacOS/seekd",
            "/Applications/Seek.app/Contents/MacOS/seekd",
        ] {
            assert_eq!(desktop_app(Path::new(exe)), seek);
        }
        assert_eq!(desktop_app(Path::new("/usr/local/bin/seekd")), None);
    }
}
