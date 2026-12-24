//! Starts Seek in the terminal: takes the single-instance lock and starts the
//! engine (or attaches to `seekd`, see `slsk_core::remote::start_or_attach`),
//! and runs the draw/input loop until the user quits.

use std::io::{self, Write, stdout};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crossterm::event::{
    self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture,
    Event as TermEvent,
};
use crossterm::execute;
use ratatui::DefaultTerminal;
use slsk_config::credentials::{CredentialStore, KeychainStore, MemoryStore};
use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_config::theme::ThemeLibrary;
use slsk_config::watch::watch_themes;
use slsk_core::EventReceiver;
use slsk_core::api::NoticeLevel;
use slsk_core::remote::{AttachError, Launch, Launched, Session, find_seekd, launch, try_server};
use slsk_tui::alerts::DesktopEscape;
use slsk_tui::app::{App, ServerFiles};
use slsk_tui::theme::ColorMode;
use slsk_tui::{platform, ui};
use slsk_update::asset::Variant;
use slsk_update::{Outcome, Updater};

/// How long to wait for input before checking the engine again. Short
/// enough that incoming chat and progress feel live.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// Redraw at least this often so toasts expire and the clock moves on.
const IDLE_REDRAW: Duration = Duration::from_millis(500);

/// Long enough for the engine to save the download queue and release the
/// router port mapping, short enough that quitting never feels stuck.
const ENGINE_STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

