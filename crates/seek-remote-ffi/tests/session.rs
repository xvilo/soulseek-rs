//! Seek Remote's core against a real seekd logged in to a fake server, the
//! way the phone apps drive it.

mod support;

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clap::Parser;
use seek_remote::{Area, Connection, RemoteSession, SeekError, StateListener, parse_pairing_link};
use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::{EngineConfig, PortMappingMode};
use slsk_daemon::Options;
use slsk_proto::server::{FromServer, ToServer};
use support::fake_server::FakeServer;

const TOKEN: &str = "phone-token";

#[derive(Default)]
struct Heard(Mutex<Vec<Area>>);

impl StateListener for Heard {
    fn changed(&self, areas: Vec<Area>) {
        self.0.lock().unwrap().extend(areas);
    }
}

impl Heard {
    fn heard(&self, area: Area) -> bool {
        self.0.lock().unwrap().contains(&area)
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Polls `check` on the blocking pool until it holds.
async fn until(mut check: impl FnMut() -> bool + Send + 'static) {
    tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        while !check() {
            assert!(started.elapsed() < support::TIMEOUT, "timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_searches_and_chats_through_seekd() {
    let mut server = FakeServer::start().await;
    let root = tempfile::tempdir().unwrap();
    let paths = Paths::under(root.path());
    paths.ensure_dirs().unwrap();
    let mut settings = Settings::default_for(&paths);
    settings.network.server_host = "127.0.0.1".into();
    settings.network.server_port = server.port;
    settings.network.listen_port = free_port();
    settings.save(&paths).unwrap();
    let options = Options::try_parse_from([
        "seekd",
        "--data-dir",
        root.path().to_str().unwrap(),
        "--listen",
        "127.0.0.1:0",
        "--token",
        TOKEN,
        "--no-web",
        "--port-mapping",
        "false",
    ])
    .unwrap();
    let config = EngineConfig {
        listen_ip: Ipv4Addr::LOCALHOST,
        port_mapping: PortMappingMode::Disabled,
        port_checker: None,
        ..EngineConfig::default()
    };
    let daemon = slsk_daemon::start(&options, config).await.unwrap();
    let link = format!(
        "seek://pair?url=ws%3A%2F%2F{}%2Fapi%2Fws&token={TOKEN}&name=Test",
        daemon.addr
    );
    let pairing = parse_pairing_link(link).unwrap();
    assert_eq!(pairing.name.as_deref(), Some("Test"));

    let heard = Arc::new(Heard::default());
    let listener: Arc<dyn StateListener> = heard.clone();
    let session = tokio::task::spawn_blocking(move || {
        RemoteSession::connect(pairing.url, pairing.token, listener)
    })
    .await
    .unwrap()
    .unwrap();
    assert!(matches!(session.connection(), Connection::LoggedOut { .. }));

    session.log_in("me".into(), "pw".into());
    assert_eq!(server.accept_login("hello").await, "me");
    let logged_in = session.clone();
    until(move || matches!(logged_in.connection(), Connection::LoggedIn { .. })).await;
    assert!(heard.heard(Area::Connection));

    let id = session.search("air".into());
    let query = server
        .expect(|message| match message {
            ToServer::FileSearch { query, .. } => Some(query.clone()),
            _ => None,
        })
        .await;
    assert_eq!(query, "air");
    assert_eq!(session.searches()[0].id, id);
    assert_eq!(session.search_results(id), Vec::new());

    session.send_private_message("bob".into(), "hi".into());
    server
        .expect(|message| match message {
            ToServer::MessageUser { username, message } if username == "bob" => {
                Some(message.clone())
            }
            _ => None,
        })
        .await;
    server
        .send(FromServer::PrivateMessage {
            id: 1,
            timestamp: 0,
            username: "bob".into(),
            message: "hey".into(),
            is_new: true,
        })
        .await;
    let chats = session.clone();
    until(move || {
        chats
            .private_chats()
            .first()
            .is_some_and(|chat| chat.unread == 1)
    })
    .await;
    assert!(heard.heard(Area::PrivateChats));
    let lines = session.private_messages("bob".into());
    assert_eq!(lines.last().unwrap().text, "hey");
    assert_eq!(session.private_chats()[0].unread, 0);

    let limits = session.limits().unwrap();
    assert_eq!(limits.upload_slots, 3);

    session.disconnect();
    daemon.stop().await;
}

#[test]
fn a_wrong_address_or_link_is_an_error() {
    assert!(matches!(
        parse_pairing_link("https://example.com".into()),
        Err(SeekError::BadLink(_))
    ));
    let listener: Arc<dyn StateListener> = Arc::new(Heard::default());
    assert!(matches!(
        RemoteSession::connect(
            format!("ws://127.0.0.1:{}/api/ws", free_port()),
            "t".into(),
            listener
        ),
        Err(SeekError::Unreachable(_))
    ));
    assert_eq!(
        seek_remote::websocket_url_for("nas.local:2280".into()),
        "ws://nas.local:2280/api/ws"
    );
}
