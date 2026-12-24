//! The Rust core of Seek Remote: attaches to a `seekd` over its WebSocket,
//! keeps the shared `AppState`, and hands the iOS and Android apps plain
//! views of it through `UniFFI`. It links `slsk-model`, `slsk-remote` and
//! `slsk-demo` only, so the apps carry no Soulseek protocol or engine code.

// UniFFI hands every argument over owned, and Swift and Kotlin can't see
// Rust's must_use.
#![allow(
    clippy::needless_pass_by_value,
    clippy::must_use_candidate,
    reason = "exported through UniFFI"
)]

mod views;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use slsk_model::api::{Command, Event, RemoteFile, SearchId, TransferId};
use slsk_model::client::{Client, EventReceiver};
use slsk_model::pairing::{PairingLink, websocket_url};
use slsk_model::state::AppState;

pub use views::*;

uniffi::setup_scaffolding!();

const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum SeekError {
    /// The pairing link or address can't be used.
    #[error("{0}")]
    BadLink(String),
    /// seekd couldn't be reached, refused the token, or speaks another
    /// protocol version.
    #[error("{0}")]
    Unreachable(String),
}

/// Told when parts of the state changed. Called on a background thread;
/// apps move to their UI thread before reading the session.
#[uniffi::export(with_foreign)]
pub trait StateListener: Send + Sync {
    fn changed(&self, areas: Vec<Area>);
}

/// What a pairing link holds, for the app to show and save.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Pairing {
    pub url: String,
    pub token: String,
    pub name: Option<String>,
}

#[uniffi::export]
pub fn parse_pairing_link(link: String) -> Result<Pairing, SeekError> {
    let link = PairingLink::parse(&link).map_err(|err| SeekError::BadLink(err.to_string()))?;
    Ok(Pairing {
        url: link.url,
        token: link.token,
        name: link.name,
    })
}

/// The WebSocket URL for an address typed by hand, such as
/// `https://seek.example.com` or `nas.local:2280`.
#[uniffi::export]
pub fn websocket_url_for(address: String) -> String {
    websocket_url(&address)
}

#[derive(uniffi::Object)]
pub struct RemoteSession {
    client: Client,
    state: Arc<Mutex<AppState>>,
}

#[uniffi::export]
impl RemoteSession {
    /// Attaches to the seekd at `url` and returns once it has answered.
    /// After that the session keeps trying to reach it again whenever the
    /// connection drops.
    #[uniffi::constructor]
    pub fn connect(
        url: String,
        token: String,
        listener: Arc<dyn StateListener>,
    ) -> Result<Arc<Self>, SeekError> {
        let (client, events) = slsk_remote::connect(&url, Some(&token))
            .map_err(|err| SeekError::Unreachable(err.to_string()))?;
        Self::attach(client, events, listener)
    }

    /// A session with a pretend server behind it that makes up results,
    /// transfers and chats, so the app can be tried without a seekd. It
    /// logs in by itself.
    #[uniffi::constructor]
    pub fn demo(listener: Arc<dyn StateListener>) -> Result<Arc<Self>, SeekError> {
        let (client, events) = slsk_demo::start();
        Self::attach(client, events, listener)
    }

    /// Closes the connection. seekd and its downloads keep running.
    pub fn disconnect(&self) {
        let _ = self.client.shutdown(DISCONNECT_TIMEOUT);
    }

    pub fn connection(&self) -> Connection {
        (&self.state().connection).into()
    }

    /// Logs seekd in to the Soulseek network. The password goes to seekd,
    /// which keeps it on its own machine.
    pub fn log_in(&self, username: String, password: String) {
        self.client.send(Command::Connect { username, password });
    }

    pub fn log_out(&self) {
        self.client.send(Command::Disconnect);
    }

    pub fn search(&self, query: String) -> u32 {
        let id = self.client.search(&query);
        self.state().start_search(id, &query);
        id.0
    }

