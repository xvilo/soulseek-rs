//! Which events deserve a notification, and what it says. Every front-end
//! and `seekd`'s web push ask [`alert_for`], so they agree. Whether one is
//! shown also depends on what is on screen, which only a front-end knows.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::api::{ChatLine, Direction, Event, Transfer, TransferState};
use crate::chat_content::ChatContent;
use crate::settings::Notifications;
use crate::state::AppState;

/// Longer chat lines are cut, so a push stays well under the 4 KB push
/// services accept.
pub const MAX_BODY_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum AlertKind {
    Browsed,
    PrivateMessage,
    Mention,
    UploadStarted,
    DownloadFinished,
    DownloadFailed,
}

/// What clicking the notification opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum AlertTarget {
    PrivateChat(String),
    Room(String),
    Transfers { uploads: bool },
    Browse(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Alert {
    pub kind: AlertKind,
    pub title: String,
    pub body: String,
    pub target: AlertTarget,
}

/// The notification `event` calls for, judged against `state` as it was
/// before the event, since finishing a transfer is a change of state.
/// Snapshots, restored history and our own lines never notify.
#[must_use]
pub fn alert_for(state: &AppState, event: &Event) -> Option<Alert> {
    let wanted = state
        .settings
        .as_ref()
        .map_or_else(Notifications::default, |settings| settings.notifications);
    match event {
        Event::SharesBrowsed {
            username,
            allowed,
            folder,
        } if wanted.browses => Some(browsed(username, *allowed, folder.as_deref())),
        Event::PrivateMessage { username, line }
            if wanted.private_messages && line.incoming && line.is_shown() =>
        {
            Some(Alert {
                kind: AlertKind::PrivateMessage,
                title: format!("Message from {username}"),
                body: shorten(&line.plain_text()),
                target: AlertTarget::PrivateChat(username.clone()),
            })
        }
        Event::RoomMessage { room, line }
            if wanted.mentions
                && line.incoming
                && state
                    .own_username()
                    .is_some_and(|own| line_mentions(line, own)) =>
        {
            Some(Alert {
                kind: AlertKind::Mention,
                title: format!("{} mentioned you in {room}", line.username),
                body: shorten(&line.plain_text()),
                target: AlertTarget::Room(room.clone()),
            })
        }
        Event::TransferUpdated(transfer) => match transfer.direction {
            Direction::Upload if wanted.uploads => upload_started(state, transfer),
            Direction::Download if wanted.downloads => download_finished(state, transfer),
            _ => None,
        },
        _ => None,
    }
}

fn browsed(username: &str, allowed: bool, folder: Option<&str>) -> Alert {
    let (title, body) = if allowed {
        (
            format!("{username} is browsing your shares"),
            folder.map_or_else(
                || "They were sent your share list.".to_owned(),
                |folder| format!("They opened {folder}."),
            ),
        )
    } else {
        (
            format!("{username} tried to browse your shares"),
            "Your browse setting or a ban kept your files from them.".to_owned(),
        )
    };
    Alert {
        kind: AlertKind::Browsed,
        title,
        body: shorten(&body),
        target: AlertTarget::Browse(username.to_owned()),
    }
}

/// Only a user's first upload notifies: a folder queues many files at once,
/// and the rest arrive while the first is still unfinished.
fn upload_started(state: &AppState, transfer: &Transfer) -> Option<Alert> {
    if state.transfers.contains_key(&transfer.id) || transfer.state.is_finished() {
        return None;
    }
    let busy = state.transfers.values().any(|other| {
        other.direction == Direction::Upload
            && other.username == transfer.username
            && !other.state.is_finished()
    });
    (!busy).then(|| Alert {
        kind: AlertKind::UploadStarted,
        title: format!("{} queued files from you", transfer.username),
        body: shorten(transfer.file.file_name()),
        target: AlertTarget::Transfers { uploads: true },
    })
}

/// A folder notifies once, when its last file from that user finishes.
/// Transfers the engine restores at start were never unfinished here, so
/// old failures don't notify again.
fn download_finished(state: &AppState, transfer: &Transfer) -> Option<Alert> {
    let before = state.transfers.get(&transfer.id)?;
    if before.state.is_finished() || !transfer.state.is_finished() {
        return None;
    }
    let folder = transfer.file.folder();
    let siblings: Vec<&Transfer> = state
        .transfers
        .values()
        .filter(|other| {
            other.id != transfer.id
                && other.direction == Direction::Download
                && other.username == transfer.username
                && other.file.folder() == folder
        })
        .collect();
    if siblings.iter().any(|other| !other.state.is_finished()) {
        return None;
    }
    let is_failed = |state: &TransferState| matches!(state, TransferState::Failed { .. });
    let failed = siblings
        .iter()
        .filter(|other| is_failed(&other.state))
        .count()
        + usize::from(is_failed(&transfer.state));
    let total = siblings.len() + 1;
    let user = &transfer.username;
    let folder_name = folder.rsplit('\\').next().unwrap_or(folder);
    let (kind, title) = if failed == 0 {
        (AlertKind::DownloadFinished, "Download finished")
    } else {
        (AlertKind::DownloadFailed, "Download failed")
    };
    let body = match (&transfer.state, total) {
        (TransferState::Failed { reason }, 1) => {
            format!("{} from {user}: {reason}", transfer.file.file_name())
        }
        (_, 1) => format!("{} from {user}", transfer.file.file_name()),
        _ if failed == 0 => format!("{total} files in {folder_name} from {user}"),
        _ => format!("{failed} of {total} files in {folder_name} from {user} failed"),
    };
    Some(Alert {
        kind,
        title: title.to_owned(),
        body: shorten(&body),
        target: AlertTarget::Transfers { uploads: false },
    })
}

/// A reply to us counts, a reaction to something we said doesn't.
fn line_mentions(line: &ChatLine, own: &str) -> bool {
    match line.content() {
        None => mentions(&line.text, own),
        Some(ChatContent::Action(text) | ChatContent::Text(text) | ChatContent::Activity(text)) => {
            mentions(&text, own)
        }
        Some(ChatContent::Reply { to, text, .. }) => to == own || mentions(&text, own),
        Some(ChatContent::Reaction { .. } | ChatContent::Unsupported | ChatContent::Hidden) => {
            false
        }
    }
}

/// Whether `text` says `username`, ignoring case, with no letter, digit or
/// `_` right before or after it. Usernames may hold punctuation and spaces,
/// so a regex word boundary would miss `dj.bob`.
#[must_use]
pub fn mentions(text: &str, username: &str) -> bool {
    let name: Vec<char> = username.to_lowercase().chars().collect();
    if name.is_empty() {
        return false;
    }
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let is_word = |c: &char| c.is_alphanumeric() || *c == '_';
    (0..text.len().saturating_sub(name.len() - 1)).any(|start| {
        let end = start + name.len();
        text[start..end] == name[..]
            && !start
                .checked_sub(1)
                .and_then(|before| text.get(before))
                .is_some_and(is_word)
            && !text.get(end).is_some_and(is_word)
    })
}

fn shorten(text: &str) -> String {
    match text.char_indices().nth(MAX_BODY_CHARS) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    }
}

