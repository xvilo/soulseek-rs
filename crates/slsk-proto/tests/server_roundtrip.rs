use std::net::Ipv4Addr;

use proptest::prelude::*;
use slsk_proto::Message;
use slsk_proto::error::DecodeError;
use slsk_proto::login::login_hash;
use slsk_proto::server::{FromServer, RoomUser, ToServer};
use slsk_proto::types::{ConnectionType, UserStats, UserStatus};

fn decode_frame<M: Message>(frame: &[u8]) -> Result<M, DecodeError> {
    let code = u32::from_le_bytes(frame[4..8].try_into().unwrap());
    M::decode(code, &frame[8..])
}

#[test]
fn login_hash_matches_md5() {
    assert_eq!(
        login_hash("user", "pass"),
        "63e780c3f321d13109c71bf81805476e"
    );
}

#[test]
fn get_user_status_golden() {
    let frame = ToServer::GetUserStatus {
        username: "bob".into(),
    }
    .to_frame();
    assert_eq!(
        frame,
        vec![11, 0, 0, 0, 7, 0, 0, 0, 3, 0, 0, 0, b'b', b'o', b'b']
    );
}

#[test]
fn peer_address_ip_golden() {
    let mut payload = vec![1, 0, 0, 0, b'x'];
    payload.extend_from_slice(&[1, 0, 0, 127]);
    payload.extend_from_slice(&2234u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());

    let decoded = FromServer::decode(3, &payload).unwrap();
    let FromServer::PeerAddress { ip, port, .. } = decoded else {
        panic!("expected PeerAddress, got {decoded:?}");
    };
    assert_eq!(ip, Ipv4Addr::LOCALHOST);
    assert_eq!(port, 2234);
}

#[test]
fn login_failed_with_detail() {
    let mut payload = vec![0];
    for text in ["INVALIDUSERNAME", "too long"] {
        payload.extend_from_slice(&u32::try_from(text.len()).unwrap().to_le_bytes());
        payload.extend_from_slice(text.as_bytes());
    }
    assert_eq!(
        FromServer::decode(1, &payload).unwrap(),
        FromServer::LoginFailed {
            reason: "INVALIDUSERNAME".into(),
            detail: Some("too long".into()),
        }
    );
}

#[test]
fn truncated_login_response_is_error() {
    assert!(matches!(
        FromServer::decode(1, &[1]),
        Err(DecodeError::UnexpectedEnd { .. })
    ));
}

#[test]
fn unknown_server_code_is_preserved() {
    let decoded = FromServer::decode(9999, &[1, 2]).unwrap();
    assert_eq!(
        decoded,
        FromServer::Unknown {
            code: 9999,
            payload: vec![1, 2],
        }
    );
    assert_eq!(decoded.to_frame(), vec![6, 0, 0, 0, 0x0F, 0x27, 0, 0, 1, 2]);
}

fn name() -> impl Strategy<Value = String> {
    "[a-z]{0,12}"
}

fn status() -> impl Strategy<Value = UserStatus> {
    prop_oneof![
        Just(UserStatus::Offline),
        Just(UserStatus::Away),
        Just(UserStatus::Online)
    ]
}

fn stats() -> impl Strategy<Value = UserStats> {
    any::<[u32; 5]>().prop_map(|[avg_speed, upload_num, unknown, files, dirs]| UserStats {
        avg_speed,
        upload_num,
        unknown,
        files,
        dirs,
    })
}

fn ip() -> impl Strategy<Value = Ipv4Addr> {
    any::<u32>().prop_map(Ipv4Addr::from)
}

fn kind() -> impl Strategy<Value = ConnectionType> {
    prop_oneof![
        Just(ConnectionType::Peer),
        Just(ConnectionType::File),
        Just(ConnectionType::Distributed)
    ]
}

fn room_user() -> impl Strategy<Value = RoomUser> {
    (name(), status(), stats()).prop_map(|(username, status, stats)| RoomUser {
        username,
        status,
        stats,
    })
}

