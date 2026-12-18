mod support;

use std::net::Ipv4Addr;
use std::time::Duration;

use slsk_proto::Message;
use slsk_proto::distributed::DistributedMessage;
use slsk_proto::peer::PeerMessage;
use slsk_proto::peer_init::PeerInit;
use slsk_proto::server::{FromServer, ToServer};
use slsk_proto::types::ConnectionType;
use support::fake_server::connect_to_peer_request;
use support::{FakePeer, FakeServer, PeerStream, TestClient};
use tempfile::TempDir;

fn possible_parents(parents: &[(&str, u16)]) -> FromServer {
    FromServer::PossibleParents {
        parents: parents
            .iter()
            .map(|(username, port)| {
                (
                    (*username).to_owned(),
                    Ipv4Addr::LOCALHOST,
                    u32::from(*port),
                )
            })
            .collect(),
    }
}

fn search_for(username: &str, token: u32, query: &str) -> DistributedMessage {
    DistributedMessage::Search {
        username: username.into(),
        token,
        query: query.into(),
    }
}

/// A logged-in client sharing the music folder.
async fn sharing_client() -> (TempDir, FakeServer, TestClient) {
    let (share_root, music) = support::music_share();
    let (server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
    })
    .await;
    (share_root, server, client)
}

/// Offers `parent` as our only possible parent and waits until the engine
/// has made it its parent.
async fn adopt_parent(server: &mut FakeServer, parent: &FakePeer) -> PeerStream {
    server
        .send(possible_parents(&[("parent", parent.port)]))
        .await;
    let mut connection = parent.accept().await;
    assert_eq!(
        connection.recv_init().await,
        PeerInit::PeerInit {
            username: "me".into(),
            kind: ConnectionType::Distributed,
            token: 0,
        }
    );
    server
        .expect_message(ToServer::HaveNoParent { no_parent: false })
        .await;
    connection
}

async fn expect_search_answer(server: &mut FakeServer, searcher: &str, token: u32) {
    let peer = FakePeer::listen().await;
    server.answer_peer_address(searcher, peer.port).await;
    let mut connection = peer.accept().await;
    connection.recv_init().await;
    match connection.recv().await {
        PeerMessage::SearchResponse {
            token: answered, ..
        } => assert_eq!(answered, token),
        other => panic!("expected a search response, got {other:?}"),
    }
}

#[tokio::test]
async fn we_join_the_first_reachable_parent_and_answer_its_searches() {
    let (_share, mut server, _client) = sharing_client().await;
    let parent = FakePeer::listen().await;

    server
        .send(possible_parents(&[
            ("gone", support::free_port()),
            ("parent", parent.port),
        ]))
        .await;
    let (gone_token, kind) = server.expect_connect_to_peer("gone").await;
    assert_eq!(kind, ConnectionType::Distributed);
    server
        .send(FromServer::CantConnectToPeer { token: gone_token })
        .await;
    let mut connection = parent.accept().await;
    assert!(matches!(
        connection.recv_init().await,
        PeerInit::PeerInit {
            kind: ConnectionType::Distributed,
            ..
        }
    ));
    server
        .expect_message(ToServer::HaveNoParent { no_parent: false })
        .await;

    connection
        .send_distributed(DistributedMessage::BranchLevel { level: 2 })
        .await;
    connection
        .send_distributed(DistributedMessage::BranchRoot {
            username: "root".into(),
        })
        .await;
    server
        .expect_message(ToServer::BranchLevel { level: 3 })
        .await;
    server
        .expect_message(ToServer::BranchRoot {
            username: "root".into(),
        })
        .await;

    connection
        .send_distributed(search_for("alice", 11, "ambient"))
        .await;
    expect_search_answer(&mut server, "alice", 11).await;
}

#[tokio::test]
async fn a_parent_at_level_zero_is_our_branch_root() {
    let (_share, mut server, _client) = sharing_client().await;
    let parent = FakePeer::listen().await;
    let mut connection = adopt_parent(&mut server, &parent).await;

    connection
        .send_distributed(DistributedMessage::BranchLevel { level: 0 })
        .await;

    server
        .expect_message(ToServer::BranchLevel { level: 1 })
        .await;
    server
        .expect_message(ToServer::BranchRoot {
            username: "parent".into(),
        })
        .await;
}

#[tokio::test]
async fn searches_wrapped_by_the_parent_are_answered() {
    let (_share, mut server, _client) = sharing_client().await;
    let parent = FakePeer::listen().await;
    let mut connection = adopt_parent(&mut server, &parent).await;
    let search = search_for("alice", 12, "ambient").to_frame();

    connection
        .send_distributed(DistributedMessage::Embedded {
            code: search[4],
            message: search[5..].to_vec(),
        })
        .await;

    expect_search_answer(&mut server, "alice", 12).await;
}

#[tokio::test]
async fn searches_embedded_by_the_server_are_answered() {
    let (_share, mut server, _client) = sharing_client().await;
    let search = search_for("alice", 13, "ambient").to_frame();

    server
        .send(FromServer::Embedded {
            code: search[4],
            message: search[5..].to_vec(),
        })
        .await;

    expect_search_answer(&mut server, "alice", 13).await;
}

#[tokio::test]
async fn losing_the_parent_asks_for_a_new_one() {
    let (_share, mut server, _client) = sharing_client().await;
    let parent = FakePeer::listen().await;
    let connection = adopt_parent(&mut server, &parent).await;
    server.clear_backlog();

    drop(connection);

    server
        .expect_message(ToServer::HaveNoParent { no_parent: true })
        .await;
    adopt_parent(&mut server, &parent).await;
}

#[tokio::test]
async fn reset_from_the_server_drops_the_parent() {
    let (_share, mut server, _client) = sharing_client().await;
    let parent = FakePeer::listen().await;
    let mut connection = adopt_parent(&mut server, &parent).await;
    server.clear_backlog();

    server.send(FromServer::ResetDistributed).await;

    server
        .expect_message(ToServer::HaveNoParent { no_parent: true })
        .await;
    connection.expect_closed().await;
}

#[tokio::test]
async fn we_take_no_children() {
    let (_share, mut server, client) = sharing_client().await;
    let child = FakePeer::listen().await;

    server
        .send(connect_to_peer_request(
            "child",
            ConnectionType::Distributed,
            child.port,
            5,
        ))
        .await;
    let mut direct =
        PeerStream::connect_as(client.listen_port, "child", ConnectionType::Distributed).await;

    direct.expect_closed().await;
    child
        .assert_no_connection_within(Duration::from_millis(100))
        .await;
}

#[tokio::test]
async fn a_silent_parent_is_dropped() {
    let (share_root, music) = support::music_share();
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        peer_idle_timeout: Duration::from_millis(100),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(
        server.port,
        |settings| settings.shares.folders = vec![music],
        config,
    )
    .await;
    support::log_in(&mut server, &mut client).await;
    let parent = FakePeer::listen().await;
    let mut connection = adopt_parent(&mut server, &parent).await;
    server.clear_backlog();

    server
        .expect_message(ToServer::HaveNoParent { no_parent: true })
        .await;
    connection.expect_closed().await;
    drop(share_root);
}
