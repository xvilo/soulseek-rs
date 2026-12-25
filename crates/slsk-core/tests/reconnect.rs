mod support;

use std::time::Duration;

use slsk_core::EngineConfig;
use slsk_core::api::{Command, ConnectionState, Event, GapReason};
use slsk_proto::server::{FromServer, ToServer};
use support::{FakeServer, RETRY_DELAY, TestClient};

#[tokio::test]
async fn dropped_connection_is_retried_with_the_same_login() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    server.drop_connection();
    let ConnectionState::Reconnecting {
        retry_in_secs,
        reason,
    } = client.expect_connection().await
    else {
        panic!("expected a reconnect");
    };
    assert_eq!(retry_in_secs, 0);
    assert_eq!(reason, "The server closed the connection");

    assert_eq!(server.accept_login("again").await, "me");
    assert_eq!(
        client.expect_connection().await,
        ConnectionState::Connecting
    );
    assert_eq!(
        client.expect_connection().await,
        ConnectionState::LoggedIn {
            username: "me".into(),
            motd: "again".into()
        }
    );
}

#[tokio::test]
async fn relogged_elsewhere_stops_for_good() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    server.send(FromServer::Relogged).await;
    server.drop_connection();

    assert_eq!(client.next_event().await, Event::LoggedInElsewhere);
    assert!(matches!(
        client.next_event().await,
        Event::Connection(ConnectionState::Disconnected { reason: Some(_) })
    ));
    server.assert_no_connection_within(RETRY_DELAY * 10).await;
}

#[tokio::test]
async fn refused_login_during_a_retry_ends_it() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    server.drop_connection();
    server.accept().await;
    server
        .expect(|message| matches!(message, ToServer::Login { .. }).then_some(()))
        .await;
    server
        .send(FromServer::LoginFailed {
            reason: "INVALIDPASS".into(),
            detail: None,
        })
        .await;
    server.drop_connection();

    let reason = client
        .expect_event(|event| match event {
            Event::Connection(ConnectionState::Disconnected { reason }) => Some(reason.clone()),
            _ => None,
        })
        .await;
    assert_eq!(reason.as_deref(), Some("Wrong password"));
    server.assert_no_connection_within(RETRY_DELAY * 10).await;
}

#[tokio::test]
async fn disconnect_while_waiting_cancels_the_retry() {
    let mut server = FakeServer::start().await;
    let config = EngineConfig {
        reconnect_delays: vec![Duration::from_millis(200)],
        ..EngineConfig::default()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    client.connect("me", "secret");
    server.accept_login("hi").await;

    server.drop_connection();
    client
        .expect_event(|event| {
            matches!(
                event,
                Event::Connection(ConnectionState::Reconnecting { .. })
            )
            .then_some(())
        })
        .await;
    client.send(Command::Disconnect);
    assert_eq!(
        client.expect_connection().await,
        ConnectionState::Disconnected { reason: None }
    );
    server
        .assert_no_connection_within(Duration::from_millis(500))
        .await;
}

#[tokio::test]
async fn keepalive_pings_the_server() {
    let mut server = FakeServer::start().await;
    let config = EngineConfig {
        keepalive_interval: Duration::from_millis(20),
        ..support::fast_config()
    };
    let client = TestClient::start_configured(server.port, |_| {}, config).await;
    client.connect("me", "secret");
    server.accept_login("hi").await;

    server.expect_message(ToServer::CheckPrivileges).await;
}

#[tokio::test]
async fn retry_that_fails_before_login_tries_again() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    server.drop_connection();
    server.accept().await;
    server.drop_connection();

    for _ in 0..2 {
        client
            .expect_event(|event| {
                matches!(
                    event,
                    Event::Connection(ConnectionState::Reconnecting { .. })
                )
                .then_some(())
            })
            .await;
    }
    server.accept_login("third time").await;
    client
        .expect_event(|event| {
            matches!(event, Event::Connection(ConnectionState::LoggedIn { .. })).then_some(())
        })
        .await;
}

#[tokio::test]
async fn a_login_without_an_answer_gives_up() {
    let mut server = FakeServer::start().await;
    let config = EngineConfig {
        login_timeout: Duration::from_millis(200),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    client.connect("me", "secret");
    server.accept().await;

    let reason = client
        .expect_event(|event| match event {
            Event::Connection(ConnectionState::Disconnected { reason }) => Some(reason.clone()),
            _ => None,
        })
        .await;
    assert_eq!(
        reason.as_deref(),
        Some("The server did not answer the login")
    );
}

#[tokio::test]
async fn a_server_that_goes_silent_is_left_and_reconnected() {
    let mut server = FakeServer::start().await;
    let config = EngineConfig {
        keepalive_interval: Duration::from_millis(50),
        server_silence_timeout: Duration::from_millis(300),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    client.connect("me", "secret");
    server.accept_login("hi").await;

    let reason = client
        .expect_event(|event| match event {
            Event::Connection(ConnectionState::Reconnecting { reason, .. }) => Some(reason.clone()),
            _ => None,
        })
        .await;
    assert_eq!(reason, "The server stopped answering");

    server.accept_login("back").await;
    client
        .expect_event(|event| {
            matches!(event, Event::Connection(ConnectionState::LoggedIn { .. })).then_some(())
        })
        .await;
}

#[tokio::test]
async fn a_server_that_keeps_talking_stays_connected() {
    let mut server = FakeServer::start().await;
    let config = EngineConfig {
        server_silence_timeout: Duration::from_millis(300),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    client.connect("me", "secret");
    server.accept_login("hi").await;

    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        server
            .send(FromServer::AdminMessage {
                message: "still here".into(),
            })
            .await;
    }
    client.send(Command::Disconnect);
    let state = client
        .expect_event(|event| match event {
            Event::Connection(
                state @ (ConnectionState::Disconnected { .. }
                | ConnectionState::Reconnecting { .. }),
            ) => Some(state.clone()),
            _ => None,
        })
        .await;
    assert_eq!(state, ConnectionState::Disconnected { reason: None });
}

#[tokio::test]
async fn a_login_after_a_lost_connection_records_the_time_in_between() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let before = std::time::SystemTime::now();
    server.drop_connection();
    server.accept_login("back").await;
    let gap = client
        .expect_event(|event| match event {
            Event::GapRecorded(gap) => Some(*gap),
            _ => None,
        })
        .await;
    assert_eq!(gap.reason, GapReason::ServerDisconnected);
    assert!(gap.from <= before && gap.to > before, "{gap:?}");
}
