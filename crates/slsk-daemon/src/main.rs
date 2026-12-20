use std::process::ExitCode;

use clap::Parser;
use slsk_core::EngineConfig;
use slsk_daemon::options::{DaemonCommand, LogFormat, Options};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let options = Options::parse();
    if let Some(DaemonCommand::Pair { name }) = &options.command {
        return print_pairing(&options, name.clone());
    }
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    match options.log_format {
        LogFormat::Text => tracing_subscriber::fmt().with_env_filter(filter).init(),
        LogFormat::Json => tracing_subscriber::fmt()
            .json()
            .with_env_filter(filter)
            .init(),
    }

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
    match running.wait(stop_signal()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("{err}");
            ExitCode::FAILURE
        }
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