    pub fn close_search(&self, id: u32) {
        self.client.send(Command::CancelSearch(SearchId(id)));
        self.state().close_search(SearchId(id));
    }

    pub fn searches(&self) -> Vec<SearchView> {
        views::searches(&self.state())
    }

    pub fn search_results(&self, id: u32) -> Vec<ResultView> {
        self.state()
            .searches
            .iter()
            .find(|tab| tab.id == SearchId(id))
            .map_or_else(Vec::new, |tab| tab.results.iter().map(Into::into).collect())
    }

    /// Asks seekd to download one file from a search result.
    pub fn download(&self, username: String, file: FileView) {
        let file = self
            .state()
            .searches
            .iter()
            .flat_map(|tab| &tab.results)
            .find(|result| result.username == username && result.file.path == file.path)
            .map_or_else(
                || RemoteFile {
                    path: file.path.clone(),
                    size: file.size,
                    attributes: slsk_model::api::FileAttributes::default(),
                },
                |result| result.file.clone(),
            );
        self.client.send(Command::Download { username, file });
    }

    pub fn download_folder(&self, username: String, folder: String) {
        self.client
            .send(Command::DownloadFolder { username, folder });
    }

    /// Downloads first, newest first within each direction.
    pub fn transfers(&self) -> Vec<TransferView> {
        let mut transfers: Vec<TransferView> =
            self.state().transfers.values().map(Into::into).collect();
        transfers.sort_by_key(|transfer| (transfer.upload, std::cmp::Reverse(transfer.id)));
        transfers
    }

    pub fn pause_transfer(&self, id: u64) {
        self.client.send(Command::PauseTransfer(TransferId(id)));
    }

    pub fn resume_transfer(&self, id: u64) {
        self.client.send(Command::ResumeTransfer(TransferId(id)));
    }

    pub fn retry_transfer(&self, id: u64) {
        self.client.send(Command::RetryTransfer(TransferId(id)));
    }

    pub fn remove_transfer(&self, id: u64) {
        self.client.send(Command::RemoveTransfer(TransferId(id)));
    }

    pub fn clear_finished_transfers(&self) {
        self.client.send(Command::ClearFinishedTransfers);
    }

    pub fn rooms(&self) -> Vec<ChatView> {
        views::rooms(&self.state())
    }

    /// The public rooms seekd last heard of; [`RemoteSession::refresh_room_list`]
    /// asks again.
    pub fn room_list(&self) -> Vec<RoomListing> {
        self.state()
            .room_list
            .iter()
            .map(|room| RoomListing {
                name: room.name.clone(),
                user_count: room.user_count,
            })
            .collect()
    }

    pub fn refresh_room_list(&self) {
        self.client.send(Command::RefreshRoomList);
    }

    pub fn join_room(&self, room: String) {
        self.client.send(Command::JoinRoom(room));
    }

    pub fn leave_room(&self, room: String) {
        self.client.send(Command::LeaveRoom(room));
    }

    /// The room's lines, oldest first, marking them read.
    pub fn room_messages(&self, room: String) -> Vec<ChatLineView> {
        let mut state = self.state();
        state.mark_room_read(&room);
        state.rooms.get(&room).map_or_else(Vec::new, |room| {
            room.messages.iter().map(Into::into).collect()
        })
    }

    pub fn say_in_room(&self, room: String, text: String) {
        self.client.send(Command::SayInRoom { room, text });
    }

    pub fn private_chats(&self) -> Vec<ChatView> {
        views::private_chats(&self.state())
    }

    /// The conversation's lines, oldest first, marking them read.
    pub fn private_messages(&self, username: String) -> Vec<ChatLineView> {
        let mut state = self.state();
        state.mark_private_chat_read(&username);
        state
            .private_chats
            .get(&username)
            .map_or_else(Vec::new, |chat| {
                chat.messages.iter().map(Into::into).collect()
            })
    }

