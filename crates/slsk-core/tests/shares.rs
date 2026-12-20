mod support;

use slsk_config::settings::SettingsFiles;
use std::time::Duration;

use slsk_config::settings::Settings;
use slsk_core::Client;
use slsk_core::api::{Command, Event, NoticeLevel};
use slsk_proto::peer::PeerMessage;
use slsk_proto::peer_init::PeerInit;
use slsk_proto::server::{FromServer, ToServer};
use slsk_proto::types::ConnectionType;
use support::{FakePeer, FakeServer, PeerStream, TestClient};

fn search_request(username: &str, token: u32, query: &str) -> FromServer {
    FromServer::SearchRequest {
        username: username.into(),
        token,
        query: query.into(),
    }
}

/// Waits for the engine to reach `username` at `peer` and returns the
/// first search response it sends there.
async fn first_answer(server: &mut FakeServer, peer: &FakePeer, username: &str) -> PeerMessage {
    server.answer_peer_address(username, peer.port).await;
    let mut connection = peer.accept().await;
    assert_eq!(
        connection.recv_init().await,
        PeerInit::PeerInit {
            username: "me".into(),
            kind: ConnectionType::Peer,
            token: 0,
        }
    );
    connection.recv().await
}

fn answered_token(message: &PeerMessage) -> u32 {
    match message {
        PeerMessage::SearchResponse { token, .. } => *token,
        other => panic!("expected a search response, got {other:?}"),
    }
}

#[tokio::test]
async fn startup_scan_counts_the_shares() {
    let (_share_root, music) = support::music_share();
    let server = FakeServer::start().await;
    let client = TestClient::start_with(&server, |settings| {
        settings.shares.folders = vec![music];
    })
    .await;
    assert_eq!(client.initial_shares, (3, 3));
}

#[tokio::test]
async fn searches_from_the_server_are_answered_with_our_files() {
    let (_share_root, music) = support::music_share();
    let (mut server, _client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
    })
    .await;
    let alice = FakePeer::listen().await;

    server.send(search_request("alice", 9, "ambient")).await;

    let PeerMessage::SearchResponse {
        username,
        token,
        results,
        slot_free,
        queue_length,
        private_results,
        ..
    } = first_answer(&mut server, &alice, "alice").await
    else {
        panic!("expected a search response");
    };
    assert_eq!((username.as_str(), token), ("me", 9));
    let mut paths: Vec<String> = results.into_iter().map(|file| file.name).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "Music\\Album\\ambient one.mp3",
            "Music\\Loose\\ambient two.mp3"
        ]
    );
    assert!(slot_free);
    assert_eq!(queue_length, 0);
    assert_eq!(private_results.len(), 0);
}

#[tokio::test]
async fn searches_we_must_not_answer_get_no_reply() {
    let (_share_root, music) = support::music_share();
    std::fs::write(music.join("Loose").join("ab.mp3"), b"x").unwrap();
    let (mut server, _client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
        settings.users.banned = vec!["mallory".into()];
    })
    .await;
    let alice = FakePeer::listen().await;

    server
        .send(FromServer::ExcludedSearchPhrases {
            phrases: vec!["ambient two".into()],
        })
        .await;
    server.send(search_request("alice", 1, "ambient two")).await;
    server.send(search_request("alice", 2, "ab")).await;
    server.send(search_request("mallory", 3, "ambient")).await;
    server.send(search_request("me", 4, "ambient")).await;
    server.send(search_request("alice", 5, "other")).await;

    let answer = first_answer(&mut server, &alice, "alice").await;
    assert_eq!(answered_token(&answer), 5);
    server
        .assert_not_sent_within(Duration::from_millis(200), |message| {
            matches!(message, ToServer::GetPeerAddress { username } if username != "alice")
        })
        .await;
}

#[tokio::test]
async fn rescanning_announces_the_new_counts() {
    let (_share_root, music) = support::music_share();
    let shared = music.clone();
    let (mut server, mut client) = support::logged_in(|settings| {
        settings.shares.folders = vec![shared];
    })
    .await;
    server
        .expect_message(ToServer::SharedFoldersFiles {
            folders: 3,
            files: 3,
        })
        .await;

    std::fs::write(music.join("Loose").join("new.mp3"), b"x").unwrap();
    client.send(Command::RescanShares);

    assert_eq!(client.expect_shares_scanned().await, (3, 4));
    server
        .expect_message(ToServer::SharedFoldersFiles {
            folders: 3,
            files: 4,
        })
        .await;
}

