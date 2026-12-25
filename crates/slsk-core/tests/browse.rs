mod support;

use std::time::Duration;

use slsk_config::settings::{BrowsePermission, Settings, SettingsFiles};
use slsk_core::api::{Command, Event};
use slsk_proto::Message;
use slsk_proto::peer::PeerMessage;
use slsk_proto::peer_init::PeerInit;
use slsk_proto::server::FromServer;
use slsk_proto::types::{ConnectionType, FileAttributes, FileEntry, SharedFolder};
use support::{FakePeer, FakeServer, PeerStream, TestClient};

fn bobs_folders() -> Vec<SharedFolder> {
    vec![SharedFolder {
        path: "Bob\\Jazz".into(),
        files: vec![FileEntry {
            name: "take five.mp3".into(),
            size: 42,
            attributes: FileAttributes::default(),
        }],
    }]
}

async fn browse_result(client: &mut TestClient) -> Result<Vec<SharedFolder>, String> {
    client
        .expect_event(|event| match event {
            Event::BrowseResult { username, folders } if username == "bob" => {
                Some(Ok(folders.clone()))
            }
            Event::BrowseFailed { username, reason } if username == "bob" => {
                Some(Err(reason.clone()))
            }
            _ => None,
        })
        .await
}

#[tokio::test]
async fn browsing_connects_directly_when_the_peer_is_reachable() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let bob = FakePeer::listen().await;

    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let mut connection = bob.accept().await;
    assert_eq!(
        connection.recv_init().await,
        PeerInit::PeerInit {
            username: "me".into(),
            kind: ConnectionType::Peer,
            token: 0,
        }
    );
    assert_eq!(connection.recv().await, PeerMessage::GetSharedFileList);
    connection
        .send(PeerMessage::SharedFileList {
            folders: bobs_folders(),
            private_folders: Vec::new(),
        })
        .await;

    assert_eq!(browse_result(&mut client).await, Ok(bobs_folders()));
}

#[tokio::test]
async fn browsing_works_when_the_peer_connects_back_to_us() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    client.send(Command::BrowseUser("bob".into()));
    let (token, kind) = server.expect_connect_to_peer("bob").await;
    assert_eq!(kind, ConnectionType::Peer);
    server.answer_peer_address("bob", 0).await;
    let mut connection = PeerStream::connect(client.listen_port).await;
    connection
        .send_init(PeerInit::PierceFirewall { token })
        .await;
    assert_eq!(connection.recv().await, PeerMessage::GetSharedFileList);
    connection
        .send(PeerMessage::SharedFileList {
            folders: bobs_folders(),
            private_folders: Vec::new(),
        })
        .await;

    assert_eq!(browse_result(&mut client).await, Ok(bobs_folders()));
}

#[tokio::test]
async fn browsing_an_unreachable_peer_fails_without_waiting_for_the_timeout() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        peer_connect_timeout: Duration::from_mins(1),
        peer_request_timeout: Duration::from_mins(1),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;

    client.send(Command::BrowseUser("bob".into()));
    let (token, _) = server.expect_connect_to_peer("bob").await;
    server.answer_peer_address("bob", 0).await;
    server.send(FromServer::CantConnectToPeer { token }).await;

    assert!(browse_result(&mut client).await.is_err());
}

#[tokio::test]
async fn browsing_fails_when_the_peer_never_answers() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        peer_request_timeout: Duration::from_millis(100),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    let bob = FakePeer::listen().await;

    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let _silent = bob.accept().await;

    assert!(browse_result(&mut client).await.is_err());
}

#[tokio::test]
async fn one_connection_per_user_is_reused() {
    let (mut server, client) = support::logged_in(|_| {}).await;
    let bob = FakePeer::listen().await;

    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let mut connection = bob.accept().await;
    connection.recv_init().await;
    assert_eq!(connection.recv().await, PeerMessage::GetSharedFileList);

    client.send(Command::GetUserInfo("bob".into()));
    assert_eq!(connection.recv().await, PeerMessage::UserInfoRequest);
    bob.assert_no_connection_within(Duration::from_millis(100))
        .await;
}

