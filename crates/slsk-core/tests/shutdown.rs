mod support;

use std::time::Duration;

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
