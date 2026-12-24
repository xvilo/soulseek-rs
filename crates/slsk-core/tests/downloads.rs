mod support;

use slsk_core::api::{
    Command, Event, FileAttributes, RemoteFile, Transfer, TransferId, TransferState,
};
use slsk_proto::file::{decode_file_offset, encode_transfer_init};
use slsk_proto::peer::{PeerMessage, TransferReply};
use slsk_proto::server::{FromServer, ToServer};
use slsk_proto::types::{ConnectionType, TransferDirection, UserStatus};
use support::{FakePeer, FakeServer, PeerStream, TestClient};

const SONG: &str = "Music\\Album\\song.mp3";

fn song_bytes(len: usize) -> Vec<u8> {
    (0..len).map(|i| u8::try_from(i % 251).unwrap()).collect()
}

fn remote_file(path: &str, size: u64) -> RemoteFile {
    RemoteFile {
        path: path.into(),
        size,
        attributes: FileAttributes::default(),
    }
}

async fn transfer_update(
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

/// Bob, an uploader the engine reaches directly, with the `P` connection
/// the engine opened to queue a file.
struct Uploader {
    _peer: FakePeer,
    connection: PeerStream,
}

impl Uploader {
    /// Queues `path` from bob and waits for the engine to ask him for it.
    async fn queue(
        server: &mut FakeServer,
        client: &mut TestClient,
        path: &str,
        size: u64,
    ) -> (Self, TransferId) {
        let peer = FakePeer::listen().await;
        client.send(Command::Download {
            username: "bob".into(),
            file: remote_file(path, size),
        });
        let queued = transfer_update(client, |t| t.file.path == path).await;
        assert_eq!(queued.state, TransferState::Queued { place: None });
        server.answer_peer_address("bob", peer.port).await;
        let mut connection = peer.accept().await;
        connection.recv_init().await;
        assert_eq!(
            connection.recv().await,
            PeerMessage::QueueUpload {
                filename: path.into()
            }
        );
        (
            Self {
                _peer: peer,
                connection,
            },
            queued.id,
        )
    }

    async fn expect_queue_request(&mut self, path: &str) {
        assert_eq!(
            self.connection.recv().await,
            PeerMessage::QueueUpload {
                filename: path.into()
            }
        );
    }

    /// Offers the file and expects the engine to accept.
    async fn offer(&mut self, path: &str, token: u32, size: u64) {
        self.connection
            .send(PeerMessage::TransferRequest {
                direction: TransferDirection::Upload,
                token,
                filename: path.into(),
                size: Some(size),
            })
            .await;
        assert_eq!(
            self.connection.recv().await,
            PeerMessage::TransferResponse {
                token,
                reply: TransferReply::Allowed { size: None },
            }
        );
    }

    /// Opens the file connection and returns it with the offset the engine
    /// asked to start from.
    async fn open_file_connection(client: &TestClient, token: u32) -> (PeerStream, u64) {
        let mut file =
            PeerStream::connect_as(client.listen_port, "bob", ConnectionType::File).await;
        file.send_raw(&encode_transfer_init(token)).await;
        let offset = file.recv_raw(8).await;
        (file, decode_file_offset(&offset.try_into().unwrap()))
    }
}

#[tokio::test]
async fn a_download_lands_in_the_users_folder() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let data = song_bytes(3000);
    let size = data.len() as u64;
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, size).await;

    bob.offer(SONG, 77, size).await;
    let (mut file, offset) = Uploader::open_file_connection(&client, 77).await;
    assert_eq!(offset, 0);
    file.send_raw(&data).await;
    file.expect_closed().await;

    let done = transfer_update(&mut client, |t| {
        t.id == id && t.state == TransferState::Completed
    })
    .await;
    let expected = client
        .downloads_folder()
        .join("bob")
        .join("Album")
        .join("song.mp3");
    assert_eq!(done.local_path, expected);
    assert_eq!(done.bytes_done, size);
    assert_eq!(std::fs::read(&expected).unwrap(), data);
    let leftovers: Vec<_> = std::fs::read_dir(client.incomplete_folder())
        .unwrap()
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[tokio::test]
async fn a_download_into_a_folder_skips_the_users_folder() {
    let (_server, mut client) = support::logged_in(|_| {}).await;
    client.send(Command::DownloadInto {
        username: "bob".into(),
        file: remote_file(SONG, 10),
        folders: vec!["lidarr".into(), "Album 1".into(), "../CD1".into()],
    });
    let queued = transfer_update(&mut client, |t| t.file.path == SONG).await;
    let expected = client
        .downloads_folder()
        .join("lidarr")
        .join("Album 1")
        .join("_CD1")
        .join("song.mp3");
    assert_eq!(queued.local_path, expected);
}