#[tokio::test]
async fn user_info_is_fetched_from_the_peer() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let bob = FakePeer::listen().await;

    client.send(Command::GetUserInfo("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let mut connection = bob.accept().await;
    connection.recv_init().await;
    assert_eq!(connection.recv().await, PeerMessage::UserInfoRequest);
    connection
        .send(PeerMessage::UserInfoResponse {
            description: "hi, I'm bob".into(),
            picture: Some(vec![1, 2, 3]),
            total_uploads: 4,
            queue_size: 7,
            slots_free: false,
            upload_permission: Some(1),
        })
        .await;

    let info = client
        .expect_event(|event| match event {
            Event::UserInfo { username, info } if username == "bob" => Some(info.clone()),
            _ => None,
        })
        .await;
    assert_eq!(info.description, "hi, I'm bob");
    assert_eq!(info.picture, Some(vec![1, 2, 3]));
    assert_eq!((info.upload_slots, info.queue_size), (4, 7));
    assert!(!info.slots_free);
}

#[tokio::test]
async fn unanswered_user_info_is_reported_without_a_notice() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    client.send(Command::GetUserInfo("bob".into()));
    server.answer_peer_address("bob", 0).await;
    let failed = client
        .expect_event(|event| match event {
            Event::UserInfoFailed { username, .. } => Some(Ok(username.clone())),
            Event::Notice { text, .. } => Some(Err(text.clone())),
            _ => None,
        })
        .await;
    assert_eq!(failed, Ok("bob".to_owned()));
}

#[tokio::test]
async fn peers_can_browse_our_shares() {
    let (_share_root, music) = support::music_share();
    let (_server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
    })
    .await;
    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;

    bob.send(PeerMessage::GetSharedFileList).await;

    let PeerMessage::SharedFileList { folders, .. } = bob.recv().await else {
        panic!("expected our file list");
    };
    let mut listed: Vec<(String, Vec<String>)> = folders
        .into_iter()
        .map(|folder| {
            let names = folder.files.into_iter().map(|file| file.name).collect();
            (folder.path, names)
        })
        .collect();
    listed.sort();
    assert_eq!(
        listed,
        [
            ("Music".to_owned(), Vec::new()),
            (
                "Music\\Album".to_owned(),
                vec!["ambient one.mp3".to_owned(), "other.flac".to_owned()]
            ),
            (
                "Music\\Loose".to_owned(),
                vec!["ambient two.mp3".to_owned()]
            ),
        ]
    );
}

#[tokio::test]
async fn peers_can_ask_for_one_folder() {
    let (_share_root, music) = support::music_share();
    let (_server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
    })
    .await;
    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;

    bob.send(PeerMessage::FolderContentsRequest {
        token: 5,
        folder: "Music\\Loose".into(),
    })
    .await;

    let PeerMessage::FolderContentsResponse {
        token,
        folder,
        folders,
    } = bob.recv().await
    else {
        panic!("expected the folder contents");
    };
    assert_eq!((token, folder.as_str()), (5, "Music\\Loose"));
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].files[0].name, "ambient two.mp3");
}

#[tokio::test]
async fn banned_users_see_no_files_and_no_user_info() {
    let (_share_root, music) = support::music_share();
    let (_server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
        settings.users.banned = vec!["mallory".into()];
    })
    .await;
    let mut mallory =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;

    mallory.send(PeerMessage::UserInfoRequest).await;
    mallory.send(PeerMessage::GetSharedFileList).await;

    assert_eq!(
        mallory.recv().await,
        PeerMessage::SharedFileList {
            folders: Vec::new(),
            private_folders: Vec::new(),
        }
    );
}

