mod support;

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::api::{
    Command, ConnectionState, Event, FileAttributes, NoticeLevel, RemoteFile, RoomSummary,
};
use slsk_core::remote::{
    LocalDaemon, PairingLink, RemoteError, SEARCH_IDS_PER_RANGE, ServerMessage, try_server,
};
use slsk_core::state::AppState;
use slsk_core::{Client, EngineConfig, EventReceiver, PortMappingMode};
use slsk_daemon::{Options, Running};
use slsk_proto::peer::PeerMessage;
use slsk_proto::server::{FromServer, ToServer};
use slsk_proto::types::{ConnectionType, FileEntry};
use support::TIMEOUT;
use support::fake_peer::PeerStream;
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
    listen_port: u16,
    root: TempDir,
}

fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

const ACCOUNT: [&str; 4] = ["--username", "me", "--password", "pw"];

/// Starts seekd on the data folder `root`, whose settings name the fake server.
async fn start_daemon(root: &Path, listen: &str, token: &str, extra: &[&str]) -> Running {
    let downloads = root.join("dl");
    let mut args = vec![
        "seekd",
        "--data-dir",
        root.to_str().unwrap(),
        "--listen",
        listen,
        "--token",
        token,
        "--downloads-dir",
        downloads.to_str().unwrap(),
        "--port-mapping",
        "false",
    ];
    args.extend_from_slice(extra);
    let options = Options::try_parse_from(args).unwrap();
    let config = EngineConfig {
        reconnect_delays: vec![Duration::from_millis(20)],
        listen_ip: Ipv4Addr::LOCALHOST,
        port_mapping: PortMappingMode::Disabled,
        port_checker: None,
        ..EngineConfig::default()
    };
    slsk_daemon::start(&options, config).await.unwrap()
}

/// A daemon that knows where the fake server is. It logs in by itself only
/// when `extra` has an account.
async fn daemon_with(extra: &[&str]) -> Setup {
    let server = FakeServer::start().await;
    let root = tempfile::tempdir().unwrap();
    let paths = Paths::under(root.path());
    paths.ensure_dirs().unwrap();
    let mut settings = Settings::default_for(&paths);
    settings.network.server_host = "127.0.0.1".into();
    settings.network.server_port = server.port;
    settings.network.listen_port = free_port();
    settings.save(&paths).unwrap();
    let daemon = start_daemon(root.path(), "127.0.0.1:0", TOKEN, extra).await;
    Setup {
        server,
        daemon,
        paths,
        listen_port: settings.network.listen_port,
        root,
    }
}

