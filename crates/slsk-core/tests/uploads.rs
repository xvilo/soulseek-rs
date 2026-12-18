mod support;

use std::time::Duration;

use slsk_core::api::{Event, Transfer, TransferState};
use slsk_proto::file::{decode_transfer_init, encode_file_offset};
use slsk_proto::peer::{PeerMessage, TransferReply};
use slsk_proto::peer_init::PeerInit;
use slsk_proto::server::ToServer;
use slsk_proto::types::{ConnectionType, TransferDirection};
use support::{FakePeer, FakeServer, PeerStream, TestClient};

const ONE: &str = "Music\\Album\\ambient one.mp3";
const OTHER: &str = "Music\\Album\\other.flac";
const TWO: &str = "Music\\Loose\\ambient two.mp3";
/// What `support::music_share` writes into every file.
const CONTENT: &[u8] = b"not really audio";

async fn sharing(
    edit: impl FnOnce(&mut slsk_config::settings::Settings),
) -> (tempfile::TempDir, FakeServer, TestClient) {
    let (share_root, music) = support::music_share();
    let (server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
        edit(settings);
    })
    .await;
    (share_root, server, client)
}

async fn sharing_with_config(
    config: slsk_core::EngineConfig,
) -> (tempfile::TempDir, FakeServer, TestClient) {
    let (share_root, music) = support::music_share();
    let mut server = FakeServer::start().await;
    let mut client = TestClient::start_configured(
        server.port,
        |settings| settings.shares.folders = vec![music],
        config,
    )
    .await;
    support::log_in(&mut server, &mut client).await;
    (share_root, server, client)
}

async fn queue_from(client: &TestClient, username: &str, filename: &str) -> PeerStream {
    let mut peer = PeerStream::connect_as(client.listen_port, username, ConnectionType::Peer).await;
    peer.send(PeerMessage::QueueUpload {
        filename: filename.into(),
    })
    .await;
    peer
}

/// Waits for the engine to offer `filename` and returns the token.
async fn expect_offer(peer: &mut PeerStream, filename: &str) -> u32 {
    match peer.recv().await {
        PeerMessage::TransferRequest {
            direction: TransferDirection::Upload,
            token,
            filename: offered,
            size,
        } => {
            assert_eq!(offered, filename);
            assert_eq!(size, Some(CONTENT.len() as u64));
            token
        }
        other => panic!("expected an offer, got {other:?}"),
    }
}

async fn upload_update(
    client: &mut TestClient,
    mut wanted: impl FnMut(&Transfer) -> bool,
) -> Transfer {
    client
        .expect_event(|event| match event {
            Event::TransferUpdated(transfer) if wanted(transfer) => Some(transfer.clone()),
            _ => None,
        })
        .await
}

#[tokio::test]
async fn a_queued_file_is_uploaded_from_the_offset_asked_for() {
    let (_share, mut server, mut client) = sharing(|_| {}).await;
    let mut bob = queue_from(&client, "bob", ONE).await;
    let token = expect_offer(&mut bob, ONE).await;
    let listener = FakePeer::listen().await;

    bob.send(PeerMessage::TransferResponse {
        token,
        reply: TransferReply::Allowed { size: None },
    })
    .await;
    server.answer_peer_address("bob", listener.port).await;
    let mut file = listener.accept().await;
    assert_eq!(
        file.recv_init().await,
        PeerInit::PeerInit {
            username: "me".into(),
            kind: ConnectionType::File,
            token: 0,
        }
    );
    let sent_token = file.recv_raw(4).await;
    assert_eq!(decode_transfer_init(&sent_token.try_into().unwrap()), token);
    file.send_raw(&encode_file_offset(4)).await;
    let data = file.recv_raw(CONTENT.len() - 4).await;
    assert_eq!(data, &CONTENT[4..]);
    drop(file);

    let done = upload_update(&mut client, |t| t.state.is_finished()).await;
    assert_eq!(done.state, TransferState::Completed);
    assert_eq!(done.file.path, ONE);
    server
        .expect(|message| matches!(message, ToServer::SendUploadSpeed { .. }).then_some(()))
        .await;
}