async fn wait_for_state(client: &mut TestClient, id: TransferId, state: TransferState) -> Transfer {
    transfer_update(client, |t| t.id == id && t.state == state).await
}

/// Sends `data` from `offset` on a fresh file connection and waits for the
/// download to complete.
async fn finish_download(
    client: &mut TestClient,
    id: TransferId,
    token: u32,
    data: &[u8],
) -> Transfer {
    let (mut file, offset) = Uploader::open_file_connection(client, token).await;
    file.send_raw(&data[usize::try_from(offset).unwrap()..])
        .await;
    file.expect_closed().await;
    wait_for_state(client, id, TransferState::Completed).await
}

/// Sends the first `len` bytes of `data` and drops the connection.
async fn send_part(client: &mut TestClient, id: TransferId, token: u32, data: &[u8], len: usize) {
    let (mut file, offset) = Uploader::open_file_connection(client, token).await;
    assert_eq!(offset, 0);
    file.send_raw(&data[..len]).await;
    drop(file);
    wait_for_state(client, id, TransferState::Queued { place: None }).await;
}

#[tokio::test]
async fn a_dropped_upload_is_queued_again_and_resumes() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let data = song_bytes(3000);
    let size = data.len() as u64;
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, size).await;
    bob.offer(SONG, 1, size).await;
    send_part(&mut client, id, 1, &data, 1000).await;

    bob.expect_queue_request(SONG).await;
    bob.offer(SONG, 2, size).await;
    let (mut file, offset) = Uploader::open_file_connection(&client, 2).await;
    assert_eq!(offset, 1000);
    file.send_raw(&data[1000..]).await;
    let done = wait_for_state(&mut client, id, TransferState::Completed).await;
    assert_eq!(std::fs::read(done.local_path).unwrap(), data);
}

#[tokio::test]
async fn a_different_size_starts_the_download_over() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let old = song_bytes(3000);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 3000).await;
    bob.offer(SONG, 1, 3000).await;
    send_part(&mut client, id, 1, &old, 1000).await;

    let new: Vec<u8> = song_bytes(2000).into_iter().rev().collect();
    bob.expect_queue_request(SONG).await;
    bob.offer(SONG, 2, 2000).await;
    let (mut file, offset) = Uploader::open_file_connection(&client, 2).await;
    assert_eq!(offset, 0);
    file.send_raw(&new).await;
    let done = wait_for_state(&mut client, id, TransferState::Completed).await;
    assert_eq!(done.file.size, 2000);
    assert_eq!(std::fs::read(done.local_path).unwrap(), new);
}

#[tokio::test]
async fn a_refusal_fails_the_download() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 10).await;

    bob.connection
        .send(PeerMessage::UploadDenied {
            filename: SONG.into(),
            reason: "File not shared.".into(),
        })
        .await;

    let failed = TransferState::Failed {
        reason: "File not shared.".into(),
    };
    wait_for_state(&mut client, id, failed).await;
}

#[tokio::test]
async fn the_place_in_queue_is_shown() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 10).await;

    bob.connection
        .send(PeerMessage::PlaceInQueueResponse {
            filename: SONG.into(),
            place: 4,
        })
        .await;

    wait_for_state(&mut client, id, TransferState::Queued { place: Some(4) }).await;
}

#[tokio::test]
async fn an_unreachable_uploader_stays_queued_until_they_come_online() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    client.send(Command::Download {
        username: "bob".into(),
        file: remote_file(SONG, 10),
    });
    let queued = transfer_update(&mut client, |t| t.file.path == SONG).await;
    let (token, _) = server.expect_connect_to_peer("bob").await;
    server.answer_peer_address("bob", 0).await;
    server.send(FromServer::CantConnectToPeer { token }).await;
    server
        .expect_message(ToServer::WatchUser {
            username: "bob".into(),
        })
        .await;

    for status in [UserStatus::Offline, UserStatus::Online] {
        server
            .send(FromServer::UserStatusUpdate {
                username: "bob".into(),
                status,
                privileged: false,
            })
            .await;
    }
    let peer = FakePeer::listen().await;
    server.answer_peer_address("bob", peer.port).await;
    let mut connection = peer.accept().await;
    connection.recv_init().await;
    assert_eq!(
        connection.recv().await,
        PeerMessage::QueueUpload {
            filename: SONG.into()
        }
    );
    connection
        .send(PeerMessage::PlaceInQueueResponse {
            filename: SONG.into(),
            place: 3,
        })
        .await;
    wait_for_state(
        &mut client,
        queued.id,
        TransferState::Queued { place: Some(3) },
    )
    .await;
}

