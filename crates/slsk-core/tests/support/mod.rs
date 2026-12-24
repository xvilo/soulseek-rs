// Each test file uses a different part of this module.
#![allow(dead_code, unused_imports)]

pub mod fake_peer;
pub mod fake_port_checker;
pub mod fake_server;

use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::time::Duration;

use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::api::{Command, ConnectionState, Event, PortStatus};
use slsk_core::{Client, EngineConfig, EventReceiver, PortMappingMode};
use tempfile::TempDir;
use tokio::time::timeout;

pub use fake_peer::{FakePeer, PeerStream};
pub use fake_port_checker::FakePortChecker;
pub use fake_server::FakeServer;

pub const TIMEOUT: Duration = Duration::from_secs(5);
pub const RETRY_DELAY: Duration = Duration::from_millis(20);

pub struct TestClient {
    pub client: Client,
    pub events: EventReceiver,
    pub paths: Paths,
    /// The port our engine accepts peer connections on.
    pub listen_port: u16,
    /// The share counts from the scan the engine runs at startup.
    pub initial_shares: (u32, u32),
    /// The first port status the engine reported.
    pub initial_port: PortStatus,
    root: TempDir,
    /// Events that arrived while startup waited for the port and share
    /// events. The share scan runs in the background, so a reloaded
    /// download can be reported before it finishes.
    backlog: VecDeque<Event>,
}

/// Short timings, a loopback-only listener and no router traffic.
pub fn fast_config() -> EngineConfig {
    EngineConfig {
        reconnect_delays: vec![RETRY_DELAY],
        listen_ip: Ipv4Addr::LOCALHOST,
        port_mapping: PortMappingMode::Disabled,
        port_checker: None,
        peer_connect_timeout: Duration::from_secs(2),
        peer_idle_timeout: Duration::from_secs(5),
        peer_request_timeout: Duration::from_secs(2),
        file_handshake_timeout: Duration::from_secs(2),
        transfer_retry_delay: Duration::from_millis(50),
        transfer_save_delay: Duration::from_millis(20),
        ..EngineConfig::default()
    }
}

/// A port nothing listens on right now. Another process could take it
/// before the engine binds it, but on a test machine that is rare.
pub fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

impl TestClient {
    pub async fn start(server: &FakeServer) -> Self {
        Self::start_with(server, |_| {}).await
    }

    /// Writes a settings file pointing at `server`, after `edit` has
    /// changed it, and starts an engine on it.
    pub async fn start_with(server: &FakeServer, edit: impl FnOnce(&mut Settings)) -> Self {
        Self::start_configured(server.port, edit, fast_config()).await
    }

    pub async fn start_configured(
        server_port: u16,
        edit: impl FnOnce(&mut Settings),
        config: EngineConfig,
    ) -> Self {
        Self::start_in(tempfile::tempdir().unwrap(), server_port, edit, config).await
    }

    /// Starts an engine on the app folders under `root`, which may hold
    /// what an earlier engine left there.
    pub async fn start_in(
        root: TempDir,
        server_port: u16,
        edit: impl FnOnce(&mut Settings),
        config: EngineConfig,
    ) -> Self {
        let mut client = Self::start_unscanned(root, server_port, edit, config).await;
        client.initial_shares = client
            .expect_event_keeping_others(|event| match event {
                Event::SharesScanned { folders, files } => Some((*folders, *files)),
                _ => None,
            })
            .await;
        client
    }

    /// Starts an engine and returns once it listens, likely before the
    /// share scan it starts with has finished.
    pub async fn start_unscanned(
        root: TempDir,
        server_port: u16,
        edit: impl FnOnce(&mut Settings),
        config: EngineConfig,
    ) -> Self {
        let paths = Paths::under(root.path());
        paths.ensure_dirs().unwrap();
        let mut settings = Settings::default_for(&paths);
        settings.downloads.folder = root.path().join("downloads");
        settings.downloads.incomplete_folder = root.path().join("incomplete");
        settings.network.server_host = "127.0.0.1".into();
        settings.network.server_port = server_port;
        settings.network.listen_port = free_port();
        edit(&mut settings);
        settings.save(&paths).unwrap();
        let listen_port = settings.network.listen_port;

        let (client, events) = slsk_core::start_engine_with(paths.clone(), config);
        let mut test_client = Self {
            client,
            events,
            paths,
            listen_port,
            initial_shares: (0, 0),
            initial_port: PortStatus::Unknown,
            root,
            backlog: VecDeque::new(),
        };
        let first = test_client.next_event().await;
        assert!(matches!(first, Event::SettingsChanged(_)), "{first:?}");
        test_client.initial_port = test_client
            .expect_event_keeping_others(|event| match event {
                Event::Port(status) => Some(status.clone()),
                _ => None,
            })
            .await;
        test_client
    }

