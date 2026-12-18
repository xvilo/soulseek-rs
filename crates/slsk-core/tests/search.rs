mod support;

use slsk_core::api::{Command, Event, SearchId, SearchResult};
use slsk_proto::peer::PeerMessage;
use slsk_proto::peer_init::PeerInit;
use slsk_proto::server::ToServer;
use slsk_proto::types::{ConnectionType, FileAttributes, FileEntry};
use support::fake_server::connect_to_peer_request;
use support::{FakePeer, FakeServer, PeerStream, TestClient};

fn search_response(username: &str, token: u32, paths: &[&str]) -> PeerMessage {
    PeerMessage::SearchResponse {
        username: username.into(),
        token,
        results: paths
            .iter()
            .map(|path| FileEntry {
                name: (*path).into(),
                size: 1000,
                attributes: FileAttributes::default(),
            })
            .collect(),
        slot_free: true,
        avg_speed: 500,
        queue_length: 2,
        private_results: vec![FileEntry {
            name: "Locked\\secret.mp3".into(),
            size: 1,
            attributes: FileAttributes::default(),
        }],
    }
}

async fn start_search(
    server: &mut FakeServer,
    client: &TestClient,
    query: &str,
) -> (SearchId, u32) {
    let id = client.client.search(query);
    let token = server
        .expect(|message| match message {
            ToServer::FileSearch { token, query: sent } if sent == query => Some(*token),
            _ => None,
        })
        .await;
    (id, token)
}

async fn next_results(client: &mut TestClient) -> (SearchId, Vec<SearchResult>) {
    client
        .expect_event(|event| match event {
            Event::SearchResults { id, results } => Some((*id, results.clone())),
            _ => None,
        })
        .await
}

#[tokio::test]
async fn results_arrive_from_a_peer_that_connects_to_us() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let (id, token) = start_search(&mut server, &client, "ambient").await;

    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;
    bob.send(search_response("bob", token, &["Music\\ambient.mp3"]))
        .await;

    let (found_id, results) = next_results(&mut client).await;
    assert_eq!(found_id, id);
    assert_eq!(results.len(), 1, "locked results are left out");
    let result = &results[0];
    assert_eq!(result.username, "bob");
    assert_eq!(result.file.path, "Music\\ambient.mp3");
    assert_eq!(result.file.size, 1000);
    assert!(result.slot_free);
    assert_eq!((result.avg_speed, result.queue_length), (500, 2));
}

#[tokio::test]
async fn results_arrive_when_we_connect_back_through_the_server() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let (id, token) = start_search(&mut server, &client, "ambient").await;
    let bob = FakePeer::listen().await;

    server
        .send(connect_to_peer_request(
            "bob",
            ConnectionType::Peer,
            bob.port,
            77,
        ))
        .await;
    let mut connection = bob.accept().await;
    assert_eq!(
        connection.recv_init().await,
        PeerInit::PierceFirewall { token: 77 }
    );
    connection
        .send(search_response("bob", token, &["Music\\ambient.mp3"]))
        .await;

    let (found_id, results) = next_results(&mut client).await;
    assert_eq!(found_id, id);
    assert_eq!(results[0].username, "bob");
}

#[tokio::test]
async fn failing_to_connect_back_is_reported_to_the_server() {
    let (mut server, _client) = support::logged_in(|_| {}).await;
    let closed_port = support::free_port();

    server
        .send(connect_to_peer_request(
            "bob",
            ConnectionType::Peer,
            closed_port,
            78,
        ))
        .await;

    server
        .expect_message(ToServer::CantConnectToPeer {
            token: 78,
            username: "bob".into(),
        })
        .await;
}

#[tokio::test]
async fn banned_and_ignored_users_results_are_dropped() {
    let (mut server, mut client) = support::logged_in(|settings| {
        settings.users.banned = vec!["mallory".into()];
        settings.users.ignored = vec!["troll".into()];
    })
    .await;
    let (_, token) = start_search(&mut server, &client, "ambient").await;

    for username in ["mallory", "troll", "alice"] {
        let mut peer =
            PeerStream::connect_as(client.listen_port, username, ConnectionType::Peer).await;
        peer.send(search_response(username, token, &["x\\ambient.mp3"]))
            .await;
    }

    let (_, results) = next_results(&mut client).await;
    assert_eq!(results[0].username, "alice");
}

#[tokio::test]
async fn late_results_for_a_cancelled_search_are_dropped() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let (cancelled, cancelled_token) = start_search(&mut server, &client, "one").await;
    let (kept, kept_token) = start_search(&mut server, &client, "two").await;
    client.send(Command::CancelSearch(cancelled));

    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;
    bob.send(search_response("bob", cancelled_token, &["x\\one.mp3"]))
        .await;
    bob.send(search_response("bob", kept_token, &["x\\two.mp3"]))
        .await;

    let (id, _) = next_results(&mut client).await;
    assert_eq!(id, kept);
}

#[tokio::test]
async fn results_per_search_are_capped() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        max_results_per_search: 3,
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    let (capped, capped_token) = start_search(&mut server, &client, "one").await;
    let (other, other_token) = start_search(&mut server, &client, "two").await;

    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;
    let paths = ["a\\1", "a\\2", "a\\3", "a\\4", "a\\5"];
    bob.send(search_response("bob", capped_token, &paths)).await;
    bob.send(search_response("bob", capped_token, &paths)).await;
    bob.send(search_response("bob", other_token, &paths[..1]))
        .await;

    let (id, results) = next_results(&mut client).await;
    assert_eq!((id, results.len()), (capped, 3));
    let (id, _) = next_results(&mut client).await;
    assert_eq!(id, other);
}

#[tokio::test]
async fn searching_offline_warns_instead() {
    let server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;
    let _ = client.client.search("ambient");
    client
        .expect_event(|event| matches!(event, Event::Notice { .. }).then_some(()))
        .await;
}
