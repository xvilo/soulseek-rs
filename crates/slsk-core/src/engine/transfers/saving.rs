//! Loading the download list at startup and saving it as it changes.
//! Saves follow state changes, spread out by `transfer_save_delay`, and the
//! list is saved once more when the engine stops, which also keeps the
//! latest progress.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::persist::{self, StoredDownload};
use super::{Entry, TransferNews, TransferTimer, send_news};
use crate::api::{Direction, Event, NoticeLevel};
use crate::engine::{Engine, Timer};

#[derive(Default)]
pub(super) struct SaveState {
    /// Nothing is saved before the old list is loaded, or the save would
    /// replace it.
    loaded: bool,
    dirty: bool,
    scheduled: bool,
    /// One write at a time, so two saves can't mix their temporary files.
    writing: Arc<Mutex<()>>,
}

impl Engine {
    pub(in crate::engine) fn load_download_queue(&self) {
        let file = self.download_queue_file();
        let inbox = self.inbox.clone();
        tokio::task::spawn_blocking(move || {
            let loaded = match std::fs::read_to_string(&file) {
                Ok(text) => persist::decode(&text).map_err(|err| {
                    let aside = file.with_extension("json.bad");
                    let _ = std::fs::rename(&file, &aside);
                    format!(
                        "The download list could not be read and was set aside as {}: {err}",
                        aside.display()
                    )
                }),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
                Err(err) => Err(format!("Could not read the download list: {err}")),
            };
            send_news(&inbox, TransferNews::QueueLoaded(loaded));
        });
    }

    pub(super) fn download_queue_loaded(&mut self, loaded: Result<Vec<StoredDownload>, String>) {
        self.transfers.saving.loaded = true;
        let stored = match loaded {
            Ok(stored) => stored,
            Err(warning) => {
                self.notice(NoticeLevel::Warning, warning);
                Vec::new()
            }
        };
        let highest = stored.iter().map(|download| download.transfer.id.0).max();
        self.transfers.last_id = self.transfers.last_id.max(highest.unwrap_or(0));
        for StoredDownload {
            mut transfer,
            incomplete_path,
        } in stored
        {
            // A download added before the list finished loading may have
            // taken this number.
            if self.transfers.entries.contains_key(&transfer.id) {
                transfer.id = self.transfers.next_id();
            }
            let id = transfer.id;
            self.emit(Event::TransferUpdated(transfer.clone()));
            self.transfers
                .entries
                .insert(id, Entry::new(transfer, Some(incomplete_path)));
        }
        self.request_queued_downloads();
        if self.transfers.saving.dirty {
            self.schedule_save();
        }
    }

    pub(super) fn download_list_changed(&mut self) {
        self.transfers.saving.dirty = true;
        self.schedule_save();
    }

    fn schedule_save(&mut self) {
        let saving = &mut self.transfers.saving;
        if saving.scheduled || !saving.loaded {
            return;
        }
        saving.scheduled = true;
        self.start_timer(
            self.config.transfer_save_delay,
            Timer::Transfer(TransferTimer::Save),
        );
    }

    pub(super) fn save_due(&mut self) {
        self.transfers.saving.scheduled = false;
        if let Some(save) = self.prepare_save() {
            tokio::task::spawn_blocking(save);
        }
    }

    /// The engine is stopping: save now and wait for it.
    pub(in crate::engine) async fn save_download_queue_now(&mut self) {
        self.transfers.saving.dirty = true;
        if let Some(save) = self.prepare_save() {
            let _ = tokio::task::spawn_blocking(save).await;
        }
    }

    fn prepare_save(&mut self) -> Option<impl FnOnce() + Send + 'static> {
        let saving = &mut self.transfers.saving;
        if !saving.loaded || !std::mem::take(&mut saving.dirty) {
            return None;
        }
        let writing = Arc::clone(&saving.writing);
        let text = persist::encode(&self.stored_downloads());
        let file = self.download_queue_file();
        Some(move || {
            let _one_at_a_time = writing.lock();
            if let Err(err) = persist::write_atomically(&file, &text) {
                tracing::warn!(path = %file.display(), %err, "could not save the download list");
            }
        })
    }

    fn stored_downloads(&self) -> Vec<StoredDownload> {
        self.transfers
            .entries
            .values()
            .filter(|entry| entry.transfer.direction == Direction::Download)
            .map(|entry| StoredDownload {
                transfer: entry.transfer.clone(),
                incomplete_path: entry.incomplete_path.clone().unwrap_or_default(),
            })
            .collect()
    }

    fn download_queue_file(&self) -> PathBuf {
        self.paths.data_dir.join(persist::FILE_NAME)
    }
}