#[tokio::test]
async fn peers_get_our_user_info() {
    let picture_dir = tempfile::tempdir().unwrap();
    let picture = picture_dir.path().join("me.png");
    std::fs::write(&picture, [9, 8, 7]).unwrap();
    let (_server, client) = support::logged_in(|settings| {
        settings.profile.description = "Ambient collector".into();
        settings.profile.picture = Some(picture);
        settings.limits.upload_slots = 4;
    })
    .await;
    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;

    bob.send(PeerMessage::UserInfoRequest).await;

    assert_eq!(
        bob.recv().await,
        PeerMessage::UserInfoResponse {
            description: "Ambient collector".into(),
            picture: Some(vec![9, 8, 7]),
            total_uploads: 4,
            queue_size: 0,
            slots_free: true,
            upload_permission: Some(1),
        }
    );
}

#[tokio::test]
async fn losing_the_server_fails_a_browse_that_is_still_connecting() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        peer_connect_timeout: Duration::from_mins(1),
        peer_request_timeout: Duration::from_mins(1),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;

    client.send(Command::BrowseUser("bob".into()));
    server.expect_connect_to_peer("bob").await;
    server.drop_connection();
    assert!(browse_result(&mut client).await.is_err());

    server.accept_login("welcome back").await;
    client.send(Command::BrowseUser("bob".into()));
    server.expect_connect_to_peer("bob").await;
}

#[tokio::test]
async fn a_connection_with_a_browse_under_way_is_not_closed_for_room() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        max_peer_connections: 2,
        peer_idle_timeout: Duration::from_mins(1),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    let bob = FakePeer::listen().await;
    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let mut bobs_connection = bob.accept().await;
    bobs_connection.recv_init().await;
    bobs_connection.recv().await;

    let mut one = PeerStream::connect_as(client.listen_port, "one", ConnectionType::Peer).await;
    one.send(PeerMessage::UserInfoRequest).await;
    one.recv().await;
    let _two = PeerStream::connect_as(client.listen_port, "two", ConnectionType::Peer).await;

    one.expect_closed().await;
    bobs_connection
        .send(PeerMessage::SharedFileList {
            folders: bobs_folders(),
            private_folders: Vec::new(),
        })
        .await;
    assert_eq!(browse_result(&mut client).await, Ok(bobs_folders()));
}

#[tokio::test]
async fn file_lists_nobody_asked_for_are_dropped_unread() {
    let (_server, client) = support::logged_in(|_| {}).await;
    let mut mallory =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;

    let not_zlib = [b'x'; 16];
    for code in [5_u32, 37] {
        let mut frame = Vec::new();
        frame.extend_from_slice(&(4 + u32::try_from(not_zlib.len()).unwrap()).to_le_bytes());
        frame.extend_from_slice(&code.to_le_bytes());
        frame.extend_from_slice(&not_zlib);
        mallory.send_raw(&frame).await;
    }
    mallory.send(PeerMessage::UserInfoRequest).await;

    assert!(matches!(
        mallory.recv().await,
        PeerMessage::UserInfoResponse { .. }
    ));
}

#[tokio::test]
async fn a_flood_of_browse_requests_gets_one_answer() {
    let (_share_root, music) = support::music_share();
    let (_server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
    })
    .await;
    let mut mallory =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;

    let flood = PeerMessage::GetSharedFileList.to_frame().repeat(1000);
    mallory.send_raw(&flood).await;

    let answers = mallory.count_until_quiet(Duration::from_millis(500)).await;
    // A request that arrives after the answer went out is answered again,
    // so allow for the flood being split across reads.
    assert!((1..=2).contains(&answers), "{answers} answers");

    mallory.send(PeerMessage::GetSharedFileList).await;
    assert!(matches!(
        mallory.recv().await,
        PeerMessage::SharedFileList { .. }
    ));
}

