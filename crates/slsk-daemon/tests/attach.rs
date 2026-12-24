mod support;

use std::net::Ipv4Addr;
use std::time::Duration;

use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::api::{Command, ConnectionState, Event, NoticeLevel, RoomSummary};
use slsk_core::remote::{
    LocalDaemon, PairingLink, RemoteError, SEARCH_IDS_PER_RANGE, ServerMessage, try_server,
};
use slsk_core::{Client, EngineConfig, EventReceiver, PortMappingMode};
use slsk_daemon::{Options, Running};
use slsk_proto::server::{FromServer, ToServer};
use support::TIMEOUT;
use support::fake_server::FakeServer;
use tempfile::TempDir;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const TOKEN: &str = "let-me-in";

struct Setup {
    server: FakeServer,
    daemon: Running,
    paths: Paths,
    _root: TempDir,
}

fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A daemon logged in to a fake server, with the account from its options.
async fn logged_in_daemon() -> Setup {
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
        "--username",
        "me",
        "--password",
        "pw",
        "--downloads-dir",
        root.path().join("dl").to_str().unwrap(),
        "--port-mapping",
        "false",
    ])
    .unwrap();
    let config = EngineConfig {
        reconnect_delays: vec![Duration::from_millis(20)],
        listen_ip: Ipv4Addr::LOCALHOST,
        port_mapping: PortMappingMode::Disabled,
        port_checker: None,
        ..EngineConfig::default()
    };
    let daemon = slsk_daemon::start(&options, config).await.unwrap();
    let username = server.accept_login("welcome").await;
    assert_eq!(username, "me");
    Setup {
        server,
        daemon,
        paths,
        _root: root,
    }
}

fn url(daemon: &Running) -> String {
    format!("ws://{}/api/ws", daemon.addr)
}

async fn attach(daemon: &Running, token: &str) -> Result<(Client, EventReceiver), RemoteError> {
    let url = url(daemon);
    let token = token.to_owned();
    tokio::task::spawn_blocking(move || slsk_remote::connect(&url, Some(&token)))
        .await
        .unwrap()
}

async fn expect_event<T>(
    events: &mut EventReceiver,
    mut matcher: impl FnMut(&Event) -> Option<T>,
) -> T {
    timeout(TIMEOUT, async {
        loop {
            let event = events.recv().await.expect("the event channel closed");
            if let Some(found) = matcher(&event) {
                return found;
            }
        }
    })
    .await
    .expect("the event did not arrive")
}

/// The events a front-end gets right after attaching.
async fn expect_attached(events: &mut EventReceiver) {
    let state = expect_event(events, |event| match event {
        Event::StateReplaced(state) => Some(state.clone()),
        _ => None,
    })
    .await;
    assert!(state.settings.is_some());
    let connection = expect_event(events, |event| match event {
        Event::Connection(connection) => Some(connection.clone()),
        _ => None,
    })
    .await;
    assert!(
        matches!(connection, ConnectionState::LoggedIn { ref username, .. } if username == "me"),
        "{connection:?}"
    );
}