fn any_to_server() -> impl Strategy<Value = ToServer> {
    prop_oneof![
        (name(), name(), any::<u32>(), name(), any::<u32>()).prop_map(
            |(username, password, major, hash, minor)| ToServer::Login {
                username,
                password,
                major,
                hash,
                minor,
            }
        ),
        any::<u32>().prop_map(|port| ToServer::SetWaitPort { port }),
        name().prop_map(|username| ToServer::GetPeerAddress { username }),
        name().prop_map(|username| ToServer::WatchUser { username }),
        name().prop_map(|username| ToServer::UnwatchUser { username }),
        name().prop_map(|username| ToServer::GetUserStatus { username }),
        (name(), name()).prop_map(|(room, message)| ToServer::SayChatroom { room, message }),
        (name(), any::<bool>()).prop_map(|(room, private)| ToServer::JoinRoom { room, private }),
        name().prop_map(|room| ToServer::LeaveRoom { room }),
        (any::<u32>(), name(), kind()).prop_map(|(token, username, kind)| {
            ToServer::ConnectToPeer {
                token,
                username,
                kind,
            }
        }),
        (name(), name())
            .prop_map(|(username, message)| ToServer::MessageUser { username, message }),
        any::<u32>().prop_map(|id| ToServer::MessageAcked { id }),
        (any::<u32>(), name()).prop_map(|(token, query)| ToServer::FileSearch { token, query }),
        prop_oneof![Just(UserStatus::Away), Just(UserStatus::Online)]
            .prop_map(|status| ToServer::SetStatus { status }),
        (any::<u32>(), any::<u32>())
            .prop_map(|(folders, files)| ToServer::SharedFoldersFiles { folders, files }),
        name().prop_map(|username| ToServer::GetUserStats { username }),
        (name(), any::<u32>(), name()).prop_map(|(username, token, query)| {
            ToServer::UserSearch {
                username,
                token,
                query,
            }
        }),
        Just(ToServer::GetRoomList),
        any::<bool>().prop_map(|no_parent| ToServer::HaveNoParent { no_parent }),
        Just(ToServer::CheckPrivileges),
        any::<bool>().prop_map(|accept| ToServer::AcceptChildren { accept }),
        (name(), any::<u32>(), name()).prop_map(|(room, token, query)| ToServer::RoomSearch {
            room,
            token,
            query
        }),
        any::<u32>().prop_map(|speed| ToServer::SendUploadSpeed { speed }),
        any::<u32>().prop_map(|level| ToServer::BranchLevel { level }),
        name().prop_map(|username| ToServer::BranchRoot { username }),
        (any::<u32>(), name())
            .prop_map(|(token, username)| ToServer::CantConnectToPeer { token, username }),
    ]
}