#[tokio::test]
async fn a_flood_of_folder_requests_gets_one_answer() {
    let (_share_root, music) = support::music_share();
    let (_server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
    })
    .await;
    let mut mallory =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;

    let request = PeerMessage::FolderContentsRequest {
        token: 5,
        folder: "Music".into(),
    };
    mallory.send_raw(&request.to_frame().repeat(1000)).await;

    let answers = mallory.count_until_quiet(Duration::from_millis(500)).await;
    // A request that arrives after the answer went out is answered again,
    // so allow for the flood being split across reads.
    assert!((1..=2).contains(&answers), "{answers} answers");

    mallory.send(request).await;
    assert!(matches!(
        mallory.recv().await,
        PeerMessage::FolderContentsResponse { .. }
    ));
}

#[tokio::test]
async fn a_flood_of_user_info_requests_gets_one_answer() {
    let (_server, client) = support::logged_in(|_| {}).await;
    let mut mallory =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;

    mallory
        .send_raw(&PeerMessage::UserInfoRequest.to_frame().repeat(1000))
        .await;

    let answers = mallory.count_until_quiet(Duration::from_millis(500)).await;
    assert!((1..=2).contains(&answers), "{answers} answers");

    mallory.send(PeerMessage::UserInfoRequest).await;
    assert!(matches!(
        mallory.recv().await,
        PeerMessage::UserInfoResponse { .. }
    ));
}

#[tokio::test]
async fn requests_ignored_while_banned_are_answered_after_an_unban() {
    let (_share_root, music) = support::music_share();
    let (_server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
        settings.users.banned = vec!["mallory".into()];
    })
    .await;
    let mut mallory =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;
    let folder_request = PeerMessage::FolderContentsRequest {
        token: 5,
        folder: "Music".into(),
    };
    mallory.send(folder_request.clone()).await;
    mallory.send(PeerMessage::UserInfoRequest).await;
    assert_eq!(
        mallory.count_until_quiet(Duration::from_millis(300)).await,
        0
    );

    client.send(Command::UnbanUser("mallory".into()));
    tokio::time::sleep(Duration::from_millis(100)).await;
    mallory.send(folder_request).await;
    assert!(matches!(
        mallory.recv().await,
        PeerMessage::FolderContentsResponse { .. }
    ));
    mallory.send(PeerMessage::UserInfoRequest).await;
    assert!(matches!(
        mallory.recv().await,
        PeerMessage::UserInfoResponse { .. }
    ));
}

#[tokio::test]
async fn browsing_us_after_a_rescan_shows_the_new_files() {
    let (_share_root, music) = support::music_share();
    let (_server, mut client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music.clone()];
    })
    .await;
    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;
    bob.send(PeerMessage::GetSharedFileList).await;
    bob.recv().await;

    std::fs::write(music.join("Loose").join("fresh.mp3"), b"new").unwrap();
    client.send(Command::RescanShares);
    client.expect_shares_scanned().await;
    bob.send(PeerMessage::GetSharedFileList).await;

    let PeerMessage::SharedFileList { folders, .. } = bob.recv().await else {
        panic!("expected our file list");
    };
    let names: Vec<String> = folders
        .into_iter()
        .flat_map(|folder| folder.files)
        .map(|file| file.name)
        .collect();
    assert!(names.contains(&"fresh.mp3".to_owned()), "{names:?}");
}

fn browsed_by(event: &Event) -> Option<(String, bool, Option<String>)> {
    match event {
        Event::SharesBrowsed {
            username,
            allowed,
            folder,
        } => Some((username.clone(), *allowed, folder.clone())),
        _ => None,
    }
}

fn browse_reports_so_far(client: &mut TestClient) -> usize {
    std::iter::from_fn(|| client.events.try_recv().ok())
        .filter(|event| browsed_by(event).is_some())
        .count()
}