#[tokio::test]
async fn queued_downloads_are_asked_about_regularly() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        download_queue_check_interval: std::time::Duration::from_millis(200),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    let (mut bob, _) = Uploader::queue(&mut server, &mut client, SONG, 10).await;

    loop {
        match bob.connection.recv().await {
            PeerMessage::PlaceInQueueRequest { filename } => {
                assert_eq!(filename, SONG);
                break;
            }
            PeerMessage::QueueUpload { filename } => assert_eq!(filename, SONG),
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[tokio::test]
async fn pausing_closes_the_connection_and_resuming_continues() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let data = song_bytes(3000);
    let size = data.len() as u64;
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, size).await;
    bob.offer(SONG, 1, size).await;
    let (mut file, _) = Uploader::open_file_connection(&client, 1).await;
    file.send_raw(&data[..1000]).await;
    wait_for_state(
        &mut client,
        id,
        TransferState::InProgress { bytes_per_sec: 0 },
    )
    .await;

    client.send(Command::PauseTransfer(id));
    wait_for_state(&mut client, id, TransferState::Paused).await;
    file.expect_closed().await;

    client.send(Command::ResumeTransfer(id));
    bob.expect_queue_request(SONG).await;
    bob.offer(SONG, 2, size).await;
    let done = finish_download(&mut client, id, 2, &data).await;
    assert_eq!(std::fs::read(done.local_path).unwrap(), data);
}

#[tokio::test]
async fn an_offer_for_a_paused_download_is_refused() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 10).await;
    client.send(Command::PauseTransfer(id));
    wait_for_state(&mut client, id, TransferState::Paused).await;

    bob.connection
        .send(PeerMessage::TransferRequest {
            direction: TransferDirection::Upload,
            token: 5,
            filename: SONG.into(),
            size: Some(10),
        })
        .await;
    assert_eq!(
        bob.connection.recv().await,
        PeerMessage::TransferResponse {
            token: 5,
            reply: TransferReply::Denied {
                reason: "Cancelled".into()
            },
        }
    );
}

#[tokio::test]
async fn removing_a_download_deletes_its_partial_file() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let data = song_bytes(3000);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 3000).await;
    bob.offer(SONG, 1, 3000).await;
    let (mut file, _) = Uploader::open_file_connection(&client, 1).await;
    file.send_raw(&data[..1000]).await;
    wait_for_state(
        &mut client,
        id,
        TransferState::InProgress { bytes_per_sec: 0 },
    )
    .await;

    client.send(Command::RemoveTransfer(id));
    client
        .expect_event(|event| {
            matches!(event, Event::TransferRemoved(removed) if *removed == id).then_some(())
        })
        .await;
    file.expect_closed().await;
    let incomplete = client.incomplete_folder();
    let emptied = tokio::time::timeout(support::TIMEOUT, async {
        while std::fs::read_dir(&incomplete).unwrap().next().is_some() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(emptied.is_ok(), "the partial file was kept");
}

#[tokio::test]
async fn clearing_finished_transfers_keeps_the_files() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let data = song_bytes(100);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 100).await;
    bob.offer(SONG, 1, 100).await;
    let done = finish_download(&mut client, id, 1, &data).await;

    client.send(Command::ClearFinishedTransfers);
    client
        .expect_event(|event| {
            matches!(event, Event::TransferRemoved(removed) if *removed == id).then_some(())
        })
        .await;
    assert_eq!(std::fs::read(done.local_path).unwrap(), data);
}

#[tokio::test]
async fn a_file_that_already_exists_is_not_overwritten() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let album = client.downloads_folder().join("bob").join("Album");
    std::fs::create_dir_all(&album).unwrap();
    std::fs::write(album.join("song.mp3"), b"mine").unwrap();
    let data = song_bytes(100);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 100).await;
    bob.offer(SONG, 1, 100).await;

    let done = finish_download(&mut client, id, 1, &data).await;
    assert_eq!(done.local_path, album.join("song (1).mp3"));
    assert_eq!(std::fs::read(album.join("song.mp3")).unwrap(), b"mine");
    assert_eq!(std::fs::read(done.local_path).unwrap(), data);
}

