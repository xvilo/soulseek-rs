//! What the user can do to a transfer from the transfer list.

use slsk_proto::peer::PeerMessage;

use super::Entry;
use crate::api::{Direction, Event, TransferId, TransferState};
use crate::engine::Engine;

impl Engine {
    /// Stops the transfer and keeps what was downloaded so far.
    pub(in crate::engine) fn pause_transfer(&mut self, id: TransferId) {
        let Some(entry) = self.transfers.entries.get_mut(&id) else {
            return;
        };
        if entry.transfer.state.is_finished() || entry.transfer.state == TransferState::Paused {
            return;
        }
        let was_active = entry.is_active();
        entry.end_attempt();
        entry.transfer.state = TransferState::Paused;
        if entry.transfer.direction == Direction::Upload && was_active {
            self.tell_downloader(id, |filename| PeerMessage::UploadFailed { filename });
        }
        self.transfer_changed(id);
        self.start_uploads();
    }

    /// Resume and Retry do the same: queue the transfer again from where it
    /// stopped.
    pub(in crate::engine) fn resume_transfer(&mut self, id: TransferId) {
        let Some(entry) = self.transfers.entries.get_mut(&id) else {
            return;
        };
        let stopped = matches!(
            entry.transfer.state,
            TransferState::Paused | TransferState::Failed { .. }
        );
        if !stopped {
            return;
        }
        entry.end_attempt();
        entry.failures = 0;
        entry.transfer.state = TransferState::Queued { place: None };
        let direction = entry.transfer.direction;
        self.transfer_changed(id);
        match direction {
            Direction::Download => self.request_download(id),
            Direction::Upload => self.start_uploads(),
        }
    }

    /// Stops the transfer and forgets it. A download's partial file is
    /// deleted; finished files are never touched.
    pub(in crate::engine) fn remove_transfer(&mut self, id: TransferId) {
        let Some(entry) = self.transfers.entries.remove(&id) else {
            return;
        };
        let unfinished_upload =
            entry.transfer.direction == Direction::Upload && !entry.transfer.state.is_finished();
        if unfinished_upload {
            self.send_to_peer(
                &entry.transfer.username,
                PeerMessage::UploadDenied {
                    filename: entry.transfer.file.path.clone(),
                    reason: "Cancelled".into(),
                },
            );
        }
        self.forget(entry);
        self.start_uploads();
    }

    pub(in crate::engine) fn clear_finished_transfers(&mut self) {
        let finished: Vec<TransferId> = self
            .transfers
            .entries
            .values()
            .filter(|entry| entry.transfer.state.is_finished())
            .map(|entry| entry.transfer.id)
            .collect();
        for id in finished {
            if let Some(entry) = self.transfers.entries.remove(&id) {
                self.forget(entry);
            }
        }
    }

    fn forget(&mut self, mut entry: Entry) {
        let id = entry.transfer.id;
        let leftover = (entry.transfer.direction == Direction::Download
            && entry.transfer.state != TransferState::Completed)
            .then(|| entry.incomplete_path.take())
            .flatten();
        match (entry.task.take(), leftover) {
            (Some(task), Some(path)) => task.stop_then(move || remove_quietly(&path)),
            (None, Some(path)) => {
                tokio::task::spawn_blocking(move || remove_quietly(&path));
            }
            (_, None) => {}
        }
        self.emit(Event::TransferRemoved(id));
        match entry.transfer.direction {
            Direction::Download => self.download_list_changed(),
            Direction::Upload => self.refresh_upload_status(),
        }
    }

    pub(super) fn tell_downloader(
        &mut self,
        id: TransferId,
        message: impl FnOnce(String) -> PeerMessage,
    ) {
        if let Some(entry) = self.transfers.entries.get(&id) {
            let username = entry.transfer.username.clone();
            let message = message(entry.transfer.file.path.clone());
            self.send_to_peer(&username, message);
        }
    }
}

fn remove_quietly(path: &std::path::Path) {
    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(path = %path.display(), %err, "could not delete a partial download");
    }
}
