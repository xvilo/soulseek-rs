//! Writes the events the web UI's reducer is tested against, the state
//! `AppState::apply` builds from them and the alert each event calls for, so
//! the web UI's copies can't drift apart. Run with `UPDATE_WEB_FIXTURE=1`
//! after changing either.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use slsk_model::alert::{Alert, alert_for};
use slsk_model::api::*;
use slsk_model::settings::Settings;
use slsk_model::state::AppState;

#[derive(Serialize)]
#[serde(tag = "op")]
enum Step {
    #[serde(rename = "event")]
    Event { event: Event },
    #[serde(rename = "start_search")]
    StartSearch { id: SearchId, query: String },
    #[serde(rename = "start_browse")]
    StartBrowse { username: String },
}

#[derive(Serialize)]
struct Fixture {
    steps: Vec<Step>,
    expected: AppState,
    /// For each step, the alert it calls for and the web UI path it opens.
    alerts: Vec<Option<ExpectedAlert>>,
}

#[derive(Serialize)]
struct ExpectedAlert {
    alert: Alert,
    path: String,
}

fn file(path: &str) -> RemoteFile {
    RemoteFile {
        path: path.into(),
        size: 4_000_000,
        attributes: FileAttributes {
            bitrate: Some(320),
            duration_secs: Some(200),
            vbr: Some(false),
            sample_rate: None,
            bit_depth: None,
        },
    }
}

fn line(username: &str, text: &str, ms: u64, incoming: bool) -> ChatLine {
    ChatLine {
        username: username.into(),
        text: text.into(),
        time: SystemTime::UNIX_EPOCH + Duration::from_millis(ms),
        incoming,
    }
}

fn gap(from_ms: u64, to_ms: u64, reason: GapReason) -> Gap {
    Gap {
        from: SystemTime::UNIX_EPOCH + Duration::from_millis(from_ms),
        to: SystemTime::UNIX_EPOCH + Duration::from_millis(to_ms),
        reason,
    }
}

fn member(username: &str) -> RoomMember {
    RoomMember {
        username: username.into(),
        status: UserStatus::Online,
        stats: UserStats {
            avg_speed: 100,
            upload_num: 1,
            unknown: 0,
            files: 10,
            dirs: 2,
        },
    }
}

fn transfer(id: u64, state: TransferState) -> Transfer {
    Transfer {
        id: TransferId(id),
        direction: if id.is_multiple_of(2) {
            Direction::Upload
        } else {
            Direction::Download
        },
        username: "bob".into(),
        file: file("Music\\Air\\01.mp3"),
        local_path: "/downloads/01.mp3".into(),
        bytes_done: 1000 * id,
        state,
    }
}