#[tokio::test]
async fn a_folder_download_queues_every_file_below_it() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let peer = FakePeer::listen().await;
    client.send(Command::DownloadFolder {
        username: "bob".into(),
        folder: "Music\\Album".into(),
    });
    server.answer_peer_address("bob", peer.port).await;
    let mut bob = peer.accept().await;
    bob.recv_init().await;
    let PeerMessage::FolderContentsRequest { token, folder } = bob.recv().await else {
        panic!("expected a folder request");
    };
    assert_eq!(folder, "Music\\Album");
    let file = |name: &str| slsk_proto::types::FileEntry {
        name: name.into(),
        size: 5,
        attributes: FileAttributes::default(),
    };
    bob.send(PeerMessage::FolderContentsResponse {
        token,
        folder,
        folders: vec![
            slsk_proto::types::SharedFolder {
                path: "Music\\Album".into(),
                files: vec![file("a.mp3")],
            },
            slsk_proto::types::SharedFolder {
                path: "Music\\Album\\CD2".into(),
                files: vec![file("b.mp3")],
            },
        ],
    })
    .await;

    let mut queued = Vec::new();
    for _ in 0..2 {
        let PeerMessage::QueueUpload { filename } = bob.recv().await else {
            panic!("expected a queue request");
        };
        queued.push(filename);
    }
    queued.sort();
    assert_eq!(queued, ["Music\\Album\\CD2\\b.mp3", "Music\\Album\\a.mp3"]);
    let downloads = client.downloads_folder().join("bob");
    let a = transfer_update(&mut client, |t| t.file.path.ends_with("a.mp3")).await;
    assert_eq!(a.local_path, downloads.join("Album").join("a.mp3"));
    let b = transfer_update(&mut client, |t| t.file.path.ends_with("b.mp3")).await;
    assert_eq!(
        b.local_path,
        downloads.join("Album").join("CD2").join("b.mp3")
    );
}

#[tokio::test]
async fn unfinished_downloads_resume_after_a_restart() {
    let mut server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;
    support::log_in(&mut server, &mut client).await;
    let data = song_bytes(3000);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 3000).await;
    bob.offer(SONG, 1, 3000).await;
    send_part(&mut client, id, 1, &data, 1000).await;

    let root = client.stop().await;
    let mut client = TestClient::start_in(root, server.port, |_| {}, support::fast_config()).await;
    let reloaded = transfer_update(&mut client, |t| t.id == id).await;
    assert_eq!(reloaded.state, TransferState::Queued { place: None });
    assert_eq!(reloaded.bytes_done, 1000);

    support::log_in(&mut server, &mut client).await;
    let peer = FakePeer::listen().await;
    server.answer_peer_address("bob", peer.port).await;
    let mut connection = peer.accept().await;
    connection.recv_init().await;
    let mut bob = Uploader {
        _peer: peer,
        connection,
    };
    bob.expect_queue_request(SONG).await;
    bob.offer(SONG, 2, 3000).await;
    let (mut file, offset) = Uploader::open_file_connection(&client, 2).await;
    assert_eq!(offset, 1000);
    file.send_raw(&data[1000..]).await;
    let done = wait_for_state(&mut client, id, TransferState::Completed).await;
    assert_eq!(std::fs::read(done.local_path).unwrap(), data);
}

#[tokio::test]
async fn finished_and_paused_downloads_survive_a_restart() {
    let mut server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;
    support::log_in(&mut server, &mut client).await;
    let (_bob, id) = Uploader::queue(&mut server, &mut client, SONG, 10).await;
    client.send(Command::PauseTransfer(id));
    wait_for_state(&mut client, id, TransferState::Paused).await;

    let root = client.stop().await;
    let mut client = TestClient::start_in(root, server.port, |_| {}, support::fast_config()).await;
    let reloaded = transfer_update(&mut client, |t| t.id == id).await;
    assert_eq!(reloaded.state, TransferState::Paused);

    client.send(Command::Download {
        username: "bob".into(),
        file: remote_file("Music\\Other\\new.mp3", 1),
    });
    let added = transfer_update(&mut client, |t| t.file.path.ends_with("new.mp3")).await;
    assert!(added.id.0 > id.0, "{added:?}");
}