impl AlertTarget {
    /// The web UI's address for the target, written the way
    /// `formatRoute` in `web/src/router.ts` writes it.
    #[must_use]
    pub fn web_path(&self) -> String {
        match self {
            Self::PrivateChat(user) => named_path("chat", "user", user),
            Self::Room(room) => named_path("rooms", "room", room),
            Self::Browse(user) => named_path("browse", "user", user),
            Self::Transfers { uploads: false } => "/transfers".to_owned(),
            Self::Transfers { uploads: true } => "/transfers/uploads".to_owned(),
        }
    }
}

/// Browsers collapse `.` and `..` path segments, so such names go in the
/// query, as the web UI's router does.
fn named_path(page: &str, key: &str, name: &str) -> String {
    if name.is_empty() {
        format!("/{page}")
    } else if name.chars().all(|c| c == '.') {
        format!("/{page}?{key}={name}")
    } else {
        format!("/{page}/{}", encode_uri_component(name))
    }
}

/// JavaScript's `encodeURIComponent`.
fn encode_uri_component(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::api::{ChatLine, ConnectionState, RemoteFile, TransferId};
    use crate::settings::Settings;
    use crate::types::FileAttributes;

    fn logged_in() -> AppState {
        let mut state = AppState::default();
        state.apply(&Event::Connection(ConnectionState::LoggedIn {
            username: "Me".into(),
            motd: String::new(),
        }));
        state
    }

    fn line(user: &str, text: &str, incoming: bool) -> ChatLine {
        ChatLine {
            username: user.into(),
            text: text.into(),
            time: SystemTime::UNIX_EPOCH,
            incoming,
        }
    }

    fn transfer(id: u64, direction: Direction, path: &str, state: TransferState) -> Transfer {
        Transfer {
            id: TransferId(id),
            direction,
            username: "bob".into(),
            file: RemoteFile {
                path: path.into(),
                size: 1,
                attributes: FileAttributes::default(),
            },
            local_path: "/tmp/x".into(),
            bytes_done: 0,
            state,
        }
    }

    fn download(id: u64, path: &str, state: TransferState) -> Event {
        Event::TransferUpdated(transfer(id, Direction::Download, path, state))
    }

    fn failed() -> TransferState {
        TransferState::Failed {
            reason: "gone".into(),
        }
    }

    #[test]
    fn a_mention_needs_the_whole_name_in_any_case() {
        assert!(mentions("hey bob, look", "Bob"));
        assert!(mentions("BOB", "bob"));
        assert!(mentions("ask dj.bob!", "dj.bob"));
        assert!(mentions("(bob)", "bob"));
        assert!(!mentions("bobby is here", "bob"));
        assert!(!mentions("ask jimbob", "bob"));
        assert!(!mentions("bob_2 said", "bob"));
        assert!(!mentions("ébob", "bob"));
        assert!(!mentions("anything", ""));
        assert!(mentions("bob", "bob"));
    }

    #[test]
    fn incoming_private_messages_notify_and_our_own_do_not() {
        let state = logged_in();
        let alert = alert_for(
            &state,
            &Event::PrivateMessage {
                username: "erin".into(),
                line: line("erin", "hi", true),
            },
        )
        .unwrap();
        assert_eq!(alert.kind, AlertKind::PrivateMessage);
        assert_eq!(alert.target, AlertTarget::PrivateChat("erin".into()));
        assert_eq!(
            alert_for(
                &state,
                &Event::PrivateMessage {
                    username: "erin".into(),
                    line: line("Me", "hi", false),
                },
            ),
            None
        );
    }

    #[test]
    fn room_lines_notify_only_when_they_say_our_name() {
        let state = logged_in();
        let said = |text: &str| Event::RoomMessage {
            room: "jazz".into(),
            line: line("carol", text, true),
        };
        let alert = alert_for(&state, &said("hey me, listen")).unwrap();
        assert_eq!(alert.title, "carol mentioned you in jazz");
        assert_eq!(alert.target, AlertTarget::Room("jazz".into()));
        assert_eq!(alert_for(&state, &said("meet you there")), None);
        let alert = alert_for(&state, &said("/me waves at me")).unwrap();
        assert_eq!(alert.body, "*waves at me*");
        assert_eq!(alert_for(&state, &said("/me waves")), None);
        assert_eq!(
            alert_for(&AppState::default(), &said("hey me")),
            None,
            "offline we have no name"
        );
    }

    #[test]
    fn turned_off_kinds_stay_quiet() {
        let mut settings = Settings::default();
        settings.notifications.private_messages = false;
        settings.notifications.browses = false;
        let mut state = logged_in();
        state.apply(&Event::SettingsChanged(Box::new(settings)));
        let message = Event::PrivateMessage {
            username: "erin".into(),
            line: line("erin", "hi", true),
        };
        let browse = Event::SharesBrowsed {
            username: "erin".into(),
            allowed: true,
            folder: None,
        };
        assert_eq!(alert_for(&state, &message), None);
        assert_eq!(alert_for(&state, &browse), None);
    }

    #[test]
    fn browses_say_whether_they_were_allowed() {
        let state = logged_in();
        let allowed = alert_for(
            &state,
            &Event::SharesBrowsed {
                username: "bob".into(),
                allowed: true,
                folder: Some("Music\\Jazz".into()),
            },
        )
        .unwrap();
        assert_eq!(allowed.title, "bob is browsing your shares");
        assert_eq!(allowed.body, "They opened Music\\Jazz.");
        let refused = alert_for(
            &state,
            &Event::SharesBrowsed {
                username: "bob".into(),
                allowed: false,
                folder: None,
            },
        )
        .unwrap();
        assert_eq!(refused.title, "bob tried to browse your shares");
        assert_eq!(refused.target, AlertTarget::Browse("bob".into()));
    }

    #[test]
    fn a_folder_of_downloads_notifies_once_when_its_last_file_ends() {
        let mut state = logged_in();
        for id in 1..=3 {
            state.apply(&download(
                id,
                &format!("Music\\Air\\0{id}.mp3"),
                TransferState::Connecting,
            ));
        }
        let first = download(1, "Music\\Air\\01.mp3", TransferState::Completed);
        assert_eq!(alert_for(&state, &first), None);
        state.apply(&first);
        let second = download(2, "Music\\Air\\02.mp3", failed());
        assert_eq!(alert_for(&state, &second), None);
        state.apply(&second);
        let last = alert_for(
            &state,
            &download(3, "Music\\Air\\03.mp3", TransferState::Completed),
        )
        .unwrap();
        assert_eq!(last.kind, AlertKind::DownloadFailed);
        assert_eq!(last.body, "1 of 3 files in Air from bob failed");
    }

    #[test]
    fn a_single_download_says_its_file_and_why_it_failed() {
        let mut state = logged_in();
        state.apply(&download(1, "Music\\a.mp3", TransferState::Connecting));
        let done = alert_for(
            &state,
            &download(1, "Music\\a.mp3", TransferState::Completed),
        )
        .unwrap();
        assert_eq!(done.kind, AlertKind::DownloadFinished);
        assert_eq!(done.body, "a.mp3 from bob");
        let failure = alert_for(&state, &download(1, "Music\\a.mp3", failed())).unwrap();
        assert_eq!(failure.body, "a.mp3 from bob: gone");
    }

    #[test]
    fn restored_or_repeated_finished_downloads_do_not_notify() {
        let mut state = logged_in();
        let restored = download(1, "Music\\a.mp3", failed());
        assert_eq!(alert_for(&state, &restored), None);
        state.apply(&restored);
        assert_eq!(alert_for(&state, &restored), None);
    }

    #[test]
    fn only_the_first_of_a_users_uploads_notifies_and_only_when_asked_for() {
        let mut settings = Settings::default();
        settings.notifications.uploads = true;
        let mut state = logged_in();
        let upload = |id| {
            Event::TransferUpdated(transfer(
                id,
                Direction::Upload,
                "Music\\a.mp3",
                TransferState::Queued { place: None },
            ))
        };
        assert_eq!(alert_for(&state, &upload(1)), None, "off by default");
        state.apply(&Event::SettingsChanged(Box::new(settings)));
        let alert = alert_for(&state, &upload(1)).unwrap();
        assert_eq!(alert.title, "bob queued files from you");
        assert_eq!(alert.target, AlertTarget::Transfers { uploads: true });
        state.apply(&upload(1));
        assert_eq!(alert_for(&state, &upload(2)), None);
    }

    #[test]
    fn long_lines_are_cut() {
        let state = logged_in();
        let long = "x".repeat(MAX_BODY_CHARS + 50);
        let alert = alert_for(
            &state,
            &Event::PrivateMessage {
                username: "erin".into(),
                line: line("erin", &long, true),
            },
        )
        .unwrap();
        assert_eq!(alert.body.chars().count(), MAX_BODY_CHARS + 1);
    }

    #[test]
    fn web_paths_match_the_web_uis_router() {
        assert_eq!(
            AlertTarget::PrivateChat("dj bob/2".into()).web_path(),
            "/chat/dj%20bob%2F2"
        );
        assert_eq!(AlertTarget::Room("..".into()).web_path(), "/rooms?room=..");
        assert_eq!(
            AlertTarget::Browse("é#".into()).web_path(),
            "/browse/%C3%A9%23"
        );
        assert_eq!(
            AlertTarget::Transfers { uploads: true }.web_path(),
            "/transfers/uploads"
        );
    }
}
