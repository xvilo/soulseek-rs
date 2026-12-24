//! Starting the engine on its own thread, behind the [`Client`] handle the
//! front-ends hold.

use slsk_config::paths::Paths;
use slsk_model::client::{Client, EventReceiver};
use tokio::sync::mpsc;

use crate::engine::EngineConfig;

/// # Panics
/// If the OS refuses to start a thread or an async runtime.
#[must_use]
pub fn start_engine(paths: Paths) -> (Client, EventReceiver) {
    start_engine_with(paths, EngineConfig::default())
}

/// Like [`start_engine`], with engine timings other than the defaults.
/// Tests use it to shorten the reconnect delays.
///
/// # Panics
/// If the OS refuses to start a thread or an async runtime.
#[doc(hidden)]
#[must_use]
pub fn start_engine_with(paths: Paths, config: EngineConfig) -> (Client, EventReceiver) {
    let (command_tx, command_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let (stopped_tx, stopped_rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("slsk-engine".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("failed to start the async runtime");
            runtime.block_on(crate::engine::run(paths, config, command_rx, event_tx));
            // Dropping the runtime waits for blocking work such as a
            // share scan, which can take minutes and has nothing left
            // to save, so the engine counts as stopped before that.
            let _ = stopped_tx.send(());
        })
        .expect("failed to start the engine thread");
    let client = Client::from_sender(command_tx);
    client.set_stopped(stopped_rx);
    (client, event_rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use slsk_model::api::{Command, Event};

    #[test]
    fn started_engine_reports_settings_first() {
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::under(root.path());
        let config = EngineConfig {
            listen_ip: std::net::Ipv4Addr::LOCALHOST,
            port_mapping: crate::PortMappingMode::Disabled,
            port_checker: None,
            ..EngineConfig::default()
        };
        let (client, mut events) = crate::start_engine_with(paths, config);
        let first = events.blocking_recv().unwrap();
        assert!(matches!(first, Event::SettingsChanged(_)));
        client.send(Command::Disconnect);
    }
}