#[tokio::test]
async fn a_folder_request_without_an_answer_warns() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        peer_request_timeout: std::time::Duration::from_millis(100),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    let peer = FakePeer::listen().await;
    client.send(Command::DownloadFolder {
        username: "bob".into(),
        folder: "Music\\Album".into(),
    });
    server.answer_peer_address("bob", peer.port).await;
    let _silent = peer.accept().await;

    let notice = client
        .expect_event(|event| match event {
            Event::Notice { text, .. } => Some(text.clone()),
            _ => None,
        })
        .await;
    assert!(notice.contains("Music\\Album"), "{notice}");
}

#[tokio::test]
async fn a_download_arrives_when_we_connect_to_the_uploader() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let data = song_bytes(500);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 500).await;
    bob.offer(SONG, 7, 500).await;
    let listener = FakePeer::listen().await;

    server
        .send(support::fake_server::connect_to_peer_request(
            "bob",
            ConnectionType::File,
            listener.port,
            99,
        ))
        .await;
    let mut file = listener.accept().await;
    assert_eq!(
        file.recv_init().await,
        slsk_proto::peer_init::PeerInit::PierceFirewall { token: 99 }
    );
    file.send_raw(&encode_transfer_init(7)).await;
    let offset = file.recv_raw(8).await;
    assert_eq!(decode_file_offset(&offset.try_into().unwrap()), 0);
    file.send_raw(&data).await;
    let done = wait_for_state(&mut client, id, TransferState::Completed).await;
    assert_eq!(std::fs::read(done.local_path).unwrap(), data);
}

#[tokio::test]
async fn a_download_fails_after_too_many_attempts() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        max_transfer_retries: 0,
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    let data = song_bytes(3000);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 3000).await;
    bob.offer(SONG, 1, 3000).await;
    let (mut file, _) = Uploader::open_file_connection(&client, 1).await;
    file.send_raw(&data[..1000]).await;
    drop(file);

    let failed = transfer_update(&mut client, |t| t.id == id && t.state.is_finished()).await;
    assert_eq!(
        failed.state,
        TransferState::Failed {
            reason: "The uploader closed the connection early".into()
        }
    );
}

#[tokio::test]
async fn drops_after_progress_do_not_use_up_the_retries() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        max_transfer_retries: 1,
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    let data = song_bytes(4000);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 4000).await;

    for (token, end) in [(1, 1000), (2, 2000), (3, 3000)] {
        bob.offer(SONG, token, 4000).await;
        let (mut file, offset) = Uploader::open_file_connection(&client, token).await;
        file.send_raw(&data[usize::try_from(offset).unwrap()..end])
            .await;
        drop(file);
        wait_for_state(&mut client, id, TransferState::Queued { place: None }).await;
        bob.expect_queue_request(SONG).await;
    }

    bob.offer(SONG, 4, 4000).await;
    let done = finish_download(&mut client, id, 4, &data).await;
    assert_eq!(std::fs::read(done.local_path).unwrap(), data);
}

#[tokio::test]
async fn progress_alone_does_not_rewrite_the_download_list() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        transfer_progress_interval: std::time::Duration::from_millis(10),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    let data = song_bytes(3000);
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 3000).await;
    bob.offer(SONG, 1, 3000).await;
    let (mut file, _) = Uploader::open_file_connection(&client, 1).await;
    let settle = std::time::Duration::from_millis(200);
    let list = client.paths.data_dir.join("transfers.json");

    tokio::time::sleep(settle).await;
    file.send_raw(&data[..1000]).await;
    transfer_update(&mut client, |t| t.id == id && t.bytes_done == 1000).await;
    tokio::time::sleep(settle).await;
    let saved = std::fs::read_to_string(&list).unwrap();

    file.send_raw(&data[1000..2000]).await;
    transfer_update(&mut client, |t| t.id == id && t.bytes_done == 2000).await;
    tokio::time::sleep(settle).await;
    assert_eq!(std::fs::read_to_string(&list).unwrap(), saved);
}

#[tokio::test]
async fn the_queue_place_is_forgotten_when_the_uploader_goes_offline() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let (mut bob, id) = Uploader::queue(&mut server, &mut client, SONG, 10).await;
    bob.connection
        .send(PeerMessage::PlaceInQueueResponse {
            filename: SONG.into(),
            place: 4,
        })
        .await;
    wait_for_state(&mut client, id, TransferState::Queued { place: Some(4) }).await;

    server
        .send(FromServer::UserStatusUpdate {
            username: "bob".into(),
            status: UserStatus::Offline,
            privileged: false,
        })
        .await;
    wait_for_state(&mut client, id, TransferState::Queued { place: None }).await;
}