#[tokio::test]
async fn changing_the_shared_folders_rescans() {
    let (_share_root, music) = support::music_share();
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let mut settings = Settings::load(&client.paths).settings;
    settings.shares.folders = vec![music];

    client.send(Command::UpdateSettings(Box::new(settings)));

    assert_eq!(client.expect_shares_scanned().await, (3, 3));
    server
        .expect_message(ToServer::SharedFoldersFiles {
            folders: 3,
            files: 3,
        })
        .await;
}

#[tokio::test]
async fn a_missing_share_is_reported() {
    let (_share_root, music) = support::music_share();
    let server = FakeServer::start().await;
    let mut client = TestClient::start_with(&server, |settings| {
        settings.shares.folders = vec![music.join("unplugged")];
    })
    .await;

    let level = client
        .expect_event(|event| match event {
            Event::Notice { level, text } if text.contains("unplugged") => Some(*level),
            _ => None,
        })
        .await;
    assert_eq!(level, NoticeLevel::Warning);
}

#[tokio::test]
async fn the_cached_scan_is_used_when_rescanning_at_start_is_off() {
    let (_share_root, music) = support::music_share();
    let shared = music.clone();
    let server = FakeServer::start().await;
    let first = TestClient::start_with(&server, |settings| {
        settings.shares.folders = vec![shared];
        settings.shares.rescan_on_start = false;
    })
    .await;
    assert_eq!(first.initial_shares, (3, 3));

    std::fs::write(music.join("Loose").join("new.mp3"), b"x").unwrap();
    let mut settings = Settings::load(&first.paths).settings;
    settings.network.listen_port = support::free_port();
    settings.save(&first.paths).unwrap();
    let (_second, mut events) = Client::start_with(first.paths.clone(), support::fast_config());

    let counts = loop {
        if let Event::SharesScanned { folders, files } =
            events.recv().await.expect("the engine stopped")
        {
            break (folders, files);
        }
    };
    assert_eq!(counts, (3, 3));
}

#[tokio::test]
async fn a_peer_that_connects_to_us_also_gets_our_answer() {
    let (_share_root, music) = support::music_share();
    let (mut server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
    })
    .await;
    let mut alice = PeerStream::connect_as(client.listen_port, "alice", ConnectionType::Peer).await;
    alice.send(PeerMessage::UserInfoRequest).await;
    alice.recv().await;

    server.send(search_request("alice", 7, "other")).await;

    assert_eq!(answered_token(&alice.recv().await), 7);
}

/// A client sharing `music` with room for `max_pending_connects` connections
/// still being opened.
async fn sharing_with_connect_cap(
    music: std::path::PathBuf,
    max_pending_connects: usize,
) -> (FakeServer, TestClient) {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        max_pending_connects,
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(
        server.port,
        |settings| settings.shares.folders = vec![music],
        config,
    )
    .await;
    support::log_in(&mut server, &mut client).await;
    (server, client)
}

async fn expect_connect_to_anyone(server: &mut FakeServer) -> String {
    server
        .expect(|message| match message {
            ToServer::ConnectToPeer { username, .. } => Some(username.clone()),
            _ => None,
        })
        .await
}

#[tokio::test]
async fn search_answers_open_no_more_connections_than_the_cap() {
    let (_share_root, music) = support::music_share();
    let (mut server, _client) = sharing_with_connect_cap(music, 2).await;

    for (token, searcher) in ["alice", "bob", "carol"].into_iter().enumerate() {
        let token = u32::try_from(token).unwrap();
        server
            .send(search_request(searcher, token, "ambient"))
            .await;
    }

    let mut reached = vec![
        expect_connect_to_anyone(&mut server).await,
        expect_connect_to_anyone(&mut server).await,
    ];
    reached.sort();
    reached.dedup();
    assert_eq!(reached.len(), 2);
    server
        .assert_not_sent_within(Duration::from_millis(500), |message| {
            matches!(message, ToServer::ConnectToPeer { .. })
        })
        .await;
}

#[tokio::test]
async fn connecting_back_is_declined_at_the_cap() {
    let (_share_root, music) = support::music_share();
    let (mut server, _client) = sharing_with_connect_cap(music, 1).await;
    server.send(search_request("alice", 1, "ambient")).await;
    expect_connect_to_anyone(&mut server).await;
    let dave = FakePeer::listen().await;

    server
        .send(support::fake_server::connect_to_peer_request(
            "dave",
            ConnectionType::Peer,
            dave.port,
            77,
        ))
        .await;

    server
        .expect_message(ToServer::CantConnectToPeer {
            token: 77,
            username: "dave".into(),
        })
        .await;
    dave.assert_no_connection_within(Duration::from_millis(200))
        .await;
}