fn any_from_server() -> impl Strategy<Value = FromServer> {
    prop_oneof![
        (name(), ip(), name(), any::<bool>()).prop_map(
            |(motd, own_ip, password_hash, supporter)| FromServer::LoginOk {
                motd,
                own_ip,
                password_hash,
                supporter,
            }
        ),
        prop_oneof![
            name().prop_map(|reason| FromServer::LoginFailed {
                reason: format!("X{reason}"),
                detail: None,
            }),
            name().prop_map(|detail| FromServer::LoginFailed {
                reason: "INVALIDUSERNAME".into(),
                detail: Some(detail),
            }),
        ],
        (name(), ip(), any::<u32>(), any::<u32>(), any::<u16>()).prop_map(
            |(username, ip, port, obfuscation_type, obfuscated_port)| FromServer::PeerAddress {
                username,
                ip,
                port,
                obfuscation_type,
                obfuscated_port,
            }
        ),
        (name(), proptest::option::of((status(), stats())))
            .prop_map(|(username, stats)| FromServer::WatchUserReply { username, stats }),
        (name(), status(), any::<bool>()).prop_map(|(username, status, privileged)| {
            FromServer::UserStatusUpdate {
                username,
                status,
                privileged,
            }
        }),
        (name(), name(), name()).prop_map(|(room, username, message)| {
            FromServer::ChatroomMessage {
                room,
                username,
                message,
            }
        }),
        (
            name(),
            proptest::collection::vec(room_user(), 0..4),
            proptest::option::of((name(), proptest::collection::vec(name(), 0..3)))
        )
            .prop_map(|(room, users, private)| {
                let (owner, operators) = match private {
                    Some((owner, operators)) => (Some(owner), operators),
                    None => (None, Vec::new()),
                };
                FromServer::RoomJoined {
                    room,
                    users,
                    owner,
                    operators,
                }
            }),
        name().prop_map(|room| FromServer::RoomLeft { room }),
        (name(), room_user()).prop_map(|(room, user)| FromServer::UserJoinedRoom { room, user }),
        (name(), name()).prop_map(|(room, username)| FromServer::UserLeftRoom { room, username }),
        (
            name(),
            kind(),
            ip(),
            any::<u32>(),
            any::<u32>(),
            any::<bool>(),
            any::<u32>(),
            any::<u32>()
        )
            .prop_map(
                |(
                    username,
                    kind,
                    ip,
                    port,
                    token,
                    privileged,
                    obfuscation_type,
                    obfuscated_port,
                )| {
                    FromServer::ConnectToPeerRequest {
                        username,
                        kind,
                        ip,
                        port,
                        token,
                        privileged,
                        obfuscation_type,
                        obfuscated_port,
                    }
                }
            ),
        (any::<u32>(), any::<u32>(), name(), name(), any::<bool>()).prop_map(
            |(id, timestamp, username, message, is_new)| FromServer::PrivateMessage {
                id,
                timestamp,
                username,
                message,
                is_new,
            }
        ),
        (name(), any::<u32>(), name()).prop_map(|(username, token, query)| {
            FromServer::SearchRequest {
                username,
                token,
                query,
            }
        }),
        (name(), stats())
            .prop_map(|(username, stats)| FromServer::UserStatsReply { username, stats }),
        Just(FromServer::Relogged),
        (
            proptest::collection::vec((name(), any::<u32>()), 0..3),
            proptest::collection::vec((name(), any::<u32>()), 0..3),
            proptest::collection::vec((name(), any::<u32>()), 0..3),
            proptest::collection::vec(name(), 0..3)
        )
            .prop_map(|(public, owned_private, private, operated_private)| {
                FromServer::RoomList {
                    public,
                    owned_private,
                    private,
                    operated_private,
                }
            }),
        name().prop_map(|message| FromServer::AdminMessage { message }),
        proptest::collection::vec(name(), 0..4)
            .prop_map(|usernames| FromServer::PrivilegedUsers { usernames }),
        any::<u32>().prop_map(|speed| FromServer::ParentMinSpeed { speed }),
        any::<u32>().prop_map(|ratio| FromServer::ParentSpeedRatio { ratio }),
        any::<u32>().prop_map(|seconds| FromServer::PrivilegesLeft { seconds }),
        (any::<u8>(), proptest::collection::vec(any::<u8>(), 0..16))
            .prop_map(|(code, message)| FromServer::Embedded { code, message }),
        proptest::collection::vec((name(), ip(), any::<u32>()), 0..4)
            .prop_map(|parents| FromServer::PossibleParents { parents }),
        any::<u32>().prop_map(|seconds| FromServer::WishlistInterval { seconds }),
        Just(FromServer::ResetDistributed),
        proptest::collection::vec(name(), 0..4)
            .prop_map(|phrases| FromServer::ExcludedSearchPhrases { phrases }),
        any::<u32>().prop_map(|token| FromServer::CantConnectToPeer { token }),
    ]
}

proptest! {
    #[test]
    fn roundtrip_every_to_server_variant(message in any_to_server()) {
        prop_assert_eq!(decode_frame::<ToServer>(&message.to_frame())?, message);
    }

    #[test]
    fn roundtrip_every_from_server_variant(message in any_from_server()) {
        prop_assert_eq!(decode_frame::<FromServer>(&message.to_frame())?, message);
    }
}
