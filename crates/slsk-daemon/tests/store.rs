//! The Postgres store against a real database. Point
//! `SEEK_TEST_DATABASE_URL` at a server the tests may create databases on,
//! such as `postgres://postgres:seek@127.0.0.1:5432/postgres` from
//! `docker compose --profile postgres up postgres`. Without it every test
//! returns early, saying so.
#![cfg(feature = "postgres")]

mod support;

use std::net::Ipv4Addr;
use std::time::{Duration, SystemTime};

use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::api::{ChatLine, ConnectionState, Event, GapReason, UserStats, UserStatus};
use slsk_core::remote::{ChatTarget, ClientMessage, ServerMessage};
use slsk_core::{EngineConfig, PortMappingMode};
use slsk_daemon::store::{Account, LinkEnd, Write};
use slsk_daemon::{Options, Running};
use slsk_proto::server::{FromServer, RoomUser, ToServer};
use support::TIMEOUT;
use support::database::TestDatabase;
use support::fake_server::FakeServer;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const SECRET: &str = "a secret key that is long enough";
const TOKEN: &str = "let-me-in";

fn at(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

fn line(text: &str, secs: u64) -> ChatLine {
    ChatLine {
        username: "erin".into(),
        text: text.into(),
        time: at(secs),
        incoming: true,
    }
}

fn texts(lines: &[ChatLine]) -> Vec<&str> {
    lines.iter().map(|line| line.text.as_str()).collect()
}

#[tokio::test]
async fn older_chat_pages_back_without_repeating_lines_that_share_a_time() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let store = database.open(SECRET).await;
    let erin = ChatTarget::Private("erin".into());
    // Private lines carry the server's clock, which counts whole seconds.
    for (text, secs) in [("a", 1), ("b", 2), ("c", 2), ("d", 2), ("e", 3)] {
        store.write(Write::Line {
            target: erin.clone(),
            line: line(text, secs),
        });
    }
    store.write(Write::Line {
        target: ChatTarget::Room("erin".into()),
        line: line("in a room of the same name", 4),
    });
    store.flush().await;

    let newest = store.history(&erin, None, 0, 2).await.unwrap();
    assert_eq!(texts(&newest.lines), ["d", "e"]);
    assert!(newest.more);
    let older = store.history(&erin, Some(at(2)), 1, 2).await.unwrap();
    assert_eq!(texts(&older.lines), ["b", "c"]);
    assert!(older.more);
    let oldest = store.history(&erin, Some(at(2)), 3, 2).await.unwrap();
    assert_eq!(texts(&oldest.lines), ["a"]);
    assert!(!oldest.more);

    store.close().await;
    database.remove().await;
}

#[tokio::test]
async fn rooms_and_the_login_outlast_a_restart_but_not_a_new_secret_key() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let account = Account {
        username: "me".into(),
        password: "hunter2".into(),
    };
    let first = database.open(SECRET).await;
    for write in [
        Write::RoomJoined("jazz".into()),
        Write::RoomJoined("lounge".into()),
        Write::RoomLeft("lounge".into()),
        Write::Line {
            target: ChatTarget::Room("jazz".into()),
            line: line("hi", 10),
        },
        Write::Line {
            target: ChatTarget::Private("erin".into()),
            line: line("psst", 11),
        },
        Write::SaveAccount(account.clone()),
    ] {
        first.write(write);
    }
    first.close().await;

    let stored: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM account")
        .fetch_one(first.pool())
        .await
        .unwrap();
    assert!(
        !stored.windows(7).any(|window| window == b"hunter2"),
        "the password is not stored in the clear"
    );

    let second = database.open(SECRET).await;
    let restored = second.restore().await.unwrap();
    assert_eq!(restored.rooms.keys().collect::<Vec<_>>(), ["jazz"]);
    assert_eq!(texts(&restored.rooms["jazz"]), ["hi"]);
    assert_eq!(texts(&restored.private_chats["erin"]), ["psst"]);
    assert_eq!(restored.account, Some(account));

    let rotated = database.open("another secret key, also long").await;
    assert_eq!(rotated.restore().await.unwrap().account, None);

    second.write(Write::ForgetAccount);
    second.flush().await;
    assert_eq!(second.account().await, None);

    for store in [second, rotated] {
        store.close().await;
    }
    database.remove().await;
}

