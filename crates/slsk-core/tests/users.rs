mod support;

use slsk_config::paths::Paths;
use slsk_config::settings::Settings;
use slsk_config::settings::SettingsFiles;
use slsk_core::Client;
use slsk_core::api::{Command, Event, NoticeLevel};
use slsk_proto::server::{FromServer, ToServer};
use slsk_proto::types::{UserStats, UserStatus};
use support::{FakeServer, TestClient};

async fn next_settings(client: &mut TestClient) -> Settings {
    client
        .expect_event(|event| match event {
            Event::SettingsChanged(settings) => Some((**settings).clone()),
            _ => None,
        })
        .await
}

#[tokio::test]
async fn added_buddy_is_saved_and_watched() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    client.send(Command::AddBuddy("bob".into()));
    assert_eq!(next_settings(&mut client).await.users.buddies, ["bob"]);
    server
        .expect_message(ToServer::WatchUser {
            username: "bob".into(),
        })
        .await;
    assert_eq!(
        Settings::load(&client.paths).settings.users.buddies,
        ["bob"]
    );

    client.send(Command::AddBuddy("bob".into()));
    client.send(Command::IgnoreUser("troll".into()));
    let settings = next_settings(&mut client).await;
    assert_eq!(settings.users.buddies, ["bob"]);
    assert_eq!(settings.users.ignored, ["troll"]);
}

#[tokio::test]
async fn user_lists_can_be_edited_offline() {
    let server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;

    client.send(Command::BanUser("mallory".into()));
    assert_eq!(next_settings(&mut client).await.users.banned, ["mallory"]);
    client.send(Command::IgnoreUser("troll".into()));
    assert_eq!(next_settings(&mut client).await.users.ignored, ["troll"]);
    client.send(Command::AddBuddy("bob".into()));
    assert_eq!(next_settings(&mut client).await.users.buddies, ["bob"]);

    client.send(Command::UnbanUser("mallory".into()));
    client.send(Command::UnignoreUser("troll".into()));
    client.send(Command::RemoveBuddy("bob".into()));
    for _ in 0..3 {
        next_settings(&mut client).await;
    }
    let users = Settings::load(&client.paths).settings.users;
    assert!(users.banned.is_empty() && users.ignored.is_empty() && users.buddies.is_empty());
}

#[tokio::test]
async fn ignoring_a_user_hides_their_messages() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;

    client.send(Command::IgnoreUser("troll".into()));
    next_settings(&mut client).await;
    for (id, username) in [(1, "troll"), (2, "alice")] {
        server
            .send(FromServer::PrivateMessage {
                id,
                timestamp: 0,
                username: username.into(),
                message: "hi".into(),
                is_new: true,
            })
            .await;
    }
    let sender = client
        .expect_event(|event| match event {
            Event::PrivateMessage { username, .. } => Some(username.clone()),
            _ => None,
        })
        .await;
    assert_eq!(sender, "alice");
}

#[tokio::test]
async fn watched_user_reports_status_and_stats() {
    let (mut server, mut client) = support::logged_in(|_| {}).await;
    let stats = UserStats {
        avg_speed: 100,
        files: 5,
        ..UserStats::default()
    };

    client.send(Command::WatchUser("bob".into()));
    server
        .expect_message(ToServer::WatchUser {
            username: "bob".into(),
        })
        .await;
    server
        .expect_message(ToServer::GetUserStatus {
            username: "bob".into(),
        })
        .await;
    server
        .send(FromServer::WatchUserReply {
            username: "bob".into(),
            stats: Some((UserStatus::Online, stats)),
        })
        .await;
    server
        .send(FromServer::UserStatusUpdate {
            username: "bob".into(),
            status: UserStatus::Away,
            privileged: true,
        })
        .await;

    assert_eq!(
        client.next_event().await,
        Event::UserStats {
            username: "bob".into(),
            stats,
        }
    );
    assert_eq!(
        client.next_event().await,
        Event::UserStatus {
            username: "bob".into(),
            status: UserStatus::Away,
            privileged: true,
        }
    );
}

#[tokio::test]
async fn away_sets_our_status() {
    let (mut server, client) = support::logged_in(|_| {}).await;

    client.send(Command::SetAway(true));
    server
        .expect_message(ToServer::SetStatus {
            status: UserStatus::Away,
        })
        .await;
}

#[tokio::test]
async fn updated_settings_are_checked_and_saved() {
    let server = FakeServer::start().await;
    let mut client = TestClient::start(&server).await;
    let mut settings = Settings::load(&client.paths).settings;
    settings.appearance.font_scale = 9.0;
    settings.account.username = "me".into();

    client.send(Command::UpdateSettings(Box::new(settings)));

    let applied = next_settings(&mut client).await;
    assert!((applied.appearance.font_scale - 1.5).abs() < f32::EPSILON);
    assert_eq!(Settings::load(&client.paths).settings, applied);
}

#[tokio::test]
async fn broken_settings_file_raises_a_warning() {
    let root = tempfile::tempdir().unwrap();
    let paths = Paths::under(root.path());
    paths.ensure_dirs().unwrap();
    std::fs::write(paths.settings_file(), "not = [valid").unwrap();

    let (_client, mut events) = Client::start_with(paths, support::fast_config());

    assert!(matches!(
        events.recv().await,
        Some(Event::SettingsChanged(_))
    ));
    assert!(matches!(
        events.recv().await,
        Some(Event::Notice {
            level: NoticeLevel::Warning,
            ..
        })
    ));
}