#[tokio::test]
async fn banned_users_are_refused() {
    let (_share, _server, client) =
        sharing(|settings| settings.users.banned = vec!["mallory".into()]).await;
    let mut mallory = queue_from(&client, "mallory", ONE).await;
    assert_eq!(
        mallory.recv().await,
        PeerMessage::UploadDenied {
            filename: ONE.into(),
            reason: "Banned".into(),
        }
    );
}

#[tokio::test]
async fn files_we_do_not_share_are_refused() {
    let (_share, _server, client) = sharing(|_| {}).await;
    let mut bob = queue_from(&client, "bob", "Music\\..\\..\\etc\\passwd").await;
    assert_eq!(
        bob.recv().await,
        PeerMessage::UploadDenied {
            filename: "Music\\..\\..\\etc\\passwd".into(),
            reason: "File not shared.".into(),
        }
    );
}

#[tokio::test]
async fn a_user_can_only_queue_so_many_files() {
    let (_share, _server, client) =
        sharing(|settings| settings.limits.max_queued_files_per_user = 1).await;
    let mut bob = queue_from(&client, "bob", ONE).await;
    expect_offer(&mut bob, ONE).await;
    bob.send(PeerMessage::QueueUpload {
        filename: TWO.into(),
    })
    .await;
    assert_eq!(
        bob.recv().await,
        PeerMessage::UploadDenied {
            filename: TWO.into(),
            reason: "Too many files".into(),
        }
    );
}

#[tokio::test]
async fn slots_are_shared_out_one_per_user() {
    let (_share, _server, mut client) = sharing(|settings| settings.limits.upload_slots = 1).await;
    let mut bob = queue_from(&client, "bob", ONE).await;
    let token = expect_offer(&mut bob, ONE).await;
    bob.send(PeerMessage::QueueUpload {
        filename: OTHER.into(),
    })
    .await;
    upload_update(&mut client, |t| t.file.path == OTHER).await;
    let mut carol = queue_from(&client, "carol", TWO).await;
    upload_update(&mut client, |t| t.username == "carol").await;
    carol
        .send(PeerMessage::PlaceInQueueRequest {
            filename: TWO.into(),
        })
        .await;
    assert_eq!(
        carol.recv().await,
        PeerMessage::PlaceInQueueResponse {
            filename: TWO.into(),
            place: 2,
        }
    );

    bob.send(PeerMessage::TransferResponse {
        token,
        reply: TransferReply::Denied {
            reason: "Cancelled".into(),
        },
    })
    .await;
    expect_offer(&mut carol, TWO).await;
}

#[tokio::test]
async fn only_the_free_slots_are_used() {
    let (_share, _server, mut client) = sharing(|settings| settings.limits.upload_slots = 1).await;
    let mut bob = queue_from(&client, "bob", ONE).await;
    expect_offer(&mut bob, ONE).await;
    let mut carol = queue_from(&client, "carol", TWO).await;
    upload_update(&mut client, |t| t.username == "carol").await;
    carol
        .send(PeerMessage::PlaceInQueueRequest {
            filename: TWO.into(),
        })
        .await;
    assert!(matches!(
        carol.recv().await,
        PeerMessage::PlaceInQueueResponse { place: 1, .. }
    ));
    tokio::time::sleep(Duration::from_millis(100)).await;
    carol
        .send(PeerMessage::PlaceInQueueRequest {
            filename: TWO.into(),
        })
        .await;
    assert!(matches!(
        carol.recv().await,
        PeerMessage::PlaceInQueueResponse { .. }
    ));
}

#[tokio::test]
async fn old_style_download_requests_are_queued() {
    let (_share, _server, client) = sharing(|_| {}).await;
    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;
    bob.send(PeerMessage::TransferRequest {
        direction: TransferDirection::Download,
        token: 9,
        filename: ONE.into(),
        size: None,
    })
    .await;
    assert_eq!(
        bob.recv().await,
        PeerMessage::TransferResponse {
            token: 9,
            reply: TransferReply::Denied {
                reason: "Queued".into()
            },
        }
    );
    expect_offer(&mut bob, ONE).await;
}

#[tokio::test]
async fn removing_a_queued_upload_tells_the_downloader() {
    let (_share, _server, mut client) = sharing(|settings| settings.limits.upload_slots = 1).await;
    let mut bob = queue_from(&client, "bob", ONE).await;
    expect_offer(&mut bob, ONE).await;
    let mut carol = queue_from(&client, "carol", TWO).await;
    let queued = upload_update(&mut client, |t| t.username == "carol").await;

    client.send(slsk_core::api::Command::RemoveTransfer(queued.id));
    assert_eq!(
        carol.recv().await,
        PeerMessage::UploadDenied {
            filename: TWO.into(),
            reason: "Cancelled".into(),
        }
    );
}

