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
use slsk_daemon::store::{Account, LinkEnd, Store, Write};
use slsk_daemon::{Options, Running};
use slsk_proto::server::{FromServer, RoomUser, ToServer};
use sqlx::{AssertSqlSafe, PgPool};
use support::TIMEOUT;
use support::fake_server::FakeServer;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const SECRET: &str = "a secret key that is long enough";
const TOKEN: &str = "let-me-in";

/// A database of its own for one test, on the server
/// `SEEK_TEST_DATABASE_URL` points at.
struct TestDatabase {
    admin: PgPool,
    name: String,
    url: String,
}

impl TestDatabase {
    async fn create() -> Option<Self> {
        let Some(base) = std::env::var("SEEK_TEST_DATABASE_URL")
            .ok()
            .filter(|url| !url.is_empty())
        else {
            eprintln!("SEEK_TEST_DATABASE_URL is not set, so this test checks nothing");
            return None;
        };
        let admin = PgPool::connect(&base).await.unwrap();
        let name = format!("seek_test_{:016x}", rand::random::<u64>());
        // The name is made here of hex digits only.
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .unwrap();
        let url = with_database(&base, &name);
        Some(Self { admin, name, url })
    }

    async fn open(&self, secret: &str) -> Store {
        Store::open(&self.url, secret).await.unwrap()
    }

    async fn remove(self) {
        sqlx::query(AssertSqlSafe(format!(
            "DROP DATABASE {} WITH (FORCE)",
            self.name
        )))
        .execute(&self.admin)
        .await
        .unwrap();
    }
}

/// `base` with its database name replaced.
fn with_database(base: &str, name: &str) -> String {
    let (address, query) = base.split_once('?').unwrap_or((base, ""));
    let host_start = address.find("://").map_or(0, |at| at + 3);
    let path_start = address[host_start..]
        .find('/')
        .map_or(address.len(), |at| host_start + at);
    let query = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    format!("{}/{name}{query}", &address[..path_start])
}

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
