//! What `/metrics` counts, against a real `seekd` with a fake server and
//! fake peers.

mod support;

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use clap::Parser;
use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::api::{Command, Event, FileAttributes, RemoteFile};
use slsk_core::{EngineConfig, PortMappingMode};
use slsk_daemon::{Options, Running};
use slsk_proto::file::encode_transfer_init;
use slsk_proto::peer::PeerMessage;
use slsk_proto::server::{FromServer, RoomUser, ToServer};
use slsk_proto::types::{ConnectionType, TransferDirection, UserStats, UserStatus};
use support::fake_peer::{FakePeer, PeerStream};
use support::fake_server::FakeServer;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const SONG: &str = "Music\\Air\\01 Moon.flac";

struct Setup {
    server: FakeServer,
    daemon: Running,
    listen_port: u16,
    _root: TempDir,
}

fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn daemon(extra: &[&str]) -> Setup {
    let mut server = FakeServer::start().await;
    let root = tempfile::tempdir().unwrap();
    let paths = Paths::under(root.path());
    paths.ensure_dirs().unwrap();
    let shared = root.path().join("Shared");
    std::fs::create_dir(&shared).unwrap();
    std::fs::write(shared.join("quiet ambient.mp3"), b"x").unwrap();
    let listen_port = free_port();
    let mut settings = Settings::default_for(&paths);
    settings.network.server_host = "127.0.0.1".into();
    settings.network.server_port = server.port;
    settings.network.listen_port = listen_port;
    settings.shares.folders = vec![shared];
    settings.save(&paths).unwrap();
    let downloads = root.path().join("dl");
    let mut args = vec![
        "seekd",
        "--data-dir",
        root.path().to_str().unwrap(),
        "--listen",
        "127.0.0.1:0",
        "--downloads-dir",
        downloads.to_str().unwrap(),
        "--username",
        "me",
        "--password",
        "pw",
    ];
    args.extend(extra);
    let config = EngineConfig {
        listen_ip: Ipv4Addr::LOCALHOST,
        port_mapping: PortMappingMode::Disabled,
        port_checker: None,
        transfer_retry_delay: Duration::from_millis(50),
        ..EngineConfig::default()
    };
    let options = Options::try_parse_from(args).unwrap();
    let daemon = slsk_daemon::start(&options, config).await.unwrap();
    server.accept_login("welcome").await;
    Setup {
        server,
        daemon,
        listen_port,
        _root: root,
    }
}

