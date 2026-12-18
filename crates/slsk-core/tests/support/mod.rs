// Each test file uses a different part of this module.
#![allow(dead_code)]

pub mod fake_server;

use std::time::Duration;

use slsk_config::paths::Paths;
use slsk_config::settings::Settings;
use slsk_core::api::{Command, ConnectionState, Event};
use slsk_core::{Client, EngineConfig, EventReceiver};
use tempfile::TempDir;
use tokio::time::timeout;

pub use fake_server::FakeServer;

pub const TIMEOUT: Duration = Duration::from_secs(5);
pub const RETRY_DELAY: Duration = Duration::from_millis(20);

pub struct TestClient {
    pub client: Client,
    pub events: EventReceiver,
    pub paths: Paths,
    _root: TempDir,
}

pub fn fast_config() -> EngineConfig {
    EngineConfig {
        reconnect_delays: vec![RETRY_DELAY],
        ..EngineConfig::default()
    }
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
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::under(root.path());
        paths.ensure_dirs().unwrap();
        let mut settings = Settings::default_for(&paths);
        settings.network.server_host = "127.0.0.1".into();
        settings.network.server_port = server_port;
        edit(&mut settings);
        settings.save(&paths).unwrap();

        let (client, events) = Client::start_with(paths.clone(), config);
        let mut test_client = Self {
            client,
            events,
            paths,
            _root: root,
        };
        let first = test_client.next_event().await;
        assert!(matches!(first, Event::SettingsChanged(_)), "{first:?}");
        test_client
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
        timeout(TIMEOUT, self.events.recv())
            .await
            .expect("no event arrived")
            .expect("the engine stopped")
    }

    /// Skips events until `matcher` accepts one.
    pub async fn expect_event<T>(&mut self, mut matcher: impl FnMut(&Event) -> Option<T>) -> T {
        let mut skipped = Vec::new();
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
    client.connect("me", "secret");
    server.accept_login("welcome").await;
    let state = client
        .expect_event(|event| match event {
            Event::Connection(state @ ConnectionState::LoggedIn { .. }) => Some(state.clone()),
            _ => None,
        })
        .await;
    assert!(matches!(state, ConnectionState::LoggedIn { .. }));
    (server, client)
}