    pub fn send_private_message(&self, username: String, text: String) {
        self.state()
            .private_chats
            .entry(username.clone())
            .or_default();
        self.client
            .send(Command::SendPrivateMessage { username, text });
    }

    /// Notices newest last; the app shows the ones it hasn't yet.
    pub fn notices(&self) -> Vec<NoticeView> {
        self.state().notices.iter().map(Into::into).collect()
    }

    pub fn limits(&self) -> Option<LimitsView> {
        self.state().settings.as_ref().map(|settings| LimitsView {
            upload_slots: settings.limits.upload_slots,
            max_upload_kib_s: settings.limits.max_upload_kib_s,
            max_download_kib_s: settings.limits.max_download_kib_s,
        })
    }

    pub fn set_limits(&self, limits: LimitsView) {
        let Some(mut settings) = self.state().settings.clone() else {
            return;
        };
        settings.limits.upload_slots = limits.upload_slots;
        settings.limits.max_upload_kib_s = limits.max_upload_kib_s;
        settings.limits.max_download_kib_s = limits.max_download_kib_s;
        self.client
            .send(Command::UpdateSettings(Box::new(settings)));
    }
}

impl RemoteSession {
    fn attach(
        client: Client,
        mut events: EventReceiver,
        listener: Arc<dyn StateListener>,
    ) -> Result<Arc<Self>, SeekError> {
        let state = Arc::new(Mutex::new(AppState::default()));
        let shared = state.clone();
        std::thread::Builder::new()
            .name("seek-remote-events".into())
            .spawn(move || {
                while let Some(first) = events.blocking_recv() {
                    let mut areas = BTreeSet::new();
                    {
                        let mut state = lock(&shared);
                        for event in std::iter::once(first)
                            .chain(std::iter::from_fn(|| events.try_recv().ok()))
                        {
                            areas.extend(areas_of(&event));
                            state.apply(&event);
                        }
                    }
                    listener.changed(areas.into_iter().collect());
                }
            })
            .map_err(|err| SeekError::Unreachable(err.to_string()))?;
        Ok(Arc::new(Self { client, state }))
    }

    fn state(&self) -> MutexGuard<'_, AppState> {
        lock(&self.state)
    }
}

fn lock(state: &Mutex<AppState>) -> MutexGuard<'_, AppState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn areas_of(event: &Event) -> Vec<Area> {
    match event {
        Event::Connection(_) | Event::LoggedInElsewhere | Event::Port(_) | Event::PortCheck(_) => {
            vec![Area::Connection]
        }
        Event::SearchResults { .. } => vec![Area::Searches],
        Event::TransferUpdated(_) | Event::TransferRemoved(_) => vec![Area::Transfers],
        Event::PrivateMessage { .. } => vec![Area::PrivateChats],
        Event::HistoryRestored { .. } | Event::GapRecorded(_) => {
            vec![Area::Rooms, Area::PrivateChats]
        }
        Event::RoomList(_)
        | Event::RoomJoined { .. }
        | Event::RoomLeft(_)
        | Event::RoomMessage { .. }
        | Event::UserJoinedRoom { .. }
        | Event::UserLeftRoom { .. } => vec![Area::Rooms],
        Event::Notice { .. } => vec![Area::Notices],
        Event::SettingsChanged(_) | Event::SharesScanned { .. } => vec![Area::Settings],
        Event::StateReplaced(_) => vec![
            Area::Connection,
            Area::Searches,
            Area::Transfers,
            Area::Rooms,
            Area::PrivateChats,
            Area::Notices,
            Area::Settings,
        ],
        Event::BrowseResult { .. }
        | Event::BrowseFailed { .. }
        | Event::UserInfo { .. }
        | Event::UserStatus { .. }
        | Event::UserStats { .. }
        | Event::SharesBrowsed { .. } => Vec::new(),
    }
}