#[tokio::test]
async fn login_changes_land_even_when_chat_fills_the_write_queue() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let store = database.open(SECRET).await;
    let account = Account {
        username: "me".into(),
        password: "hunter2".into(),
    };
    for (change, expected) in [
        (Write::SaveAccount(account.clone()), Some(account)),
        (Write::ForgetAccount, None),
    ] {
        // Nothing awaits in between, so the writer can't drain the queue
        // and the lines past its 10,000 are dropped.
        for secs in 0..10_100 {
            store.write(Write::Line {
                target: ChatTarget::Room("busy".into()),
                line: line("spam", secs),
            });
        }
        store.write(change);
        store.flush().await;
        assert_eq!(store.account().await, expected);
    }

    store.close().await;
    database.remove().await;
}

#[tokio::test]
async fn a_restart_counts_as_one_gap_from_the_last_login() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let now = SystemTime::now();
    let ago = |secs| now - Duration::from_secs(secs);
    let first = database.open(SECRET).await;
    for write in [
        Write::LinkUp(ago(100)),
        Write::LinkDown(ago(90)),
        Write::LinkUp(ago(80)),
    ] {
        first.write(write);
    }
    first.close().await;

    let second = database.open(SECRET).await;
    let restored = second.restore().await.unwrap();
    assert_eq!(restored.gaps.len(), 1, "{:?}", restored.gaps);
    assert_eq!(restored.gaps[0].reason, GapReason::ServerDisconnected);
    assert_eq!(
        (restored.gaps[0].from, restored.gaps[0].to),
        (millis(ago(90)), millis(ago(80)))
    );
    let Some(LinkEnd { at, earlier_run }) = restored.last_link else {
        panic!("no last login");
    };
    assert!(earlier_run);
    assert!(at >= millis(now), "it ended when seekd stopped");

    second.close().await;
    database.remove().await;
}

fn millis(time: SystemTime) -> SystemTime {
    let since = time.duration_since(SystemTime::UNIX_EPOCH).unwrap();
    SystemTime::UNIX_EPOCH + Duration::from_millis(u64::try_from(since.as_millis()).unwrap())
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn attach(daemon: &Running) -> Socket {
    let mut request = format!("ws://{}/api/ws", daemon.addr)
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        "sec-websocket-protocol",
        format!("seek.v1, seek.token.{TOKEN}").parse().unwrap(),
    );
    tokio_tungstenite::connect_async(request).await.unwrap().0
}

