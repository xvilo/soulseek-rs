mod support;

use std::net::Ipv4Addr;
use std::time::Duration;

use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::api::{Command, Event, PortCheck, PortStatus};
use slsk_core::{EngineConfig, PortMappingMode};
use slsk_proto::peer::PeerMessage;
use slsk_proto::server::ToServer;
use slsk_proto::types::ConnectionType;
use support::{FakePortChecker, FakeServer, PeerStream, TestClient};

async fn assert_answers_user_info(port: u16, username: &str) -> PeerStream {
    let mut peer = PeerStream::connect_as(port, username, ConnectionType::Peer).await;
    peer.send(PeerMessage::UserInfoRequest).await;
    assert!(matches!(
        peer.recv().await,
        PeerMessage::UserInfoResponse { .. }
    ));
    peer
}

#[tokio::test]
async fn without_port_mapping_the_port_is_reported_unmapped() {
    let server = FakeServer::start().await;
    let client = TestClient::start(&server).await;
    assert_eq!(client.initial_port, PortStatus::Unmapped);
}

#[tokio::test]
async fn port_mapping_switched_off_in_settings_never_asks_the_router() {
    let server = FakeServer::start().await;
    let config = EngineConfig {
        port_mapping: PortMappingMode::Upnp,
        port_mapping_timeout: Duration::from_millis(1),
        ..support::fast_config()
    };
    let client = TestClient::start_configured(
        server.port,
        |settings| settings.network.port_mapping = false,
        config,
    )
    .await;
    assert_eq!(client.initial_port, PortStatus::Unmapped);
}

#[tokio::test]
async fn a_taken_port_is_reported() {
    let taken = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let server = FakeServer::start().await;
    let client =
        TestClient::start_with(&server, |settings| settings.network.listen_port = port).await;

    let PortStatus::Failed { reason } = client.initial_port else {
        panic!("expected a failure, got {:?}", client.initial_port);
    };
    assert!(reason.contains(&port.to_string()), "{reason}");
}

#[tokio::test]
async fn a_port_that_could_not_be_bound_is_not_advertised() {
    let taken = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut server = FakeServer::start().await;
    let mut client =
        TestClient::start_with(&server, |settings| settings.network.listen_port = port).await;

    support::log_in(&mut server, &mut client).await;

    server
        .assert_not_sent_within(Duration::from_millis(200), |message| {
            matches!(message, ToServer::SetWaitPort { .. })
        })
        .await;
}

#[tokio::test]
async fn moving_to_a_port_that_is_taken_withdraws_the_old_one() {
    let (mut server, client) = support::logged_in(|_| {}).await;
    let taken = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut settings = Settings::load(&client.paths).settings;
    settings.network.listen_port = taken.local_addr().unwrap().port();

    client.send(Command::UpdateSettings(Box::new(settings)));

    server
        .expect_message(ToServer::SetWaitPort { port: 0 })
        .await;
}

#[tokio::test]
async fn changing_the_listen_port_moves_the_listener() {
    let (mut server, client) = support::logged_in(|_| {}).await;
    let old_port = client.listen_port;
    let new_port = support::free_port();
    let mut settings = Settings::load(&client.paths).settings;
    settings.network.listen_port = new_port;

    client.send(Command::UpdateSettings(Box::new(settings)));

    server
        .expect_message(ToServer::SetWaitPort {
            port: u32::from(new_port),
        })
        .await;
    assert_answers_user_info(new_port, "bob").await;
    assert!(
        tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, old_port))
            .await
            .is_err()
    );
}

async fn next_check(client: &mut TestClient) -> Option<PortCheck> {
    client
        .expect_event(|event| match event {
            Event::PortCheck(check) => Some(check.clone()),
            _ => None,
        })
        .await
}