fn steps() -> Vec<Step> {
    let event = |event| Step::Event { event };
    let mut shared = AppState::default();
    shared.apply(&Event::TransferUpdated(transfer(
        9,
        TransferState::Completed,
    )));
    shared.apply(&Event::RoomList(vec![RoomSummary {
        name: "lounge".into(),
        user_count: 3,
        private: false,
    }]));
    shared.apply(&Event::RoomMessage {
        room: "lounge".into(),
        line: line("carol", "from the daemon", 50, true),
    });
    // The front-end has the first lines of these, so only the later
    // incoming ones count as unread after the snapshot.
    for line in [
        line("carol", "hey", 30, true),
        line("carol", "later", 35, true),
    ] {
        shared.apply(&Event::RoomMessage {
            room: "nicotine".into(),
            line,
        });
    }
    for (username, line) in [
        ("erin", line("erin", "hello", 10, true)),
        ("erin", line("me", "hi", 20, false)),
        ("erin", line("erin", "again", 40, true)),
        ("erin", line("me", "ok", 45, false)),
        ("frank", line("frank", "new", 5, true)),
    ] {
        shared.apply(&Event::PrivateMessage {
            username: username.into(),
            line,
        });
    }
    let mut settings = Settings::default();
    settings.notifications.uploads = true;
    vec![
        event(Event::SettingsChanged(Box::new(settings))),
        event(Event::Connection(ConnectionState::Connecting)),
        event(Event::LoggedInElsewhere),
        event(Event::Connection(ConnectionState::Connecting)),
        event(Event::Connection(ConnectionState::LoggedIn {
            username: "me".into(),
            motd: "welcome".into(),
        })),
        event(Event::SharesBrowsed {
            username: "dj bob/2".into(),
            allowed: false,
            folder: None,
        }),
        event(Event::SharesBrowsed {
            username: "..".into(),
            allowed: true,
            folder: Some("Music\\Air".into()),
        }),
        event(Event::Port(PortStatus::Mapped {
            external_port: 2234,
        })),
        event(Event::PortCheck(Some(PortCheck::Checking))),
        event(Event::PortCheck(None)),
        event(Event::PortCheck(Some(PortCheck::Closed {
            port: 2234,
            checked_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1),
        }))),
        Step::StartSearch {
            id: SearchId(1),
            query: "air".into(),
        },
        event(Event::SearchResults {
            id: SearchId(1),
            results: vec![SearchResult {
                username: "bob".into(),
                file: file("Music\\Air\\01.mp3"),
                slot_free: true,
                avg_speed: 5000,
                queue_length: 0,
            }],
        }),
        event(Event::SearchResults {
            id: SearchId(2),
            results: Vec::new(),
        }),
        event(Event::TransferUpdated(transfer(
            1,
            TransferState::Queued { place: Some(3) },
        ))),
        event(Event::TransferUpdated(transfer(
            1,
            TransferState::InProgress {
                bytes_per_sec: 1200,
            },
        ))),
        event(Event::TransferUpdated(transfer(
            1,
            TransferState::Completed,
        ))),
        event(Event::TransferUpdated(transfer(
            1,
            TransferState::Completed,
        ))),
        event(Event::TransferUpdated(transfer(2, TransferState::Paused))),
        event(Event::TransferUpdated(transfer(
            4,
            TransferState::Queued { place: None },
        ))),
        event(Event::TransferUpdated(transfer(
            3,
            TransferState::Failed {
                reason: "gone".into(),
            },
        ))),
        event(Event::TransferRemoved(TransferId(3))),
        Step::StartBrowse {
            username: "bob".into(),
        },
        event(Event::BrowseResult {
            username: "bob".into(),
            folders: vec![SharedFolder {
                path: "Music\\Air".into(),
                files: vec![FileEntry {
                    name: "01.mp3".into(),
                    size: 4_000_000,
                    attributes: FileAttributes::default(),
                }],
            }],
        }),
        event(Event::BrowseFailed {
            username: "dave".into(),
            reason: "offline".into(),
        }),
        event(Event::UserInfo {
            username: "bob".into(),
            info: UserInfo {
                description: "hi".into(),
                picture: Some(vec![1, 2, 3]),
                upload_slots: 2,
                queue_size: 0,
                slots_free: true,
            },
        }),
        event(Event::UserStatus {
            username: "bob".into(),
            status: UserStatus::Away,
            privileged: true,
        }),
        event(Event::UserStats {
            username: "bob".into(),
            stats: member("bob").stats,
        }),
        event(Event::UserStats {
            username: "erin".into(),
            stats: member("erin").stats,
        }),
        event(Event::PrivateMessage {
            username: "erin".into(),
            line: line("erin", "hello", 10, true),
        }),
        event(Event::PrivateMessage {
            username: "erin".into(),
            line: line("me", "hi", 20, false),
        }),
        event(Event::RoomList(vec![RoomSummary {
            name: "nicotine".into(),
            user_count: 12,
            private: true,
        }])),
        event(Event::RoomJoined {
            room: "nicotine".into(),
            members: vec![member("carol"), member("dave")],
        }),
        event(Event::UserJoinedRoom {
            room: "nicotine".into(),
            member: member("erin"),
        }),
        event(Event::UserJoinedRoom {
            room: "nicotine".into(),
            member: member("carol"),
        }),
        event(Event::UserLeftRoom {
            room: "nicotine".into(),
            username: "dave".into(),
        }),
        event(Event::RoomMessage {
            room: "nicotine".into(),
            line: line("carol", "hey", 30, true),
        }),
        event(Event::RoomMessage {
            room: "nicotine".into(),
            line: line("carol", "ME, are you there?", 31, true),
        }),
        event(Event::RoomMessage {
            room: "nicotine".into(),
            line: line("carol", "memes for me_too", 32, true),
        }),
        event(Event::RoomMessage {
            room: "nicotine".into(),
            line: line("me", "yes me", 33, false),
        }),
        event(Event::RoomJoined {
            room: "old".into(),
            members: vec![member("x")],
        }),
        event(Event::RoomLeft("old".into())),
        event(Event::SharesScanned {
            folders: 4,
            files: 120,
        }),
        event(Event::Notice {
            level: NoticeLevel::Warning,
            text: "careful".into(),
        }),
        event(Event::Connection(ConnectionState::Reconnecting {
            retry_in_secs: 5,
            reason: "dropped".into(),
        })),
        event(Event::Connection(ConnectionState::Disconnected {
            reason: Some("bye".into()),
        })),
        event(Event::StateReplaced(Box::new(shared.shared()))),
        event(Event::Notice {
            level: NoticeLevel::Error,
            text: "after the snapshot".into(),
        }),
        event(Event::HistoryRestored {
            rooms: [
                (
                    "nicotine".into(),
                    vec![line("carol", "before the restart", 1, true)],
                ),
                ("quiet".into(), Vec::new()),
            ]
            .into(),
            private_chats: [
                ("erin".into(), vec![line("me", "long ago", 2, false)]),
                ("gina".into(), vec![line("gina", "are you there", 3, true)]),
            ]
            .into(),
            gaps: vec![gap(60, 70, GapReason::DaemonDown)],
        }),
        event(Event::GapRecorded(gap(
            25,
            28,
            GapReason::ServerDisconnected,
        ))),
        event(Event::GapRecorded(gap(60, 70, GapReason::DaemonDown))),
        event(Event::RoomJoined {
            room: "quiet".into(),
            members: vec![member("carol")],
        }),
        event(Event::RoomMessage {
            room: "quiet".into(),
            line: line(
                "carol",
                "!SS1!eNqrVipQsqpWylayUspIzcnJV9JRSixTsrI0qdVRAtKGOkolQCmlWgDnuArB",
                80,
                true,
            ),
        }),
        event(Event::RoomMessage {
            room: "quiet".into(),
            line: line(
                "carol",
                "!SS1!eNqrVipTsjLUUSpRslKqTC3WUSjJyCxWyM9LVdJRKlKyqlYqBUrkgngVQEZiXqVCemlmSqq9Um0tAPf7EW8=",
                80,
                true,
            ),
        }),
        event(Event::RoomMessage {
            room: "quiet".into(),
            line: line(
                "carol",
                "!SS1!eNqrVipTsjLUUSpRslJS0lEqSlWyqlbKBnJyU2sMDI2ME5OSU4DiQGGlD/Mn9irV1gIAT2YOxA==",
                80,
                true,
            ),
        }),
        event(Event::RoomMessage {
            room: "quiet".into(),
            line: line("carol", "/me waves at me", 80, true),
        }),
        event(Event::RoomMessage {
            room: "quiet".into(),
            line: line(
                "carol",
                "!SS1!eNqrVipTsjLUUSpRslJS0lEqULKqVsoGsgvyc3L08lLLgWKFQG5uqr1SbS0ADBoMXg==",
                80,
                true,
            ),
        }),
        event(Event::PrivateMessage {
            username: "gina".into(),
            line: line(
                "gina",
                "!SS1!eNqrVipQsqpWylayUspIzcnJV9JRSixTsrI0qdVRAtKGOkolQCmlWgDnuArB",
                81,
                true,
            ),
        }),
        event(Event::PrivateMessage {
            username: "gina".into(),
            line: line(
                "gina",
                "!SS1!eNqrVipQsqpWylayUkrP1ctLLVfSUUoHcgotTdKNCyosgdwyIDc5Py8vNbnEBMhNBnLLlWrB4oY6SiVArlItAMuWE0M=",
                81,
                true,
            ),
        }),
        event(Event::PrivateMessage {
            username: "gina".into(),
            line: line("gina", "/me waves", 82, true),
        }),
        event(Event::UserInfoFailed {
            username: "carol".into(),
            reason: "The user did not answer in time".into(),
        }),
        event(Event::UserInfoFailed {
            username: "gina".into(),
            reason: "offline".into(),
        }),
        event(Event::UserInfo {
            username: "gina".into(),
            info: UserInfo {
                description: "hi".into(),
                picture: None,
                upload_slots: 2,
                queue_size: 0,
                slots_free: true,
            },
        }),
    ]
}

