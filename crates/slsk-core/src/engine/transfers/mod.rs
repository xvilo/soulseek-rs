//! Downloads and uploads. The engine keeps every transfer here and decides
//! what happens next; the bytes move in one task per transfer, which
//! reports back through the engine inbox. Each task and timer carries the
//! transfer's attempt number, so news from an attempt that was paused,
//! removed or replaced is ignored.

mod commands;
mod downloads;
mod file_stream;
mod folders;
mod local_path;
mod persist;
mod queue;
mod saving;
mod throttle;
mod uploads;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use slsk_config::settings::Limits;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;

use super::{Background, Engine};
use crate::api::{Direction, Event, Transfer, TransferId, TransferState};
use crate::stats::EngineStats;
pub(super) use local_path::download_destination;
use persist::StoredDownload;
use throttle::Throttle;

pub(super) struct Transfers {
    entries: BTreeMap<TransferId, Entry>,
    last_id: u64,
    /// `DownloadFolder` requests waiting for the folder's contents, by token.
    folder_requests: HashMap<u32, FolderRequest>,
    /// Who got the last upload slot, so the next one goes to someone else.
    last_served: Option<String>,
    download_limit: Arc<Throttle>,
    upload_limit: Arc<Throttle>,
    saving: saving::SaveState,
    /// Uploaders to ask for our queued downloads again once they're online.
    ask_when_online: BTreeSet<String>,
}

impl Transfers {
    pub fn new(limits: &Limits, stats: &EngineStats) -> Self {
        Self {
            entries: BTreeMap::new(),
            last_id: 0,
            folder_requests: HashMap::new(),
            last_served: None,
            download_limit: Arc::new(Throttle::new(
                limits.max_download_kib_s,
                Arc::clone(&stats.downloaded),
            )),
            upload_limit: Arc::new(Throttle::new(
                limits.max_upload_kib_s,
                Arc::clone(&stats.uploaded),
            )),
            saving: saving::SaveState::default(),
            ask_when_online: BTreeSet::new(),
        }
    }

    fn next_id(&mut self) -> TransferId {
        self.last_id += 1;
        TransferId(self.last_id)
    }

    fn find(
        &self,
        direction: Direction,
        username: &str,
        mut wanted: impl FnMut(&Entry) -> bool,
    ) -> Option<TransferId> {
        self.entries
            .values()
            .find(|entry| {
                entry.transfer.direction == direction
                    && entry.transfer.username == username
                    && wanted(entry)
            })
            .map(|entry| entry.transfer.id)
    }

    /// The unfinished transfer of `path` from or to `username`.
    fn find_unfinished(
        &self,
        direction: Direction,
        username: &str,
        path: &str,
    ) -> Option<TransferId> {
        self.find(direction, username, |entry| {
            entry.transfer.file.path == path && !entry.transfer.state.is_finished()
        })
    }
}

struct FolderRequest {
    username: String,
    folder: String,
}

struct Entry {
    transfer: Transfer,
    /// Downloads only: where the data goes until it is complete.
    incomplete_path: Option<PathBuf>,
    /// The token of the current attempt's `TransferRequest`.
    token: Option<u32>,
    attempt: u64,
    /// Failed attempts since data last arrived.
    failures: u32,
    /// Set when the partial data must not be kept: a new download, which
    /// may find an old file at its incomplete path, or an uploader who
    /// reports a different size.
    start_from_zero: bool,
    task: Option<Task>,
}

impl Entry {
    fn new(transfer: Transfer, incomplete_path: Option<PathBuf>) -> Self {
        Self {
            transfer,
            incomplete_path,
            token: None,
            attempt: 0,
            failures: 0,
            start_from_zero: false,
            task: None,
        }
    }

    fn is_active(&self) -> bool {
        matches!(
            self.transfer.state,
            TransferState::Connecting | TransferState::InProgress { .. }
        )
    }

    /// Only attempts that move no data count towards the retry limit, so a
    /// large file on a flaky connection still finishes.
    fn count_progress(&mut self, bytes_done: u64) {
        if bytes_done > self.transfer.bytes_done {
            self.failures = 0;
        }
    }

    /// Ends the current attempt: its task stops and its news and timers no
    /// longer count.
    fn end_attempt(&mut self) -> Option<Task> {
        self.attempt += 1;
        self.token = None;
        self.task.take()
    }
}

/// The task moving a transfer's bytes. Dropping it stops the task, which
/// closes its file and connection.
struct Task(Option<JoinHandle<()>>);

impl Task {
    fn new(handle: JoinHandle<()>) -> Self {
        Self(Some(handle))
    }

    /// Runs `after` once the task has really stopped, so it no longer
    /// holds the file.
    fn stop_then(mut self, after: impl FnOnce() + Send + 'static) {
        let Some(handle) = self.0.take() else {
            return;
        };
        handle.abort();
        tokio::spawn(async move {
            let _ = handle.await;
            let _ = tokio::task::spawn_blocking(after).await;
        });
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        if let Some(handle) = &self.0 {
            handle.abort();
        }
    }
}