#[tokio::test]
async fn a_browse_session_is_reported_once_until_the_interval_passes() {
    let (_share_root, music) = support::music_share();
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        browse_report_interval: Duration::from_millis(400),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(
        server.port,
        |settings| settings.shares.folders = vec![music],
        config,
    )
    .await;
    support::log_in(&mut server, &mut client).await;
    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;

    bob.send(PeerMessage::GetSharedFileList).await;
    bob.recv().await;
    for token in 0..3 {
        bob.send(PeerMessage::FolderContentsRequest {
            token,
            folder: "Music\\Loose".into(),
        })
        .await;
        bob.recv().await;
    }

    assert_eq!(
        client.expect_event(browsed_by).await,
        ("bob".to_owned(), true, None)
    );
    assert_eq!(browse_reports_so_far(&mut client), 0);

    tokio::time::sleep(Duration::from_millis(500)).await;
    bob.send(PeerMessage::FolderContentsRequest {
        token: 9,
        folder: "Music\\Loose".into(),
    })
    .await;
    assert_eq!(
        client.expect_event(browsed_by).await,
        ("bob".to_owned(), true, Some("Music\\Loose".to_owned()))
    );
}

#[tokio::test]
async fn only_buddies_see_our_files_when_shares_are_for_buddies() {
    let (_share_root, music) = support::music_share();
    let (_server, mut client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
        settings.shares.browsable_by = BrowsePermission::Buddies;
        settings.users.buddies = vec!["carol".into()];
    })
    .await;
    let mut mallory =
        PeerStream::connect_as(client.listen_port, "mallory", ConnectionType::Peer).await;
    let mut carol = PeerStream::connect_as(client.listen_port, "carol", ConnectionType::Peer).await;

    mallory.send(PeerMessage::GetSharedFileList).await;
    assert_eq!(
        mallory.recv().await,
        PeerMessage::SharedFileList {
            folders: Vec::new(),
            private_folders: Vec::new(),
        }
    );
    assert_eq!(
        client.expect_event(browsed_by).await,
        ("mallory".to_owned(), false, None)
    );
    mallory
        .send(PeerMessage::FolderContentsRequest {
            token: 1,
            folder: "Music".into(),
        })
        .await;
    assert_eq!(
        mallory.count_until_quiet(Duration::from_millis(300)).await,
        0,
        "folder requests stay unanswered, as for banned users"
    );

    carol.send(PeerMessage::GetSharedFileList).await;
    let PeerMessage::SharedFileList { folders, .. } = carol.recv().await else {
        panic!("expected our file list");
    };
    assert!(!folders.is_empty(), "expected our folders");
    assert_eq!(
        client.expect_event(browsed_by).await,
        ("carol".to_owned(), true, None)
    );
}

#[tokio::test]
async fn nobody_sees_our_files_when_browsing_is_off_until_it_is_on_again() {
    let (_share_root, music) = support::music_share();
    let (_server, client) = support::logged_in(|settings| {
        settings.shares.folders = vec![music];
        settings.shares.browsable_by = BrowsePermission::Nobody;
        settings.users.buddies = vec!["carol".into()];
    })
    .await;
    let mut carol = PeerStream::connect_as(client.listen_port, "carol", ConnectionType::Peer).await;

    carol.send(PeerMessage::GetSharedFileList).await;
    let PeerMessage::SharedFileList { folders, .. } = carol.recv().await else {
        panic!("expected a file list");
    };
    assert!(folders.is_empty(), "{folders:?}");

    let mut settings = Settings::load(&client.paths).settings;
    settings.shares.browsable_by = BrowsePermission::Everyone;
    client.send(Command::UpdateSettings(Box::new(settings)));
    tokio::time::sleep(Duration::from_millis(100)).await;
    carol.send(PeerMessage::GetSharedFileList).await;
    let PeerMessage::SharedFileList { folders, .. } = carol.recv().await else {
        panic!("expected our file list");
    };
    assert!(!folders.is_empty(), "expected our folders");
}

#[tokio::test]
async fn browsing_while_logged_out_fails_at_once() {
    let server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;

    client.send(Command::BrowseUser("bob".into()));

    assert_eq!(
        browse_result(&mut client).await,
        Err("Not logged in to the server".to_owned())
    );
}