/// A daemon logged in to a fake server, with the account from its options.
async fn logged_in_daemon() -> Setup {
    let mut setup = daemon_with(&ACCOUNT).await;
    assert_eq!(setup.server.accept_login("welcome").await, "me");
    setup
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

async fn expect_state(events: &mut EventReceiver) -> AppState {
    expect_event(events, |event| match event {
        Event::StateReplaced(state) => Some((**state).clone()),
        _ => None,
    })
    .await
}

async fn expect_connection(events: &mut EventReceiver) -> ConnectionState {
    expect_event(events, |event| match event {
        Event::Connection(connection) => Some(connection.clone()),
        _ => None,
    })
    .await
}

async fn expect_logged_in(events: &mut EventReceiver) {
    expect_event(events, |event| {
        matches!(event, Event::Connection(ConnectionState::LoggedIn { username, .. }) if username == "me")
            .then_some(())
    })
    .await;
}

async fn expect_notice(events: &mut EventReceiver, part: &str) {
    expect_event(events, |event| {
        matches!(event, Event::Notice { text, .. } if text.contains(part)).then_some(())
    })
    .await;
}

/// The events a front-end gets right after attaching.
async fn expect_attached(events: &mut EventReceiver) -> AppState {
    let state = expect_state(events).await;
    assert!(state.settings.is_some());
    let connection = expect_connection(events).await;
    assert!(
        matches!(connection, ConnectionState::LoggedIn { ref username, .. } if username == "me"),
        "{connection:?}"
    );
    state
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

async fn http_get(daemon: &Running, path: &str, token: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(daemon.addr).await.unwrap();
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

async fn auth_status(daemon: &Running, token: &str) -> String {
    let response = http_get(daemon, "/api/auth", token).await;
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

/// What `GET /` answers: the status line and the body.
async fn front_page(daemon: &Running) -> (String, String) {
    let response = http_get(daemon, "/", TOKEN).await;
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    (head.lines().next().unwrap().to_owned(), body.to_owned())
}

#[tokio::test]
async fn apps_attach_with_and_without_the_web_ui() {
    let with_web = logged_in_daemon().await;
    let (_client, mut events) = attach(&with_web.daemon, TOKEN).await.unwrap();
    expect_attached(&mut events).await;
    let (status, body) = front_page(&with_web.daemon).await;
    // web/dist is only there after `npm run build`.
    assert!(
        status == "HTTP/1.1 200 OK" || body.contains("built without the web UI"),
        "{status} {body}"
    );
    with_web.daemon.stop().await;

    let mut without = daemon_with(&[&ACCOUNT[..], &["--no-web"]].concat()).await;
    without.server.accept_login("welcome").await;
    let (client, mut events) = attach(&without.daemon, TOKEN).await.unwrap();
    expect_attached(&mut events).await;
    assert_eq!(
        front_page(&without.daemon).await,
        ("HTTP/1.1 404 Not Found".to_owned(), String::new())
    );
    client.send(Command::RefreshRoomList);
    without.server.expect_message(ToServer::GetRoomList).await;
    without.daemon.stop().await;
}

#[tokio::test]
async fn one_app_logs_in_for_all_of_them() {
    let mut setup = daemon_with(&[]).await;
    let (a, mut a_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    let (_b, mut b_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    for events in [&mut a_events, &mut b_events] {
        let connection = expect_connection(events).await;
        assert!(
            matches!(connection, ConnectionState::Disconnected { .. }),
            "{connection:?}"
        );
    }

    a.send(Command::Connect {
        username: "me".into(),
        password: "pw".into(),
    });
    assert_eq!(setup.server.accept_login("welcome").await, "me");
    expect_logged_in(&mut a_events).await;
    expect_logged_in(&mut b_events).await;
    setup
        .server
        .assert_no_connection_within(Duration::from_millis(200))
        .await;
    setup.daemon.stop().await;
}

#[tokio::test]
async fn search_results_reach_only_the_app_that_searched() {
    let mut setup = logged_in_daemon().await;
    let (a, mut a_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    let (_b, mut b_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    expect_attached(&mut a_events).await;
    expect_attached(&mut b_events).await;

    let id = a.search("ambient");
    let token = setup
        .server
        .expect(|message| match message {
            ToServer::FileSearch { token, .. } => Some(*token),
            _ => None,
        })
        .await;
    let mut bob = PeerStream::connect_as(setup.listen_port, "bob", ConnectionType::Peer).await;
    bob.send(PeerMessage::SearchResponse {
        username: "bob".into(),
        token,
        results: vec![FileEntry {
            name: "Music\\ambient.mp3".into(),
            size: 1000,
            attributes: slsk_proto::types::FileAttributes::default(),
        }],
        slot_free: true,
        avg_speed: 500,
        queue_length: 0,
        private_results: Vec::new(),
    })
    .await;
    let found = expect_event(&mut a_events, |event| match event {
        Event::SearchResults { id, results } => Some((*id, results[0].username.clone())),
        _ => None,
    })
    .await;
    assert_eq!(found, (id, "bob".to_owned()));

    // The room list is sent after the results, so the other app has
    // passed over them by the time it gets the list.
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
    expect_event(&mut b_events, |event| match event {
        Event::SearchResults { .. } => panic!("another app's results: {event:?}"),
        Event::RoomList(_) => Some(()),
        _ => None,
    })
    .await;
    setup.daemon.stop().await;
}

#[tokio::test]
async fn what_one_app_does_shows_in_the_other() {
    let mut setup = logged_in_daemon().await;
    let (a, mut a_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    let (_b, mut b_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    let state = expect_attached(&mut a_events).await;
    expect_attached(&mut b_events).await;

    a.send(Command::SendPrivateMessage {
        username: "bob".into(),
        text: "hi bob".into(),
    });
    let is_the_message = |message: &ToServer| matches!(message, ToServer::MessageUser { username, message } if username == "bob" && message == "hi bob");
    setup
        .server
        .expect(|message| is_the_message(message).then_some(()))
        .await;
    let line = expect_event(&mut b_events, |event| match event {
        Event::PrivateMessage { username, line } if username == "bob" => Some(line.clone()),
        _ => None,
    })
    .await;
    assert_eq!((line.text.as_str(), line.incoming), ("hi bob", false));

    a.send(Command::Download {
        username: "bob".into(),
        file: RemoteFile {
            path: "Music\\song.mp3".into(),
            size: 1000,
            attributes: FileAttributes::default(),
        },
    });
    let transfer = expect_event(&mut b_events, |event| match event {
        Event::TransferUpdated(transfer) => Some(transfer.clone()),
        _ => None,
    })
    .await;
    assert_eq!(
        (transfer.username.as_str(), transfer.file.path.as_str()),
        ("bob", "Music\\song.mp3")
    );

    let mut settings = state.settings.unwrap();
    settings.limits.upload_slots += 4;
    a.send(Command::UpdateSettings(Box::new(settings.clone())));
    let changed = expect_event(&mut b_events, |event| match event {
        Event::SettingsChanged(changed) => Some(changed.clone()),
        _ => None,
    })
    .await;
    assert_eq!(changed.limits.upload_slots, settings.limits.upload_slots);

    setup
        .server
        .assert_not_sent_within(Duration::from_millis(200), is_the_message)
        .await;
    setup.daemon.stop().await;
}

/// Stops the daemon an app is attached to and sends a message meanwhile,
/// which the app must refuse. Returns where the daemon listened.
async fn stop_under_an_app(setup: Setup) -> (FakeServer, TempDir, String, Client, EventReceiver) {
    let (client, mut events) = attach(&setup.daemon, TOKEN).await.unwrap();
    expect_attached(&mut events).await;
    let listen = setup.daemon.addr.to_string();
    setup.daemon.stop().await;
    expect_notice(&mut events, "Lost the connection to seekd").await;
    client.send(Command::SendPrivateMessage {
        username: "bob".into(),
        text: "sent into the void".into(),
    });
    expect_notice(&mut events, "Not connected to seekd").await;
    (setup.server, setup.root, listen, client, events)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_finds_a_restarted_seekd_again() {
    let (mut server, root, listen, client, mut events) =
        stop_under_an_app(logged_in_daemon().await).await;

    let daemon = start_daemon(root.path(), &listen, TOKEN, &ACCOUNT).await;
    server.accept_login("welcome").await;
    assert!(expect_state(&mut events).await.settings.is_some());
    expect_notice(&mut events, "Connected to seekd again.").await;

    client.send(Command::RefreshRoomList);
    server.expect_message(ToServer::GetRoomList).await;
    server
        .assert_not_sent_within(Duration::from_millis(200), |message| {
            matches!(message, ToServer::MessageUser { .. })
        })
        .await;
    daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_token_ends_the_reconnecting() {
    let (_server, root, listen, _client, mut events) =
        stop_under_an_app(logged_in_daemon().await).await;

    let daemon = start_daemon(root.path(), &listen, "another-token", &[]).await;
    expect_notice(&mut events, "seekd no longer accepts this token").await;
    let rest = timeout(TIMEOUT, async { while events.recv().await.is_some() {} }).await;
    assert!(rest.is_ok(), "the app kept trying");
    daemon.stop().await;
}

#[tokio::test]
async fn the_terminal_app_runs_on_a_seekd() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let mut setup = logged_in_daemon().await;
    let (_desktop, mut desktop_events) = attach(&setup.daemon, TOKEN).await.unwrap();
    expect_attached(&mut desktop_events).await;
    let (client, mut events) = attach(&setup.daemon, TOKEN).await.unwrap();
    let (themes, _) = slsk_config::theme::ThemeLibrary::load(Path::new("/nonexistent/seek-themes"));
    let mut app = slsk_tui::app::App::new(
        client,
        Arc::new(slsk_config::credentials::MemoryStore::default()),
        themes,
        slsk_tui::theme::ColorMode::TrueColor,
        chrono::FixedOffset::east_opt(0).unwrap(),
    );
    assert!(app.showing_login());
    while app.showing_login() {
        let event = timeout(TIMEOUT, events.recv()).await.unwrap().unwrap();
        app.handle_event(&event);
    }

    for key in [KeyCode::Char('/'), KeyCode::Char('a'), KeyCode::Char('i')]
        .into_iter()
        .chain([KeyCode::Char('r'), KeyCode::Enter])
    {
        app.handle_key(KeyEvent::new(key, KeyModifiers::NONE));
    }
    setup
        .server
        .expect(|message| match message {
            ToServer::FileSearch { query, .. } if query == "air" => Some(()),
            _ => None,
        })
        .await;

    // What the server sends reaches the terminal app and the other app.
    setup
        .server
        .send(FromServer::RoomList {
            public: vec![("lounge".into(), 4)],
            owned_private: Vec::new(),
            private: Vec::new(),
            operated_private: Vec::new(),
        })
        .await;
    for events in [&mut events, &mut desktop_events] {
        expect_event(events, |event| {
            matches!(event, Event::RoomList(rooms) if rooms.len() == 1).then_some(())
        })
        .await;
    }
    setup.daemon.stop().await;
}
