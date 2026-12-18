mod support;

use std::time::{Duration, SystemTime};

use slsk_core::api::{ChatLine, Command, Event, NoticeLevel, RoomMember, RoomSummary};
use slsk_proto::server::{FromServer, RoomUser, ToServer};
use slsk_proto::types::{UserStats, UserStatus};
use support::{FakeServer, TestClient};

fn private_message(id: u32, username: &str, message: &str) -> FromServer {
    FromServer::PrivateMessage {
        id,
        timestamp: 1000,
        username: username.into(),
        message: message.into(),
        is_new: true,
    }
}

fn room_message(username: &str, message: &str) -> FromServer {
    FromServer::ChatroomMessage {
        room: "lounge".into(),
        username: username.into(),
        message: message.into(),
    }
}

fn room_user(username: &str) -> RoomUser {
    RoomUser {
        username: username.into(),
        status: UserStatus::Online,
        stats: UserStats::default(),
    }
}

fn member(username: &str) -> RoomMember {
    RoomMember {
        username: username.into(),
        status: UserStatus::Online,
        stats: UserStats::default(),
    }
}

async fn next_room_line(client: &mut TestClient) -> ChatLine {
    client
        .expect_event(|event| match event {
            Event::RoomMessage { line, .. } => Some(line.clone()),
            _ => None,
        })
        .await
}

#[tokio::test]
async fn sent_private_message_goes_out_and_is_shown() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    client.send(Command::SendPrivateMessage {
        username: "bob".into(),
        text: "hi bob".into(),
    });

    server
        .expect_message(ToServer::MessageUser {
            username: "bob".into(),
            message: "hi bob".into(),
        })
        .await;
    let (username, line) = client
        .expect_event(|event| match event {
            Event::PrivateMessage { username, line } => Some((username.clone(), line.clone())),
            _ => None,
        })
        .await;
    assert_eq!(username, "bob");
    assert_eq!(
        (line.username.as_str(), line.text.as_str()),
        ("me", "hi bob")
    );
    assert!(!line.incoming);
}

#[tokio::test]
async fn received_private_message_is_shown_and_acked() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    server.send(private_message(7, "alice", "yo")).await;

    server
        .expect_message(ToServer::MessageAcked { id: 7 })
        .await;
    let event = client
        .expect_event(|event| matches!(event, Event::PrivateMessage { .. }).then(|| event.clone()))
        .await;
    assert_eq!(
        event,
        Event::PrivateMessage {
            username: "alice".into(),
            line: ChatLine {
                username: "alice".into(),
                text: "yo".into(),
                time: SystemTime::UNIX_EPOCH + Duration::from_secs(1000),
                incoming: true,
            },
        }
    );
}

#[tokio::test]
async fn ignored_users_private_messages_are_acked_but_dropped() {
    let (mut server, mut client) = support::logged_in(|settings| {
        settings.users.ignored = vec!["troll".into()];
    })
    .await;

    server.send(private_message(1, "troll", "spam")).await;
    server.send(private_message(2, "alice", "hello")).await;

    server
        .expect_message(ToServer::MessageAcked { id: 1 })
        .await;
    server
        .expect_message(ToServer::MessageAcked { id: 2 })
        .await;
    let sender = client
        .expect_event(|event| match event {
            Event::PrivateMessage { username, .. } => Some(username.clone()),
            _ => None,
        })
        .await;
    assert_eq!(sender, "alice");
}

#[tokio::test]
async fn room_join_talk_and_leave() {
    let (mut server, mut client) = support::logged_in(|settings| {
        settings.users.ignored = vec!["troll".into()];
    })
    .await;

    client.send(Command::JoinRoom("lounge".into()));
    server
        .expect_message(ToServer::JoinRoom {
            room: "lounge".into(),
            private: false,
        })
        .await;
    server
        .send(FromServer::RoomJoined {
            room: "lounge".into(),
            users: vec![room_user("carol")],
            owner: None,
            operators: Vec::new(),
        })
        .await;
    assert_eq!(
        client
            .expect_event(|event| matches!(event, Event::RoomJoined { .. }).then(|| event.clone()))
            .await,
        Event::RoomJoined {
            room: "lounge".into(),
            members: vec![member("carol")],
        }
    );

    server
        .send(FromServer::UserJoinedRoom {
            room: "lounge".into(),
            user: room_user("dave"),
        })
        .await;
    assert_eq!(
        client.next_event().await,
        Event::UserJoinedRoom {
            room: "lounge".into(),
            member: member("dave"),
        }
    );

    server.send(room_message("carol", "hello")).await;
    let line = next_room_line(&mut client).await;
    assert_eq!((line.username.as_str(), line.incoming), ("carol", true));

    client.send(Command::SayInRoom {
        room: "lounge".into(),
        text: "hi all".into(),
    });
    server
        .expect_message(ToServer::SayChatroom {
            room: "lounge".into(),
            message: "hi all".into(),
        })
        .await;
    server.send(room_message("me", "hi all")).await;
    let line = next_room_line(&mut client).await;
    assert_eq!((line.username.as_str(), line.incoming), ("me", false));

    server.send(room_message("troll", "spam")).await;
    server.send(room_message("dave", "hey")).await;
    assert_eq!(next_room_line(&mut client).await.username, "dave");

    server
        .send(FromServer::UserLeftRoom {
            room: "lounge".into(),
            username: "dave".into(),
        })
        .await;
    assert_eq!(
        client.next_event().await,
        Event::UserLeftRoom {
            room: "lounge".into(),
            username: "dave".into(),
        }
    );

    client.send(Command::LeaveRoom("lounge".into()));
    server
        .expect_message(ToServer::LeaveRoom {
            room: "lounge".into(),
        })
        .await;
    server
        .send(FromServer::RoomLeft {
            room: "lounge".into(),
        })
        .await;
    assert_eq!(client.next_event().await, Event::RoomLeft("lounge".into()));
}