#[tokio::test]
async fn user_info_shows_busy_slots_and_the_queue() {
    let (_share, _server, mut client) = sharing(|settings| settings.limits.upload_slots = 1).await;
    let mut bob = queue_from(&client, "bob", ONE).await;
    expect_offer(&mut bob, ONE).await;
    let mut carol = queue_from(&client, "carol", TWO).await;
    upload_update(&mut client, |t| t.username == "carol").await;

    carol.send(PeerMessage::UserInfoRequest).await;
    let PeerMessage::UserInfoResponse {
        total_uploads,
        queue_size,
        slots_free,
        ..
    } = carol.recv().await
    else {
        panic!("expected user info");
    };
    assert_eq!((total_uploads, queue_size, slots_free), (1, 1, false));
}

#[tokio::test]
async fn the_whole_upload_queue_is_capped_across_users() {
    let config = slsk_core::EngineConfig {
        max_queued_uploads: 2,
        ..support::fast_config()
    };
    let (_share, _server, mut client) = sharing_with_config(config).await;
    let _bob = queue_from(&client, "bob", ONE).await;
    upload_update(&mut client, |t| t.username == "bob").await;
    let _carol = queue_from(&client, "carol", OTHER).await;
    upload_update(&mut client, |t| t.username == "carol").await;

    let mut dave = queue_from(&client, "dave", TWO).await;
    assert_eq!(
        dave.recv().await,
        PeerMessage::UploadDenied {
            filename: TWO.into(),
            reason: "Too many files".into(),
        }
    );
}

#[tokio::test]
async fn only_so_many_users_can_queue_at_once() {
    let config = slsk_core::EngineConfig {
        max_queuing_users: 2,
        ..support::fast_config()
    };
    let (_share, _server, mut client) = sharing_with_config(config).await;
    let mut bob = queue_from(&client, "bob", ONE).await;
    upload_update(&mut client, |t| t.username == "bob").await;
    let _carol = queue_from(&client, "carol", OTHER).await;
    upload_update(&mut client, |t| t.username == "carol").await;

    let mut dave = queue_from(&client, "dave", TWO).await;
    assert_eq!(
        dave.recv().await,
        PeerMessage::UploadDenied {
            filename: TWO.into(),
            reason: "Too many files".into(),
        }
    );
    bob.send(PeerMessage::QueueUpload {
        filename: TWO.into(),
    })
    .await;
    upload_update(&mut client, |t| t.username == "bob" && t.file.path == TWO).await;
}

#[tokio::test]
async fn banning_a_user_stops_their_uploads() {
    let (_share, mut server, mut client) =
        sharing(|settings| settings.limits.upload_slots = 1).await;
    let mut bob = queue_from(&client, "bob", ONE).await;
    let token = expect_offer(&mut bob, ONE).await;
    bob.send(PeerMessage::QueueUpload {
        filename: OTHER.into(),
    })
    .await;
    upload_update(&mut client, |t| t.file.path == OTHER).await;
    let listener = FakePeer::listen().await;
    bob.send(PeerMessage::TransferResponse {
        token,
        reply: TransferReply::Allowed { size: None },
    })
    .await;
    server.answer_peer_address("bob", listener.port).await;
    let mut file = listener.accept().await;
    file.recv_init().await;
    file.recv_raw(4).await;

    client.send(slsk_core::api::Command::BanUser("bob".into()));
    file.expect_closed().await;
    let mut told = vec![bob.recv().await, bob.recv().await];
    told.sort_by_key(|message| format!("{message:?}"));
    let denied = |filename: &str| PeerMessage::UploadDenied {
        filename: filename.into(),
        reason: "Banned".into(),
    };
    assert_eq!(told, [denied(ONE), denied(OTHER)]);
    let banned = TransferState::Failed {
        reason: "Banned".into(),
    };
    upload_update(&mut client, |t| t.file.path == ONE && t.state == banned).await;
    upload_update(&mut client, |t| t.file.path == OTHER && t.state == banned).await;
}