async fn get(addr: SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(format!("GET {path} HTTP/1.0\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

impl Setup {
    async fn metrics(&self) -> String {
        get(self.daemon.metrics_addr.unwrap(), "/metrics").await
    }

    /// Waits until every one of `lines` is on the page.
    async fn expect(&self, lines: &[&str]) {
        let mut page = String::new();
        for _ in 0..500 {
            page = self.metrics().await;
            if lines
                .iter()
                .all(|wanted| page.lines().any(|line| line == *wanted))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let missing: Vec<_> = lines
            .iter()
            .filter(|wanted| !page.lines().any(|line| line == **wanted))
            .collect();
        panic!("missing {missing:#?} in\n{page}");
    }
}

#[tokio::test]
async fn metrics_are_only_on_their_own_address() {
    let without = daemon(&[]).await;
    assert_eq!(without.daemon.metrics_addr, None);

    let setup = daemon(&["--metrics-listen", "127.0.0.1:0"]).await;
    let page = setup.metrics().await;
    assert!(page.starts_with("HTTP/1.0 200"), "{page}");
    assert!(
        page.contains("content-type: text/plain; version=0.0.4"),
        "{page}"
    );
    let web = get(setup.daemon.addr, "/metrics").await;
    assert!(!web.contains("seek_logged_in"), "{web}");

    let addr = setup.daemon.metrics_addr.unwrap();
    setup.daemon.stop().await;
    assert!(TcpStream::connect(addr).await.is_err());
}

#[tokio::test]
async fn a_quiet_seekd_has_its_counts_at_zero() {
    let setup = daemon(&["--metrics-listen", "127.0.0.1:0"]).await;
    setup
        .expect(&[
            "seek_logged_in 1",
            "seek_logins_total 1",
            "seek_connections_lost_total 0",
            "seek_shared_files 1",
            r#"seek_transfers{direction="upload",state="active"} 0"#,
            r#"seek_transfers_finished_total{direction="download",result="failed"} 0"#,
            r#"seek_transferred_bytes_total{direction="download"} 0"#,
            r#"seek_private_messages_total{direction="received"} 0"#,
            r#"seek_searches_total{source="mcp"} 0"#,
            r#"seek_front_ends{kind="web"} 0"#,
            r#"seek_peer_connections{kind="peer"} 0"#,
        ])
        .await;
}

#[tokio::test]
async fn chat_is_counted_by_room_and_direction() {
    let mut setup = daemon(&["--metrics-listen", "127.0.0.1:0"]).await;
    let room = "say \"hi\"";
    setup
        .server
        .send(FromServer::RoomJoined {
            room: room.into(),
            users: ["me", "carol"]
                .map(|username| RoomUser {
                    username: username.into(),
                    status: UserStatus::Online,
                    stats: UserStats::default(),
                })
                .into(),
            owner: None,
            operators: Vec::new(),
        })
        .await;
    setup
        .expect(&[
            r#"seek_room_members{room="say \"hi\""} 2"#,
            r#"seek_room_messages_total{room="say \"hi\"",direction="received"} 0"#,
        ])
        .await;
    for username in ["carol", "carol", "me"] {
        setup
            .server
            .send(FromServer::ChatroomMessage {
                room: room.into(),
                username: username.into(),
                message: "hello".into(),
            })
            .await;
    }
    setup.daemon.hub().send(Command::SendPrivateMessage {
        username: "carol".into(),
        text: "a secret".into(),
    });
    setup
        .expect(&[
            r#"seek_room_messages_total{room="say \"hi\"",direction="received"} 2"#,
            r#"seek_room_messages_total{room="say \"hi\"",direction="sent"} 1"#,
            r#"seek_private_messages_total{direction="sent"} 1"#,
            r#"seek_private_messages_total{direction="received"} 0"#,
        ])
        .await;
    let page = setup.metrics().await;
    assert!(!page.contains("carol") && !page.contains("secret"));
}

#[tokio::test]
async fn a_resumed_download_counts_only_what_arrived() {
    let setup = daemon(&["--metrics-listen", "127.0.0.1:0"]).await;
    let mut bob = PeerStream::connect_as(setup.listen_port, "bob", ConnectionType::Peer).await;
    setup
        .expect(&[
            r#"seek_peer_connections{kind="peer"} 1"#,
            r#"seek_peer_connections_opened_total{how="incoming"} 1"#,
        ])
        .await;
    setup.daemon.hub().send(Command::Download {
        username: "bob".into(),
        file: RemoteFile {
            path: SONG.into(),
            size: 5,
            attributes: FileAttributes::default(),
        },
    });
    setup
        .expect(&[
            r#"seek_transfers{direction="download",state="queued"} 1"#,
            r#"seek_transfer_remaining_bytes{direction="download"} 5"#,
        ])
        .await;

    for (token, already, part) in [(7, 0u64, &b"mu"[..]), (8, 2, b"sic")] {
        loop {
            if let PeerMessage::QueueUpload { .. } = bob.recv().await {
                break;
            }
        }
        bob.send(PeerMessage::TransferRequest {
            direction: TransferDirection::Upload,
            token,
            filename: SONG.into(),
            size: Some(5),
        })
        .await;
        bob.recv().await;
        let mut file = PeerStream::connect_as(setup.listen_port, "bob", ConnectionType::File).await;
        file.send_raw(&encode_transfer_init(token)).await;
        assert_eq!(file.recv_raw(8).await, already.to_le_bytes());
        file.send_raw(part).await;
        drop(file);
        if already == 0 {
            setup
                .expect(&[
                    r#"seek_transferred_bytes_total{direction="download"} 2"#,
                    r#"seek_transfers_finished_total{direction="download",result="completed"} 0"#,
                ])
                .await;
        }
    }
    setup
        .expect(&[
            r#"seek_transferred_bytes_total{direction="download"} 5"#,
            r#"seek_transfers{direction="download",state="completed"} 1"#,
            r#"seek_transfers_finished_total{direction="download",result="completed"} 1"#,
            r#"seek_transfer_remaining_bytes{direction="download"} 0"#,
        ])
        .await;
    drop(bob);
    setup
        .expect(&[r#"seek_peer_connections{kind="peer"} 0"#])
        .await;
}

#[tokio::test]
async fn searches_both_ways_are_counted() {
    let mut setup = daemon(&["--metrics-listen", "127.0.0.1:0"]).await;
    setup.expect(&["seek_shared_files 1"]).await;
    let alice = FakePeer::listen().await;
    for query in ["ambient", "something we lack"] {
        setup
            .server
            .send(FromServer::SearchRequest {
                username: "alice".into(),
                token: 9,
                query: query.into(),
            })
            .await;
    }
    setup.server.answer_peer_address("alice", alice.port).await;
    let _alice = alice.accept().await;
    setup
        .expect(&[
            "seek_searches_received_total 2",
            "seek_searches_answered_total 1",
            r#"seek_peer_connections_opened_total{how="direct"} 1"#,
        ])
        .await;
}

#[tokio::test]
async fn an_apps_searches_and_its_connection_are_counted() {
    let mut setup = daemon(&["--metrics-listen", "127.0.0.1:0"]).await;
    let url = format!("ws://{}/api/ws", setup.daemon.addr);
    let token = setup.daemon.token.clone();
    let (app, mut events) =
        tokio::task::spawn_blocking(move || slsk_remote::connect(&url, Some(&token)))
            .await
            .unwrap()
            .unwrap();
    setup.expect(&[r#"seek_front_ends{kind="app"} 1"#]).await;
    while !matches!(events.recv().await.unwrap(), Event::Connection(_)) {}
    let _ = app.search("air");
    setup
        .server
        .expect(|message| matches!(message, ToServer::FileSearch { .. }).then_some(()))
        .await;
    setup
        .expect(&[r#"seek_searches_total{source="app"} 1"#])
        .await;
    drop((app, events));
    setup.expect(&[r#"seek_front_ends{kind="app"} 0"#]).await;
}