#[tokio::test]
async fn room_list_marks_private_rooms() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    client.send(Command::RefreshRoomList);
    server.expect_message(ToServer::GetRoomList).await;
    server
        .send(FromServer::RoomList {
            public: vec![("open".into(), 5)],
            owned_private: vec![("mine".into(), 2)],
            private: vec![("theirs".into(), 3)],
            operated_private: vec!["theirs".into()],
        })
        .await;

    let rooms = client
        .expect_event(|event| match event {
            Event::RoomList(rooms) => Some(rooms.clone()),
            _ => None,
        })
        .await;
    let room = |name: &str, user_count, private| RoomSummary {
        name: name.into(),
        user_count,
        private,
    };
    assert_eq!(
        rooms,
        vec![
            room("open", 5, false),
            room("mine", 2, true),
            room("theirs", 3, true)
        ]
    );
}

#[tokio::test]
async fn joined_rooms_are_rejoined_after_a_reconnect() {
    let (mut server, client) = support::logged_in(|_| {}).await;
    client.send(Command::JoinRoom("lounge".into()));
    server
        .expect(|message| matches!(message, ToServer::JoinRoom { .. }).then_some(()))
        .await;
    server
        .send(FromServer::RoomJoined {
            room: "lounge".into(),
            users: Vec::new(),
            owner: None,
            operators: Vec::new(),
        })
        .await;

    server.drop_connection();
    server.accept_login("back").await;
    server
        .expect_message(ToServer::JoinRoom {
            room: "lounge".into(),
            private: false,
        })
        .await;
}

#[tokio::test]
async fn joined_rooms_are_rejoined_after_logging_in_again() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    client.send(Command::JoinRoom("lounge".into()));
    server
        .expect(|message| matches!(message, ToServer::JoinRoom { .. }).then_some(()))
        .await;
    server
        .send(FromServer::RoomJoined {
            room: "lounge".into(),
            users: Vec::new(),
            owner: None,
            operators: Vec::new(),
        })
        .await;
    client
        .expect_event(|event| matches!(event, Event::RoomJoined { .. }).then_some(()))
        .await;

    client.send(Command::Disconnect);
    support::log_in(&mut server, &mut client).await;
    server
        .expect_message(ToServer::JoinRoom {
            room: "lounge".into(),
            private: false,
        })
        .await;
}

#[tokio::test]
async fn chatting_while_offline_warns() {
    let server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;

    client.send(Command::SayInRoom {
        room: "lounge".into(),
        text: "anyone?".into(),
    });

    assert!(matches!(
        client.next_event().await,
        Event::Notice {
            level: NoticeLevel::Warning,
            ..
        }
    ));
}

#[tokio::test]
async fn chatting_with_someone_watches_them_once() {
    let (mut server, client) = support::logged_in(|_| {}).await;

    client.send(Command::SendPrivateMessage {
        username: "bob".into(),
        text: "hi".into(),
    });
    server
        .expect_message(ToServer::WatchUser {
            username: "bob".into(),
        })
        .await;
    server.send(private_message(1, "carol", "hello")).await;
    server
        .expect_message(ToServer::WatchUser {
            username: "carol".into(),
        })
        .await;

    client.send(Command::SendPrivateMessage {
        username: "bob".into(),
        text: "again".into(),
    });
    server
        .assert_not_sent_within(
            Duration::from_millis(100),
            |message| matches!(message, ToServer::WatchUser { username } if username == "bob"),
        )
        .await;
}
