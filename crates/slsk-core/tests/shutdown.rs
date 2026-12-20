mod support;

use std::time::Duration;

use slsk_config::settings::SettingsFiles;
use slsk_core::Client;
use slsk_core::api::{Command, Event, RemoteFile};
use slsk_proto::types::FileAttributes;
use support::fake_server::FakeServer;
use support::{TestClient, fast_config, log_in};

#[tokio::test]
async fn shutdown_saves_the_download_queue_before_returning() {
    let mut server = FakeServer::start().await;
    let config = slsk_core::EngineConfig {
        transfer_save_delay: Duration::from_secs(60),
        ..fast_config()
    };
    let mut client = TestClient::start_configured(server.port, |_| {}, config).await;
    log_in(&mut server, &mut client).await;

    client.send(Command::Download {
        username: "alice".into(),
        file: RemoteFile {
            path: "Music\\Album\\01 Song.flac".into(),
            size: 1234,
            attributes: FileAttributes::default(),
        },
    });
    client
        .expect_event(|event| match event {
            Event::TransferUpdated(transfer) => Some(transfer.id),
            _ => None,
        })
        .await;

    let engine = client.client.clone();
    let finished = tokio::task::spawn_blocking(move || engine.shutdown(Duration::from_secs(5)))
        .await
        .unwrap();
    assert!(finished, "the engine did not stop in time");

    let saved = std::fs::read_to_string(client.paths.data_dir.join("transfers.json")).unwrap();
    assert!(saved.contains("01 Song.flac"), "{saved}");
}

#[test]
fn shutdown_on_a_detached_client_sends_the_command() {
    let mut detached = Client::detached();
    assert!(detached.client.shutdown(Duration::from_millis(10)));
    assert_eq!(detached.commands.try_recv().unwrap(), Command::Shutdown);
}

#[cfg(unix)]
#[tokio::test]
async fn shutdown_does_not_wait_for_share_work_that_is_stuck() {
    use slsk_config::paths::Paths;
    use slsk_config::settings::Settings;
    use support::free_port;

    let root = tempfile::tempdir().unwrap();
    let paths = Paths::under(root.path());
    paths.ensure_dirs().unwrap();
    let mut settings = Settings::default_for(&paths);
    settings.network.listen_port = free_port();
    settings.save(&paths).unwrap();
    // Reading a FIFO blocks until something writes to it, like a share
    // cache on a disk that stopped answering.
    let cache = paths.cache_dir.join("shares.cache");
    let made = std::process::Command::new("mkfifo")
        .arg(&cache)
        .status()
        .unwrap();
    assert!(made.success());
    let (client, mut events) = slsk_core::start_engine_with(paths, fast_config());
    assert!(matches!(
        events.recv().await,
        Some(Event::SettingsChanged(_))
    ));
    tokio::time::sleep(Duration::from_millis(200)).await;

    let finished = tokio::task::spawn_blocking(move || client.shutdown(Duration::from_secs(2)))
        .await
        .unwrap();

    // Opening the other end lets the stuck read finish. It is done on a
    // thread of its own because it blocks if the read never started.
    std::thread::spawn(move || drop(std::fs::OpenOptions::new().write(true).open(cache)));
    assert!(finished, "shutdown waited for the stuck share work");
}