    /// Stops the engine and waits until it has finished, returning the
    /// folder its files are in.
    pub async fn stop(self) -> TempDir {
        let Self {
            client,
            mut events,
            root,
            ..
        } = self;
        drop(client);
        timeout(TIMEOUT, async { while events.recv().await.is_some() {} })
            .await
            .expect("the engine did not stop");
        root
    }

    pub fn downloads_folder(&self) -> std::path::PathBuf {
        self.root.path().join("downloads")
    }

    pub fn incomplete_folder(&self) -> std::path::PathBuf {
        self.root.path().join("incomplete")
    }

    pub async fn expect_shares_scanned(&mut self) -> (u32, u32) {
        self.expect_event(|event| match event {
            Event::SharesScanned { folders, files } => Some((*folders, *files)),
            _ => None,
        })
        .await
    }

    pub fn send(&self, command: Command) {
        self.client.send(command);
    }

    pub fn connect(&self, username: &str, password: &str) {
        self.send(Command::Connect {
            username: username.into(),
            password: password.into(),
        });
    }

    pub async fn next_event(&mut self) -> Event {
        if let Some(event) = self.backlog.pop_front() {
            return event;
        }
        timeout(TIMEOUT, self.events.recv())
            .await
            .expect("no event arrived")
            .expect("the engine stopped")
    }

    /// Skips events until `matcher` accepts one.
    pub async fn expect_event<T>(&mut self, mut matcher: impl FnMut(&Event) -> Option<T>) -> T {
        let mut skipped = Vec::new();
        while let Some(event) = self.backlog.pop_front() {
            if let Some(found) = matcher(&event) {
                return found;
            }
            skipped.push(event);
        }
        loop {
            let event = timeout(TIMEOUT, self.events.recv())
                .await
                .unwrap_or_else(|_| panic!("expected event never came; got {skipped:?}"))
                .expect("the engine stopped");
            if let Some(found) = matcher(&event) {
                return found;
            }
            skipped.push(event);
        }
    }

    async fn expect_event_keeping_others<T>(
        &mut self,
        mut matcher: impl FnMut(&Event) -> Option<T>,
    ) -> T {
        loop {
            let event = timeout(TIMEOUT, self.events.recv())
                .await
                .expect("expected startup event never came")
                .expect("the engine stopped");
            if let Some(found) = matcher(&event) {
                return found;
            }
            self.backlog.push_back(event);
        }
    }

    pub async fn expect_connection(&mut self) -> ConnectionState {
        self.expect_event(|event| match event {
            Event::Connection(state) => Some(state.clone()),
            _ => None,
        })
        .await
    }
}

/// A fake server and a client logged in to it as `me`.
pub async fn logged_in(edit: impl FnOnce(&mut Settings)) -> (FakeServer, TestClient) {
    let mut server = FakeServer::start().await;
    let mut client = TestClient::start_with(&server, edit).await;
    log_in(&mut server, &mut client).await;
    (server, client)
}

/// Logs `client` in to `server` as `me` and waits until it says so.
pub async fn log_in(server: &mut FakeServer, client: &mut TestClient) {
    client.connect("me", "secret");
    server.accept_login("welcome").await;
    let state = client
        .expect_event(|event| match event {
            Event::Connection(state @ ConnectionState::LoggedIn { .. }) => Some(state.clone()),
            _ => None,
        })
        .await;
    assert!(matches!(state, ConnectionState::LoggedIn { .. }));
}

/// A folder named `Music` to share, holding
/// `Album\ambient one.mp3`, `Album\other.flac` and `Loose\ambient two.mp3`.
pub fn music_share() -> (TempDir, std::path::PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let music = root.path().join("Music");
    for (folder, file) in [
        ("Album", "ambient one.mp3"),
        ("Album", "other.flac"),
        ("Loose", "ambient two.mp3"),
    ] {
        std::fs::create_dir_all(music.join(folder)).unwrap();
        std::fs::write(music.join(folder).join(file), b"not really audio").unwrap();
    }
    (root, music)
}