fn build() -> Fixture {
    let steps = steps();
    let mut state = AppState::default();
    let mut alerts = Vec::new();
    for step in &steps {
        let mut alert = None;
        match step {
            Step::Event { event } => {
                alert = alert_for(&state, event).map(|alert| ExpectedAlert {
                    path: alert.target.web_path(),
                    alert,
                });
                state.apply(event);
            }
            Step::StartSearch { id, query } => state.start_search(*id, query),
            Step::StartBrowse { username } => state.start_browse(username),
        }
        alerts.push(alert);
    }
    Fixture {
        steps,
        expected: state,
        alerts,
    }
}

#[test]
fn the_web_fixture_matches_the_rust_reducer() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/src/api/fixtures/golden.json");
    let fresh = serde_json::to_value(build()).unwrap();
    if std::env::var_os("UPDATE_WEB_FIXTURE").is_some() {
        let text = serde_json::to_string_pretty(&fresh).unwrap() + "\n";
        std::fs::write(&path, text).unwrap();
        return;
    }
    let text = std::fs::read_to_string(&path)
        .expect("web/src/api/fixtures/golden.json is missing; run with UPDATE_WEB_FIXTURE=1");
    let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        stored == fresh,
        "web/src/api/fixtures/golden.json is out of date; run this test with UPDATE_WEB_FIXTURE=1"
    );
}