/// A client whose requests wait a minute, so a failure that arrives within
/// the test's timeout came from something other than the request timer.
async fn patient_client(config: slsk_core::EngineConfig) -> (FakeServer, TestClient) {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        peer_request_timeout: Duration::from_mins(1),
        ..config
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    support::log_in(&mut server, &mut client).await;
    (server, client)
}

#[tokio::test]
async fn a_connection_closing_under_a_browse_fails_it_with_the_reason() {
    let (mut server, mut client) = patient_client(support::fast_config()).await;
    let bob = FakePeer::listen().await;

    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let mut connection = bob.accept().await;
    connection.recv_init().await;
    assert_eq!(connection.recv().await, PeerMessage::GetSharedFileList);
    drop(connection);

    let reason = browse_result(&mut client).await.unwrap_err();
    assert!(
        reason.starts_with("The connection closed before the list arrived"),
        "{reason}"
    );
}

#[tokio::test]
async fn a_share_list_too_large_to_read_fails_the_browse_with_that_reason() {
    let config = slsk_core::EngineConfig {
        max_peer_message_len: 256,
        max_file_list_len: 1024,
        ..support::fast_config()
    };
    let (mut server, mut client) = patient_client(config).await;
    let bob = FakePeer::listen().await;

    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let mut connection = bob.accept().await;
    connection.recv_init().await;
    connection.recv().await;
    let folders = (0..1000)
        .map(|n| SharedFolder {
            path: format!("Bob\\{n:x}{}", n * 7919),
            files: Vec::new(),
        })
        .collect();
    connection
        .send(PeerMessage::SharedFileList {
            folders,
            private_folders: Vec::new(),
        })
        .await;

    assert_eq!(
        browse_result(&mut client).await,
        Err("Their share list is too large for Seek to read".to_owned())
    );
}

/// Browses bob once over a connection he accepts, and returns it.
async fn browse_bob_once(
    server: &mut FakeServer,
    client: &mut TestClient,
    bob: &FakePeer,
) -> PeerStream {
    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let mut connection = bob.accept().await;
    connection.recv_init().await;
    answer_browse(&mut connection).await;
    assert_eq!(browse_result(client).await, Ok(bobs_folders()));
    connection
}

async fn answer_browse(connection: &mut PeerStream) {
    assert_eq!(connection.recv().await, PeerMessage::GetSharedFileList);
    connection
        .send(PeerMessage::SharedFileList {
            folders: bobs_folders(),
            private_folders: Vec::new(),
        })
        .await;
}

#[tokio::test]
async fn a_browse_on_a_quiet_connection_that_died_is_sent_again_on_a_new_one() {
    let config = slsk_core::EngineConfig {
        stale_request_timeout: Duration::from_millis(200),
        ..support::fast_config()
    };
    let (mut server, mut client) = patient_client(config).await;
    let bob = FakePeer::listen().await;
    let mut dead = browse_bob_once(&mut server, &mut client, &bob).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    client.send(Command::BrowseUser("bob".into()));
    assert_eq!(dead.recv().await, PeerMessage::GetSharedFileList);
    server.answer_peer_address("bob", bob.port).await;
    let mut fresh = bob.accept().await;
    fresh.recv_init().await;
    answer_browse(&mut fresh).await;

    assert_eq!(browse_result(&mut client).await, Ok(bobs_folders()));
    dead.expect_closed().await;
}

#[tokio::test]
async fn a_browse_whose_reused_connection_closes_unanswered_is_sent_again() {
    let (mut server, mut client) = patient_client(support::fast_config()).await;
    let bob = FakePeer::listen().await;
    let mut old = browse_bob_once(&mut server, &mut client, &bob).await;

    client.send(Command::BrowseUser("bob".into()));
    assert_eq!(old.recv().await, PeerMessage::GetSharedFileList);
    drop(old);
    server.answer_peer_address("bob", bob.port).await;
    let mut fresh = bob.accept().await;
    fresh.recv_init().await;
    answer_browse(&mut fresh).await;

    assert_eq!(browse_result(&mut client).await, Ok(bobs_folders()));
}

