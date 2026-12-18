mod support;

use slsk_core::api::{Command, ConnectionState, Event};
use slsk_proto::login::{CLIENT_MAJOR_VERSION, CLIENT_MINOR_VERSION, login_hash};
use slsk_proto::server::{FromServer, ToServer};
use slsk_proto::types::UserStatus;
use support::fake_server::login_ok;
use support::{FakeServer, TestClient};

#[tokio::test]
async fn login_sends_credentials_then_announces_itself() {
    let mut server = FakeServer::start().await;
    let mut client = TestClient::start_with(&server, |settings| {
        settings.chat.auto_join_rooms = vec!["nicotine".into()];
        settings.users.buddies = vec!["bob".into()];
    })
    .await;

    client.connect("me", "secret");
    assert_eq!(
        client.next_event().await,
        Event::Connection(ConnectionState::Connecting)
    );

    server.accept().await;
    assert_eq!(
        server.recv().await,
        ToServer::Login {
            username: "me".into(),
            password: "secret".into(),
            major: CLIENT_MAJOR_VERSION,
            hash: login_hash("me", "secret"),
            minor: CLIENT_MINOR_VERSION,
        }
    );
    server.send(login_ok("hello there")).await;

    assert_eq!(
        client.next_event().await,
        Event::Connection(ConnectionState::LoggedIn {
            username: "me".into(),
            motd: "hello there".into(),
        })
    );
    let expected = [
        ToServer::SetWaitPort {
            port: u32::from(client.listen_port),
        },
        ToServer::SetStatus {
            status: UserStatus::Online,
        },
        ToServer::SharedFoldersFiles {
            folders: 0,
            files: 0,
        },
        ToServer::HaveNoParent { no_parent: true },
        ToServer::AcceptChildren { accept: false },
        ToServer::GetRoomList,
        ToServer::JoinRoom {
            room: "nicotine".into(),
            private: false,
        },
        ToServer::WatchUser {
            username: "bob".into(),
        },
    ];
    for message in expected {
        assert_eq!(server.recv().await, message);
    }
}

#[tokio::test]
async fn wrong_password_disconnects_without_retrying() {
    let mut server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;

    client.connect("me", "wrong");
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

    assert_eq!(
        client.expect_connection().await,
        ConnectionState::Connecting
    );
    assert_eq!(
        client.expect_connection().await,
        ConnectionState::Disconnected {
            reason: Some("Wrong password".into())
        }
    );
    server
        .assert_no_connection_within(support::RETRY_DELAY * 10)
        .await;
}

#[tokio::test]
async fn unreachable_server_reports_why() {
    let server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;
    drop(server);

    client.connect("me", "secret");
    assert_eq!(
        client.expect_connection().await,
        ConnectionState::Connecting
    );
    let ConnectionState::Disconnected {
        reason: Some(reason),
    } = client.expect_connection().await
    else {
        panic!("expected a disconnect with a reason");
    };
    assert!(reason.starts_with("Could not connect"), "{reason}");
}

#[tokio::test]
async fn disconnect_closes_the_session() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    client.send(Command::Disconnect);
    assert_eq!(
        client.expect_connection().await,
        ConnectionState::Disconnected { reason: None }
    );
    server
        .assert_no_connection_within(support::RETRY_DELAY * 10)
        .await;
}

#[tokio::test]
async fn undecodable_message_is_skipped() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    let truncated_private_message = [8, 0, 0, 0, 22, 0, 0, 0, 1, 0, 0, 0];
    server.send_raw(&truncated_private_message).await;
    server
        .send(FromServer::AdminMessage {
            message: "still here".into(),
        })
        .await;

    let notice = client
        .expect_event(|event| match event {
            Event::Notice { text, .. } => Some(text.clone()),
            _ => None,
        })
        .await;
    assert_eq!(notice, "still here");
}