async fn logged_in_with_checker(checker: &FakePortChecker) -> (FakeServer, TestClient) {
    let mut server = FakeServer::start().await;
    let config = EngineConfig {
        port_checker: Some(checker.url.clone()),
        port_check_timeout: Duration::from_secs(2),
        port_recheck_delay: Duration::from_millis(50),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    (server, client)
}

#[tokio::test]
async fn a_port_found_closed_after_login_is_checked_once_more() {
    let mut checker = FakePortChecker::start().await;
    let (_server, mut client) = logged_in_with_checker(&checker).await;
    let port = client.listen_port;

    assert_eq!(next_check(&mut client).await, Some(PortCheck::Checking));
    checker.answer(port, "CLOSED").await;
    checker.answer(port, "open").await;
    let check = next_check(&mut client).await;
    assert!(matches!(check, Some(PortCheck::Open { .. })), "{check:?}");

    client.send(Command::CheckPort);
    assert_eq!(next_check(&mut client).await, Some(PortCheck::Checking));
    checker.answer(port, "CLOSED").await;
    let check = next_check(&mut client).await;
    assert!(matches!(check, Some(PortCheck::Closed { .. })), "{check:?}");
}

#[tokio::test]
async fn the_port_is_checked_after_login_and_again_when_asked() {
    let mut checker = FakePortChecker::start().await;
    let (_server, mut client) = logged_in_with_checker(&checker).await;
    let port = client.listen_port;

    assert_eq!(next_check(&mut client).await, Some(PortCheck::Checking));
    checker.answer(port, "CLOSED").await;
    checker.answer(port, "CLOSED").await;
    let closed = next_check(&mut client).await;
    assert!(
        matches!(closed, Some(PortCheck::Closed { port: tested, .. }) if tested == port),
        "{closed:?}"
    );

    client.send(Command::CheckPort);
    assert_eq!(next_check(&mut client).await, Some(PortCheck::Checking));
    checker.answer(port, "open").await;
    let open = next_check(&mut client).await;
    assert!(
        matches!(open, Some(PortCheck::Open { port: tested, .. }) if tested == port),
        "{open:?}"
    );
}

#[tokio::test]
async fn an_answer_about_the_old_port_is_dropped_after_a_change() {
    let mut checker = FakePortChecker::start().await;
    let (_server, mut client) = logged_in_with_checker(&checker).await;
    let old_port = client.listen_port;
    assert_eq!(next_check(&mut client).await, Some(PortCheck::Checking));
    let old_question = checker.question().await;

    let new_port = support::free_port();
    let mut settings = Settings::load(&client.paths).settings;
    settings.network.listen_port = new_port;
    client.send(Command::UpdateSettings(Box::new(settings)));
    assert_eq!(next_check(&mut client).await, None);
    assert_eq!(next_check(&mut client).await, Some(PortCheck::Checking));

    old_question.answer(old_port, "open").await;
    checker.answer(new_port, "CLOSED").await;
    checker.answer(new_port, "CLOSED").await;
    let check = next_check(&mut client).await;
    assert!(
        matches!(check, Some(PortCheck::Closed { port, .. }) if port == new_port),
        "{check:?}"
    );
}

#[tokio::test]
async fn a_checker_that_makes_no_sense_or_is_down_says_nothing_about_the_port() {
    let mut checker = FakePortChecker::start().await;
    let (_server, mut client) = logged_in_with_checker(&checker).await;
    let port = client.listen_port;
    assert_eq!(next_check(&mut client).await, Some(PortCheck::Checking));
    checker.answer(port, "under maintenance").await;
    let check = next_check(&mut client).await;
    assert!(matches!(check, Some(PortCheck::Failed { .. })), "{check:?}");

    drop(checker);
    client.send(Command::CheckPort);
    assert_eq!(next_check(&mut client).await, Some(PortCheck::Checking));
    let check = next_check(&mut client).await;
    assert!(matches!(check, Some(PortCheck::Failed { .. })), "{check:?}");
}

#[tokio::test]
async fn a_peer_sending_garbage_is_disconnected_and_nothing_else_breaks() {
    let (_server, client) = support::logged_in(|_| {}).await;

    let mut bad_init = PeerStream::connect(client.listen_port).await;
    bad_init.send_raw(&[0xff; 64]).await;
    bad_init.expect_closed().await;

    let mut bad_message =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;
    bad_message.send_raw(&[5, 0, 0, 0, 9, 0, 0, 0, 1]).await;
    bad_message.expect_closed().await;

    let mut huge_message =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;
    huge_message.send_raw(&u32::MAX.to_le_bytes()).await;
    huge_message.expect_closed().await;

    assert_answers_user_info(client.listen_port, "bob").await;
}

#[tokio::test]
async fn the_quietest_connection_is_closed_when_there_are_too_many() {
    let mut server = FakeServer::start().await;
    let config = EngineConfig {
        max_peer_connections: 2,
        peer_idle_timeout: Duration::from_mins(1),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;

    let mut first = assert_answers_user_info(client.listen_port, "one").await;
    let _second = assert_answers_user_info(client.listen_port, "two").await;
    let _third = assert_answers_user_info(client.listen_port, "three").await;

    first.expect_closed().await;
}

#[tokio::test]
async fn quiet_connections_are_closed() {
    let mut server = FakeServer::start().await;
    let config = EngineConfig {
        peer_idle_timeout: Duration::from_millis(50),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;

    let mut peer = assert_answers_user_info(client.listen_port, "bob").await;

    peer.expect_closed().await;
}

#[tokio::test]
async fn connections_that_never_say_who_they_are_are_capped() {
    let server = FakeServer::start().await;
    let config = EngineConfig {
        max_pending_handshakes: 2,
        // Longer than the test waits, so only the cap can close a socket.
        peer_connect_timeout: Duration::from_secs(30),
        ..support::fast_config()
    };
    let client = TestClient::start_configured(server.port, |_| {}, config).await;
    let port = client.listen_port;

    let mut first = PeerStream::connect(port).await;
    let mut second = PeerStream::connect(port).await;
    let mut third = PeerStream::connect(port).await;

    third.expect_closed().await;
    assert_eq!(first.count_until_quiet(Duration::from_millis(200)).await, 0);
    assert_eq!(
        second.count_until_quiet(Duration::from_millis(200)).await,
        0
    );

    first
        .send_init(slsk_proto::peer_init::PeerInit::PeerInit {
            username: "alice".into(),
            kind: ConnectionType::Peer,
            token: 0,
        })
        .await;
    first.send(PeerMessage::UserInfoRequest).await;
    first.recv().await;
    assert_answers_user_info(port, "bob").await;
}