async fn next_message(socket: &mut Socket) -> ServerMessage {
    loop {
        let message = timeout(TIMEOUT, socket.next())
            .await
            .expect("seekd sent nothing")
            .unwrap()
            .unwrap();
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

async fn expect_event(socket: &mut Socket, mut wanted: impl FnMut(&Event) -> bool) {
    loop {
        if let ServerMessage::Event(event) = next_message(socket).await
            && wanted(&event)
        {
            return;
        }
    }
}

async fn send(socket: &mut Socket, message: &ClientMessage) {
    let text = serde_json::to_string(message).unwrap();
    socket.send(Message::Text(text.into())).await.unwrap();
}

async fn start_daemon(root: &std::path::Path, database: &TestDatabase) -> Running {
    let options = Options::try_parse_from([
        "seekd",
        "--data-dir",
        root.to_str().unwrap(),
        "--listen",
        "127.0.0.1:0",
        "--token",
        TOKEN,
        "--port-mapping",
        "false",
        "--database-url",
        &database.url,
        "--secret-key",
        SECRET,
    ])
    .unwrap();
    let config = EngineConfig {
        reconnect_delays: vec![Duration::from_millis(20)],
        listen_ip: Ipv4Addr::LOCALHOST,
        port_mapping: PortMappingMode::Disabled,
        port_checker: None,
        ..EngineConfig::default()
    };
    slsk_daemon::start(&options, config).await.unwrap()
}

fn is_join(message: &ToServer) -> bool {
    matches!(message, ToServer::JoinRoom { room, .. } if room == "jazz")
}

#[tokio::test]
async fn seekd_comes_back_with_its_chat_rooms_and_login_after_a_restart() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let mut server = FakeServer::start().await;
    let root = tempfile::tempdir().unwrap();
    let paths = Paths::under(root.path());
    paths.ensure_dirs().unwrap();
    let mut settings = Settings::default_for(&paths);
    settings.network.server_host = "127.0.0.1".into();
    settings.network.server_port = server.port;
    settings.network.listen_port = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    settings.save(&paths).unwrap();

    let daemon = start_daemon(root.path(), &database).await;
    let mut socket = attach(&daemon).await;
    let ServerMessage::Hello { capabilities, .. } = next_message(&mut socket).await else {
        panic!("no hello first");
    };
    assert!(capabilities.store);
    send(
        &mut socket,
        &ClientMessage::Login {
            username: "me".into(),
            password: "pw".into(),
            remember: true,
        },
    )
    .await;
    assert_eq!(server.accept_login("welcome").await, "me");
    expect_event(&mut socket, |event| {
        matches!(event, Event::Connection(ConnectionState::LoggedIn { .. }))
    })
    .await;
    send(
        &mut socket,
        &ClientMessage::Command(slsk_core::api::Command::JoinRoom("jazz".into())),
    )
    .await;
    server
        .expect(|message| is_join(message).then_some(()))
        .await;
    server
        .send(FromServer::RoomJoined {
            room: "jazz".into(),
            users: vec![RoomUser {
                username: "carol".into(),
                status: UserStatus::Online,
                stats: UserStats::default(),
            }],
            owner: None,
            operators: Vec::new(),
        })
        .await;
    server
        .send(FromServer::ChatroomMessage {
            room: "jazz".into(),
            username: "carol".into(),
            message: "anyone here?".into(),
        })
        .await;
    expect_event(&mut socket, |event| {
        matches!(event, Event::RoomMessage { .. })
    })
    .await;
    drop(socket);
    daemon.stop().await;

    let daemon = start_daemon(root.path(), &database).await;
    assert_eq!(
        server.accept_login("welcome").await,
        "me",
        "seekd logs in with the saved login"
    );
    server
        .expect(|message| is_join(message).then_some(()))
        .await;
    server
        .assert_not_sent_within(Duration::from_millis(300), is_join)
        .await;

    let mut socket = attach(&daemon).await;
    let ServerMessage::Hello { state, .. } = next_message(&mut socket).await else {
        panic!("no hello first");
    };
    assert_eq!(
        texts(&Vec::from(state.rooms["jazz"].messages.clone())),
        ["anyone here?"]
    );
    assert_eq!(state.gaps.len(), 1, "{:?}", state.gaps);
    assert_eq!(state.gaps[0].reason, GapReason::DaemonDown);

    send(
        &mut socket,
        &ClientMessage::LoadHistory {
            target: ChatTarget::Room("jazz".into()),
            before: None,
            skip: 0,
            limit: 10,
        },
    )
    .await;
    let history = loop {
        if let ServerMessage::History { lines, more, .. } = next_message(&mut socket).await {
            break (lines, more);
        }
    };
    assert_eq!(texts(&history.0), ["anyone here?"]);
    assert!(!history.1);

    server.drop_connection();
    server.accept_login("welcome back").await;
    expect_event(&mut socket, |event| matches!(event, Event::GapRecorded(_))).await;
    let gaps = daemon.hub().read_state(|state| state.gaps.clone());
    assert_eq!(gaps.len(), 2, "one more, not one from the engine too");
    assert_eq!(gaps[1].reason, GapReason::ServerDisconnected);

    send(
        &mut socket,
        &ClientMessage::Command(slsk_core::api::Command::Disconnect),
    )
    .await;
    expect_event(&mut socket, |event| {
        matches!(
            event,
            Event::Connection(ConnectionState::Disconnected { .. })
        )
    })
    .await;
    daemon.hub().store().unwrap().flush().await;
    let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM account")
        .fetch_one(daemon.hub().store().unwrap().pool())
        .await
        .unwrap();
    assert_eq!(saved, 0, "logging out forgets the saved login");

    drop(socket);
    daemon.stop().await;
    database.remove().await;
}

#[tokio::test]
async fn logging_in_as_someone_else_from_any_app_forgets_the_saved_login() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let store = database.open(SECRET).await;
    store.write(Write::SaveAccount(Account {
        username: "me".into(),
        password: "pw".into(),
    }));
    store.close().await;
    let mut server = FakeServer::start().await;
    let root = tempfile::tempdir().unwrap();
    let paths = Paths::under(root.path());
    paths.ensure_dirs().unwrap();
    let mut settings = Settings::default_for(&paths);
    settings.network.server_host = "127.0.0.1".into();
    settings.network.server_port = server.port;
    settings.network.listen_port = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    settings.save(&paths).unwrap();

    let daemon = start_daemon(root.path(), &database).await;
    assert_eq!(server.accept_login("welcome").await, "me");
    let store = daemon.hub().store().unwrap().clone();
    let saved = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM account")
            .fetch_one(store.pool())
            .await
            .unwrap()
    };
    assert_eq!(saved().await, 1);
    let mut socket = attach(&daemon).await;
    next_message(&mut socket).await;
    send(
        &mut socket,
        &ClientMessage::Command(slsk_core::api::Command::Connect {
            username: "someone else".into(),
            password: "theirs".into(),
        }),
    )
    .await;
    timeout(TIMEOUT, async {
        while saved().await != 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a restart would log in as the old user");

    drop(socket);
    daemon.stop().await;
    database.remove().await;
}