#[derive(Debug)]
pub(super) enum TransferNews {
    /// An uploader opened a file connection and sent its transfer token.
    FileConnection {
        username: String,
        token: u32,
        stream: TcpStream,
    },
    /// The offset has been exchanged; data flows from `bytes_done`.
    Started {
        id: TransferId,
        attempt: u64,
        bytes_done: u64,
    },
    Progress {
        id: TransferId,
        attempt: u64,
        bytes_done: u64,
        bytes_per_sec: u64,
    },
    Finished {
        id: TransferId,
        attempt: u64,
        outcome: Result<file_stream::Done, file_stream::Failure>,
    },
    QueueLoaded(Result<Vec<StoredDownload>, String>),
    /// A file a peer asked us to upload, looked up in the shares.
    UploadChecked {
        username: String,
        filename: String,
        file: Option<(PathBuf, u64)>,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) enum TransferTimer {
    /// Ask the uploader for a download again after a failed attempt.
    Requeue {
        id: TransferId,
        attempt: u64,
    },
    /// A step of starting the transfer took too long.
    Handshake {
        id: TransferId,
        attempt: u64,
    },
    Save,
    /// A `DownloadFolder` request got no answer.
    FolderRequest {
        token: u32,
    },
}

impl Engine {
    pub(super) fn handle_transfer_news(&mut self, news: TransferNews) {
        match news {
            TransferNews::FileConnection {
                username,
                token,
                stream,
            } => self.download_connection_ready(&username, token, stream),
            TransferNews::Started {
                id,
                attempt,
                bytes_done,
            } => self.update_current(id, attempt, |transfer| {
                transfer.bytes_done = bytes_done;
                transfer.state = TransferState::InProgress { bytes_per_sec: 0 };
            }),
            TransferNews::Progress {
                id,
                attempt,
                bytes_done,
                bytes_per_sec,
            } => self.progress_made(id, attempt, bytes_done, bytes_per_sec),
            TransferNews::Finished {
                id,
                attempt,
                outcome,
            } => self.transfer_finished(id, attempt, outcome),
            TransferNews::QueueLoaded(loaded) => self.download_queue_loaded(loaded),
            TransferNews::UploadChecked {
                username,
                filename,
                file,
            } => self.upload_checked(&username, filename, file),
        }
    }

    pub(super) fn transfer_timer_fired(&mut self, timer: TransferTimer) {
        match timer {
            TransferTimer::Requeue { id, attempt } => self.requeue_due(id, attempt),
            TransferTimer::Handshake { id, attempt } => self.handshake_timed_out(id, attempt),
            TransferTimer::Save => self.save_due(),
            TransferTimer::FolderRequest { token } => self.folder_request_timed_out(token),
        }
    }

    fn transfer_finished(
        &mut self,
        id: TransferId,
        attempt: u64,
        outcome: Result<file_stream::Done, file_stream::Failure>,
    ) {
        let Some(entry) = self.current_entry(id, attempt) else {
            return;
        };
        entry.task = None;
        match entry.transfer.direction {
            Direction::Download => self.download_finished(id, outcome),
            Direction::Upload => self.upload_finished(id, outcome),
        }
    }

    fn handshake_timed_out(&mut self, id: TransferId, attempt: u64) {
        let Some(entry) = self.current_entry(id, attempt) else {
            return;
        };
        if entry.task.is_some() {
            return;
        }
        match entry.transfer.direction {
            Direction::Download => self.retry_download_later(id, "The upload did not start"),
            Direction::Upload => self.upload_failed(id, "The user did not answer"),
        }
    }

    /// The entry, if `attempt` is still its current one.
    fn current_entry(&mut self, id: TransferId, attempt: u64) -> Option<&mut Entry> {
        self.transfers
            .entries
            .get_mut(&id)
            .filter(|entry| entry.attempt == attempt)
    }

    fn update_current(&mut self, id: TransferId, attempt: u64, change: impl FnOnce(&mut Transfer)) {
        if let Some(entry) = self.current_entry(id, attempt) {
            change(&mut entry.transfer);
            self.transfer_changed(id);
        }
    }

    /// Only the front-end hears of progress. Saving the list for it would
    /// rewrite the whole file every interval while anything downloads; the
    /// next state change, or stopping the engine, saves it.
    fn progress_made(&mut self, id: TransferId, attempt: u64, bytes_done: u64, bytes_per_sec: u64) {
        if let Some(entry) = self.current_entry(id, attempt) {
            entry.count_progress(bytes_done);
            entry.transfer.bytes_done = bytes_done;
            entry.transfer.state = TransferState::InProgress { bytes_per_sec };
            let update = Event::TransferUpdated(entry.transfer.clone());
            self.emit(update);
        }
    }

    /// Tells the front-end, and saves the download list soon.
    fn transfer_changed(&mut self, id: TransferId) {
        let Some(entry) = self.transfers.entries.get(&id) else {
            return;
        };
        let direction = entry.transfer.direction;
        self.emit(Event::TransferUpdated(entry.transfer.clone()));
        match direction {
            Direction::Download => self.download_list_changed(),
            Direction::Upload => self.refresh_upload_status(),
        }
    }

    /// Settings changed: new speed limits and maybe more upload slots.
    pub(in crate::engine) fn transfer_limits_changed(&mut self) {
        let limits = &self.settings.limits;
        self.transfers
            .download_limit
            .set_limit(limits.max_download_kib_s);
        self.transfers
            .upload_limit
            .set_limit(limits.max_upload_kib_s);
        self.refresh_upload_status();
        self.start_uploads();
    }

    fn set_state(&mut self, id: TransferId, state: TransferState) {
        if let Some(entry) = self.transfers.entries.get_mut(&id) {
            entry.transfer.state = state;
            self.transfer_changed(id);
        }
    }
}

pub(super) fn send_news(
    inbox: &tokio::sync::mpsc::UnboundedSender<Background>,
    news: TransferNews,
) {
    let _ = inbox.send(Background::Transfer(news));
}