#[tokio::test]
async fn asking_to_browse_a_user_twice_sends_one_request() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let bob = FakePeer::listen().await;

    client.send(Command::BrowseUser("bob".into()));
    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", bob.port).await;
    let mut connection = bob.accept().await;
    connection.recv_init().await;
    answer_browse(&mut connection).await;

    assert_eq!(browse_result(&mut client).await, Ok(bobs_folders()));
    assert_eq!(
        connection
            .count_until_quiet(Duration::from_millis(200))
            .await,
        0
    );
}

#[tokio::test]
async fn browsing_an_address_that_leads_back_to_us_fails_with_that_reason() {
    let (mut server, mut client) = patient_client(support::fast_config()).await;

    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", client.listen_port).await;

    let reason = browse_result(&mut client).await.unwrap_err();
    assert!(reason.contains("leads back to this Seek"), "{reason}");
}

#[tokio::test]
async fn reaching_ourselves_once_does_not_colour_the_next_failure() {
    let (mut server, mut client) = patient_client(support::fast_config()).await;
    client.send(Command::BrowseUser("bob".into()));
    server.answer_peer_address("bob", client.listen_port).await;
    browse_result(&mut client).await.unwrap_err();
    let carol = FakePeer::listen().await;

    client.send(Command::BrowseUser("carol".into()));
    server.answer_peer_address("carol", carol.port).await;
    let mut connection = carol.accept().await;
    connection.recv_init().await;
    connection.recv().await;
    drop(connection);

    let reason = client
        .expect_event(|event| match event {
            Event::BrowseFailed { username, reason } if username == "carol" => Some(reason.clone()),
            _ => None,
        })
        .await;
    assert!(
        reason.starts_with("The connection closed before the list arrived"),
        "{reason}"
    );
}

#[tokio::test]
async fn a_peer_neither_side_can_reach_is_blamed_on_our_listening_port() {
    let occupied = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = occupied.local_addr().unwrap().port();
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        peer_connect_timeout: Duration::from_mins(1),
        peer_request_timeout: Duration::from_mins(1),
        ..support::fast_config()
    };
    let mut client = TestClient::start_configured(
        server.port,
        |settings| settings.network.listen_port = port,
        config,
    )
    .await;
    support::log_in(&mut server, &mut client).await;

    client.send(Command::BrowseUser("bob".into()));
    let (token, _) = server.expect_connect_to_peer("bob").await;
    server.answer_peer_address("bob", 0).await;
    server.send(FromServer::CantConnectToPeer { token }).await;

    let reason = browse_result(&mut client).await.unwrap_err();
    assert!(
        reason.starts_with("Neither of you could reach the other"),
        "{reason}"
    );
    assert!(
        reason.contains(&format!("Could not listen on port {port}")),
        "{reason}"
    );
}

#[tokio::test]
async fn a_peer_browsing_before_our_shares_load_gets_them_once_loaded() {
    let share_root = tempfile::tempdir().unwrap();
    let music = share_root.path().join("Music");
    for n in 0..2000 {
        let folder = music.join(format!("Album {}", n / 20));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("track {n}.mp3")), b"not audio").unwrap();
    }
    let server = FakeServer::start().await;
    let client = TestClient::start_unscanned(
        tempfile::tempdir().unwrap(),
        server.port,
        |settings| settings.shares.folders = vec![music],
        support::fast_config(),
    )
    .await;
    let mut bob = PeerStream::connect_as(client.listen_port, "bob", ConnectionType::Peer).await;

    bob.send(PeerMessage::GetSharedFileList).await;

    let PeerMessage::SharedFileList { folders, .. } = bob.recv().await else {
        panic!("expected our file list");
    };
    let files: usize = folders.iter().map(|folder| folder.files.len()).sum();
    assert_eq!(files, 2000);
}
