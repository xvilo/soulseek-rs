use std::process::ExitCode;

use clap::Parser;
use slsk_core::EngineConfig;
use slsk_daemon::options::{DaemonCommand, LogFormat, Options};
use tracing_subscriber::EnvFilter;

#[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
mod tray;

fn main() -> ExitCode {
    let options = Options::parse();
    match &options.command {
        Some(DaemonCommand::Pair { name }) => return print_pairing(&options, name.clone()),
        Some(DaemonCommand::Stop) => return stop_running(&options),
        None => {}
    }
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    match options.log_format {
        LogFormat::Text => tracing_subscriber::fmt().with_env_filter(filter).init(),
        LogFormat::Json => tracing_subscriber::fmt()
            .json()
            .with_env_filter(filter)
            .init(),
    }
    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
    if options.tray {
        return tray::run(options);
    }
    if options.tray {
        tracing::info!("this seekd has no tray icon; stop it with `seekd stop`");
    }
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("seekd could not start its async runtime: {err}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(serve(options, std::future::pending(), |_| {}))
}

/// Runs seekd until `stop` resolves or the engine stops. `started` sees it
/// once it listens.
pub(crate) async fn serve(
    options: Options,
    stop: impl std::future::Future<Output = ()>,
    started: impl FnOnce(&slsk_daemon::Running),
) -> ExitCode {
    let running = match slsk_daemon::start(&options, EngineConfig::default()).await {
        Ok(running) => running,
        Err(err) => {
            tracing::error!("{err}");
            return ExitCode::FAILURE;
        }
    };
    if options.token.is_none() && options.token_file.is_none() && !running.daemon_file_written {
        // The made-up token is held nowhere else, so nothing could attach.
        // Logging it instead would put it wherever the logs go.
        tracing::error!(
            "seekd made up a token but could not write it to {}; set SEEK_TOKEN or SEEK_TOKEN_FILE",
            running.daemon_file().display()
        );
        running.stop().await;
        return ExitCode::FAILURE;
    } else if options.token.is_none() && options.token_file.is_none() {
        tracing::info!(
            "no token was set, so seekd made one up and wrote it to {}",
            running.daemon_file().display()
        );
    }
    started(&running);
    let stop = async move {
        tokio::select! {
            () = stop => {}
            () = stop_signal() => {}
        }
    };
    match running.wait(stop).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("{err}");
            ExitCode::FAILURE
        }
    }
}

fn stop_running(options: &Options) -> ExitCode {
    let paths = match slsk_daemon::paths_for(options) {
        Ok(paths) => paths,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    // daemon.json outlives a seekd that crashed, and its pid may belong to
    // another process by now; only a held lock means seekd still runs.
    let running = matches!(
        slsk_config::instance::InstanceLock::acquire(&paths),
        Err(slsk_config::instance::LockError::AlreadyRunning)
    );
    let daemon = slsk_core::remote::LocalDaemon::read(&paths).filter(|_| running);
    let Some(daemon) = daemon else {
        if !running {
            slsk_core::remote::LocalDaemon::remove(&paths);
        }
        eprintln!("No seekd runs with {}.", paths.data_dir.display());
        return ExitCode::FAILURE;
    };
    #[cfg(unix)]
    let stopped = std::process::Command::new("kill")
        .args(["-TERM", &daemon.pid.to_string()])
        .status()
        .is_ok_and(|status| status.success());
    #[cfg(not(unix))]
    let stopped = {
        eprintln!(
            "Quit seekd from its icon in the notification area, or end process {}.",
            daemon.pid
        );
        false
    };
    if stopped {
        println!("Asked seekd (process {}) to stop.", daemon.pid);
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn print_pairing(options: &Options, name: Option<String>) -> ExitCode {
    let link = match slsk_daemon::pairing_link(options, name) {
        Ok(link) => link,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let text = link.to_link();
    if let Some(qr) = slsk_daemon::pairing::qr_text(&text) {
        println!("{qr}");
    }
    println!("{text}");
    if is_loopback_url(&link.url) {
        eprintln!(
            "\n{} only works on this machine. Set --public-url (SEEK_PUBLIC_URL) to the address other devices reach seekd at.",
            link.url
        );
    }
    eprintln!("\nAnyone with this link can control Seek; share it like a password.");
    ExitCode::SUCCESS
}

fn is_loopback_url(url: &str) -> bool {
    let host = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split(['/', ':'])
        .next()
        .unwrap_or_default();
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Ctrl-C, or SIGTERM, which is how Docker and Kubernetes stop a container.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("failed to listen for SIGTERM");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