fn main() -> ExitCode {
    // Read now: once an update has replaced the program, Linux no longer
    // says where it is.
    let exe = std::env::current_exe();
    if std::env::args().any(|arg| arg == "--check-update") {
        return check_update_now();
    }
    let choice = match Launch::from_args(std::env::args().skip(1), std::env::var("SEEK_TOKEN").ok())
    {
        Ok(choice) => choice,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let Some(paths) = Paths::platform() else {
        eprintln!("Seek could not find your home folder.");
        return ExitCode::FAILURE;
    };
    if let Err(err) = paths.ensure_dirs() {
        eprintln!("Seek could not create its folders: {err}");
        return ExitCode::FAILURE;
    }
    let Launched {
        session,
        notice: launch_notice,
        server,
        unreachable,
    } = match launch(&paths, choice, &KeychainStore, find_seekd().as_deref()) {
        Ok(launched) => launched,
        Err(AttachError::AlreadyRunning) => {
            eprintln!("Seek is already running. Switch to the open window, or quit it first.");
            return ExitCode::FAILURE;
        }
        Err(err) => {
            eprintln!("Seek could not start: {err}");
            return ExitCode::FAILURE;
        }
    };
    let paths_are_elsewhere = session.paths_are_elsewhere();
    let found_locally = session.found_locally;
    let Session {
        client,
        events,
        lock,
        remote,
        ..
    } = session;
    // Attached to a daemon elsewhere, the password belongs to that machine.
    let credentials: Arc<dyn CredentialStore> = if paths_are_elsewhere {
        Arc::new(MemoryStore::default())
    } else {
        Arc::new(KeychainStore)
    };

    let updates = check_for_update(&paths);
    let themes_dir = paths.themes_dir();
    let (themes, theme_errors) = ThemeLibrary::load(&themes_dir);
    let color_mode = ColorMode::detect(std::env::var("COLORTERM").ok().as_deref());
    let utc_offset = *chrono::Local::now().offset();
    let mut app = App::new(client.clone(), credentials, themes, color_mode, utc_offset);
    if paths_are_elsewhere {
        app.hide_local_settings();
    }
    if found_locally {
        app.quit_with_daemon();
    }
    app.enable_servers(
        ServerFiles {
            paths: paths.clone(),
            tokens: Arc::new(KeychainStore),
        },
        server
            .map(|server| server.url)
            .or(remote.filter(|_| paths_are_elsewhere)),
    );
    if let Some(server) = unreachable {
        app.set_unreachable(&server.name);
    }
    if let Some(notice) = launch_notice {
        app.notify(NoticeLevel::Warning, &notice);
    }
    for error in theme_errors {
        app.notify(NoticeLevel::Warning, &error.to_string());
    }

    let (theme_sender, theme_changes) = mpsc::channel();
    let _watcher = match watch_themes(&themes_dir, move || {
        let _ = theme_sender.send(());
    }) {
        Ok(watcher) => Some(watcher),
        Err(err) => {
            app.notify(
                NoticeLevel::Warning,
                &format!("Theme files won't reload while Seek runs: {err}"),
            );
            None
        }
    };

    let mut terminal = ratatui::init();
    let _ = execute!(stdout(), EnableMouseCapture, EnableFocusChange);
    app.set_desktop_escape(DesktopEscape::for_term(
        &std::env::var("TERM").unwrap_or_default(),
    ));
    release_mouse_on_panic();
    let result = run(
        &mut terminal,
        &mut app,
        events,
        &theme_changes,
        &updates,
        &themes_dir,
        paths_are_elsewhere,
    );
    let _ = execute!(stdout(), DisableMouseCapture, DisableFocusChange);
    ratatui::restore();
    if !client.shutdown(ENGINE_STOP_TIMEOUT) {
        eprintln!("Seek quit before it finished saving the download queue.");
    }
    drop(lock);

    if app.daemon_stopped() {
        println!("Seek was quit from its icon in the menu bar.");
    }
    match result {
        Ok(()) => match app.take_relaunch() {
            Some(args) => relaunch(exe, &args),
            None => ExitCode::SUCCESS,
        },
        Err(err) => {
            eprintln!("Seek stopped because of a terminal error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Starts Seek again in this terminal with `args`, after the user switched
/// servers.
fn relaunch(exe: io::Result<PathBuf>, args: &[String]) -> ExitCode {
    let exe = match exe {
        Ok(exe) => exe,
        Err(err) => {
            eprintln!("Seek could not start again: {err}");
            return ExitCode::FAILURE;
        }
    };
    let mut command = std::process::Command::new(exe);
    command.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = command.exec();
        eprintln!("Seek could not start again: {err}");
        ExitCode::FAILURE
    }
    #[cfg(not(unix))]
    match command.status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("Seek could not start again: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Runs in the background, so a slow or missing network never holds up
/// the app. The receiver stays empty when there is nothing worth saying.
fn check_for_update(paths: &Paths) -> Receiver<(NoticeLevel, String)> {
    let (sender, receiver) = mpsc::channel();
    if !Settings::load(paths).settings.updates.check_on_start {
        return receiver;
    }
    if let Some(updater) = Updater::for_running_app(Variant::Tui) {
        std::thread::spawn(move || {
            let notice = match updater.run() {
                Ok(outcome) => outcome.notice().map(|text| (NoticeLevel::Info, text)),
                Err(error) if error.is_quiet() => None,
                Err(error) => Some((NoticeLevel::Warning, error.to_string())),
            };
            if let Some(notice) = notice {
                let _ = sender.send(notice);
            }
        });
    }
    receiver
}

/// `slsk-tui --check-update` checks and installs without starting the app,
/// so the updater can be tried from a shell.
fn check_update_now() -> ExitCode {
    let Some(updater) = Updater::for_running_app(Variant::Tui) else {
        println!("This build of Seek doesn't update itself.");
        return ExitCode::SUCCESS;
    };
    match updater.run() {
        Ok(Outcome::UpToDate) => {
            println!("Seek is up to date.");
            ExitCode::SUCCESS
        }
        Ok(outcome) => {
            println!("{}", outcome.notice().unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// `ratatui::init` restores the screen on a panic but doesn't know about
/// mouse capture or focus reports, which would leave the shell printing
/// them.
fn release_mouse_on_panic() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(stdout(), DisableMouseCapture, DisableFocusChange);
        previous(info);
    }));
}

fn run(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    mut events: EventReceiver,
    theme_changes: &Receiver<()>,
    updates: &Receiver<(NoticeLevel, String)>,
    themes_dir: &std::path::Path,
    remote: bool,
) -> io::Result<()> {
    let mut last_draw: Option<Instant> = None;
    let mut engine_stopped = false;
    let (tried, answers) = mpsc::channel();
    loop {
        let mut changed = false;
        while let Ok(event) = events.try_recv() {
            app.handle_event(&event);
            changed = true;
        }
        if !engine_stopped && events.is_closed() && events.is_empty() {
            engine_stopped = true;
            app.notify(
                NoticeLevel::Error,
                "The engine stopped. Restart Seek to reconnect.",
            );
            changed = true;
        }
        if theme_changes.try_recv().is_ok() {
            while theme_changes.try_recv().is_ok() {}
            let (themes, errors) = ThemeLibrary::load(themes_dir);
            app.set_themes(themes);
            for error in errors {
                app.notify(NoticeLevel::Warning, &error.to_string());
            }
            changed = true;
        }
        if let Some(link) = app.take_connect_request() {
            let tried = tried.clone();
            std::thread::spawn(move || {
                let answer = try_server(&link).map_err(|err| err.to_string());
                let _ = tried.send((link, answer));
            });
        }
        if let Ok((link, answer)) = answers.try_recv() {
            app.connect_tried(&link, answer);
            changed = true;
        }
        if let Ok((level, text)) = updates.try_recv() {
            app.notify(level, &text);
            changed = true;
        }
        for folder in app.take_open_folder_requests() {
            if remote {
                app.notify(
                    NoticeLevel::Info,
                    &format!("{} is on the machine seekd runs on.", folder.display()),
                );
            } else if let Err(err) = platform::open_folder(&folder) {
                app.notify(
                    NoticeLevel::Error,
                    &format!("Could not open {}: {err}", folder.display()),
                );
            }
            changed = true;
        }

        let now = Instant::now();
        app.tick(now);
        if changed || last_draw.is_none_or(|drawn| now.duration_since(drawn) >= IDLE_REDRAW) {
            terminal.draw(|frame| ui::draw(frame, app))?;
            last_draw = Some(now);
        }
        let output = app.take_terminal_output();
        if !output.is_empty() {
            let backend = terminal.backend_mut();
            for text in output {
                backend.write_all(text.as_bytes())?;
            }
            backend.flush()?;
        }
        if app.should_quit() {
            return Ok(());
        }

        if event::poll(POLL_INTERVAL)? {
            loop {
                match event::read()? {
                    TermEvent::Key(key) => app.handle_key(key),
                    TermEvent::Mouse(mouse) => app.handle_mouse(mouse),
                    TermEvent::FocusGained => app.set_focused(true),
                    TermEvent::FocusLost => app.set_focused(false),
                    _ => {}
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
            last_draw = None;
        }
    }
}