#[tokio::test]
async fn two_front_ends_share_one_session() {
    let mut setup = logged_in_daemon().await;
    let (a, mut a_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    let (b, mut b_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    expect_attached(&mut a_events).await;
    expect_attached(&mut b_events).await;

    let a_search = a.search("air");
    let b_search = b.search("air");
    assert_ne!(
        a_search.0 / SEARCH_IDS_PER_RANGE,
        b_search.0 / SEARCH_IDS_PER_RANGE
    );
    assert_ne!(a_search.0 / SEARCH_IDS_PER_RANGE, 0);
    for _ in 0..2 {
        setup
            .server
            .expect(|message| match message {
                ToServer::FileSearch { query, .. } if query == "air" => Some(()),
                _ => None,
            })
            .await;
    }

    a.send(Command::RefreshRoomList);
    setup.server.expect_message(ToServer::GetRoomList).await;
    setup
        .server
        .send(FromServer::RoomList {
            public: vec![("lounge".into(), 4)],
            owned_private: Vec::new(),
            private: Vec::new(),
            operated_private: Vec::new(),
        })
        .await;
    let lounge = vec![RoomSummary {
        name: "lounge".into(),
        user_count: 4,
        private: false,
    }];
    for events in [&mut a_events, &mut b_events] {
        let rooms = expect_event(events, |event| match event {
            Event::RoomList(rooms) => Some(rooms.clone()),
            _ => None,
        })
        .await;
        assert_eq!(rooms, lounge);
    }

    // A front-end attaching later starts from the shared state.
    let (_c, mut c_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    let state = expect_event(&mut c_events, |event| match event {
        Event::StateReplaced(state) => Some(state.clone()),
        _ => None,
    })
    .await;
    assert_eq!(state.room_list, lounge);
    assert_eq!(
        state.settings.unwrap().downloads.folder,
        setup.paths.data_dir.parent().unwrap().join("dl")
    );

    // Quitting a front-end leaves the daemon running for the others.
    assert!(a.shutdown(TIMEOUT));
    b.send(Command::RefreshRoomList);
    setup.server.expect_message(ToServer::GetRoomList).await;

    setup.daemon.stop().await;
    let lost = expect_event(&mut b_events, |event| match event {
        Event::Connection(ConnectionState::Disconnected { reason }) => reason.clone(),
        _ => None,
    })
    .await;
    assert!(lost.contains("seekd"), "{lost}");
    assert_eq!(LocalDaemon::read(&setup.paths), None);
}

async fn auth_status(daemon: &Running, token: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(daemon.addr).await.unwrap();
    let request = format!(
        "GET /api/auth HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response.lines().next().unwrap().to_owned()
}

#[tokio::test]
async fn a_wrong_token_is_refused() {
    let setup = logged_in_daemon().await;
    assert!(matches!(
        attach(&setup.daemon, "guess").await,
        Err(RemoteError::Unauthorized)
    ));
    assert_eq!(
        auth_status(&setup.daemon, "guess").await,
        "HTTP/1.1 401 Unauthorized"
    );
    assert_eq!(
        auth_status(&setup.daemon, TOKEN).await,
        "HTTP/1.1 204 No Content"
    );
    setup.daemon.stop().await;
}

#[tokio::test]
async fn a_server_is_tried_without_staying_attached() {
    let setup = logged_in_daemon().await;
    let try_with = |token: &str| {
        let link = PairingLink {
            url: url(&setup.daemon),
            token: token.into(),
            name: None,
        };
        tokio::task::spawn_blocking(move || try_server(&link))
    };
    assert!(try_with(TOKEN).await.unwrap().is_ok());
    assert!(matches!(
        try_with("wrong").await.unwrap(),
        Err(RemoteError::Unauthorized)
    ));
    let (_client, mut events) = attach(&setup.daemon, TOKEN).await.unwrap();
    expect_attached(&mut events).await;
}

#[tokio::test]
async fn local_front_ends_find_the_daemon() {
    let setup = logged_in_daemon().await;
    let local = LocalDaemon::read(&setup.paths).unwrap();
    assert_eq!(local.url, url(&setup.daemon));
    assert_eq!(local.token, TOKEN);
    setup.daemon.stop().await;
}

async fn raw_socket(
    daemon: &Running,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let mut request = url(daemon).into_client_request().unwrap();
    request.headers_mut().insert(
        "sec-websocket-protocol",
        format!("seek.v1, seek.token.{TOKEN}").parse().unwrap(),
    );
    let (socket, response) = tokio_tungstenite::connect_async(request).await.unwrap();
    assert_eq!(response.headers()["sec-websocket-protocol"], "seek.v1");
    socket
}

async fn next_message(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> ServerMessage {
    loop {
        let message = timeout(TIMEOUT, socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

#[tokio::test]
async fn front_ends_cannot_stop_the_daemon_or_borrow_search_ids() {
    let mut setup = logged_in_daemon().await;
    let mut socket = raw_socket(&setup.daemon).await;
    let ServerMessage::Hello { search_range, .. } = next_message(&mut socket).await else {
        panic!("no hello first");
    };

    for command in [
        r#"{"type":"Command","data":{"type":"Shutdown"}}"#.to_owned(),
        format!(
            r#"{{"type":"Command","data":{{"type":"Search","data":{{"id":{},"query":"x"}}}}}}"#,
            (search_range + 1) * SEARCH_IDS_PER_RANGE
        ),
        "not json".to_owned(),
    ] {
        socket.send(Message::Text(command.into())).await.unwrap();
        // Engine events such as the share scan can arrive before the reply.
        let reply = loop {
            match next_message(&mut socket).await {
                ServerMessage::Event(Event::Notice { level, text }) => break (level, text),
                ServerMessage::Event(_) => {}
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(reply.0, NoticeLevel::Warning, "{}", reply.1);
    }
    setup
        .server
        .assert_not_sent_within(Duration::from_millis(200), |message| {
            matches!(message, ToServer::FileSearch { .. })
        })
        .await;

    // The daemon still answers.
    socket
        .send(Message::Text(
            r#"{"type":"Command","data":{"type":"RefreshRoomList"}}"#.into(),
        ))
        .await
        .unwrap();
    setup.server.expect_message(ToServer::GetRoomList).await;
    setup.daemon.stop().await;
}

#[tokio::test]
async fn a_browse_asked_for_again_after_reconnecting_gets_its_outcome() {
    let mut setup = logged_in_daemon().await;
    let browse = r#"{"type":"Command","data":{"type":"BrowseUser","data":"bob"}}"#;
    let mut first = raw_socket(&setup.daemon).await;
    next_message(&mut first).await;
    first.send(Message::Text(browse.into())).await.unwrap();
    let (token, _) = setup.server.expect_connect_to_peer("bob").await;
    drop(first);

    let mut second = raw_socket(&setup.daemon).await;
    next_message(&mut second).await;
    second.send(Message::Text(browse.into())).await.unwrap();
    setup
        .server
        .assert_not_sent_within(Duration::from_millis(200), |message| {
            matches!(message, ToServer::ConnectToPeer { username, .. } if username == "bob")
        })
        .await;
    setup.server.answer_peer_address("bob", 0).await;
    setup
        .server
        .send(FromServer::CantConnectToPeer { token })
        .await;

    let outcome = loop {
        if let ServerMessage::Event(Event::BrowseFailed { username, reason }) =
            next_message(&mut second).await
        {
            break (username, reason);
        }
    };
    assert_eq!(outcome.0, "bob");
    assert!(outcome.1.starts_with("Neither of you"), "{}", outcome.1);
    setup.daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_hears_that_seekd_stopped_rather_than_lost_it() {
    let setup = logged_in_daemon().await;
    let (client, mut events) = attach(&setup.daemon, TOKEN).await.unwrap();
    expect_attached(&mut events).await;
    setup.daemon.stop().await;
    expect_event(&mut events, |event| {
        slsk_core::remote::daemon_stopped(event).then_some(())
    })
    .await;
    tokio::task::spawn_blocking(move || client.shutdown(Duration::from_secs(5)))
        .await
        .unwrap();
}
