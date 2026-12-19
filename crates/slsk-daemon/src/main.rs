use std::process::ExitCode;

use clap::Parser;
use slsk_core::EngineConfig;
use slsk_daemon::options::{LogFormat, Options};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let options = Options::parse();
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
        // Nowhere else holds it, and without it nothing can attach.
        tracing::warn!("no token was set, so seekd made one up: {}", running.token);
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
