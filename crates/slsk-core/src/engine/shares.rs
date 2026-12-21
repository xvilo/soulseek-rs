//! Our shared folders. At startup the index is built from the on-disk cache
//! so searches are answered at once, then the folders are rescanned in the
//! background. Scanning and index lookups are blocking work and run off the
//! engine task.

use std::path::PathBuf;
use std::sync::Arc;

use slsk_proto::server::ToServer;
use slsk_shares::{ScanResult, Scanner, ShareConfig, ShareIndex, load_cache};

use super::browse::ShareListCache;
use super::{Background, Engine};
use crate::api::{Event, NoticeLevel};

/// The file in the cache folder holding the last scan.
const CACHE_FILE: &str = "shares.cache";

#[derive(Default)]
pub(super) struct Shares {
    pub index: Arc<ShareIndex>,
    /// Phrases the server forbids answering searches for.
    pub excluded_phrases: Vec<String>,
    /// Counts the indexes in use, so work done for an older one is spotted.
    pub generation: u64,
    pub share_list: ShareListCache,
    scanning: bool,
    scan_again: bool,
}

impl Shares {
    pub fn has_files(&self) -> bool {
        self.index.file_count() > 0
    }

    fn counts(&self) -> (u32, u32) {
        (
            u32::try_from(self.index.folder_count()).unwrap_or(u32::MAX),
            u32::try_from(self.index.file_count()).unwrap_or(u32::MAX),
        )
    }
}

#[derive(Debug)]
pub(super) enum SharesNews {
    CacheLoaded(Option<ShareIndex>),
    Scanned {
        index: ShareIndex,
        result: ScanResult,
    },
}

impl Engine {
    pub(super) fn load_shares(&self) {
        let cache = self.shares_cache_file();
        let inbox = self.inbox.clone();
        tokio::task::spawn_blocking(move || {
            let index = load_cache(&cache).map(|scanned| ShareIndex::build(&scanned));
            let _ = inbox.send(Background::Shares(SharesNews::CacheLoaded(index)));
        });
    }

    pub(super) fn rescan_shares(&mut self) {
        if self.shares.scanning {
            self.shares.scan_again = true;
            return;
        }
        self.shares.scanning = true;
        let scanner = Scanner::new(ShareConfig {
            folders: self.settings.shares.folders.clone(),
        });
        let cache = self.shares_cache_file();
        let inbox = self.inbox.clone();
        tokio::task::spawn_blocking(move || {
            let (shares, result) = scanner.scan_with_cache(&cache);
            let index = ShareIndex::build(&shares);
            let _ = inbox.send(Background::Shares(SharesNews::Scanned { index, result }));
        });
    }

    pub(super) fn handle_shares_news(&mut self, news: SharesNews) {
        match news {
            SharesNews::CacheLoaded(Some(index)) => {
                self.use_index(index);
                if self.settings.shares.rescan_on_start {
                    self.rescan_shares();
                }
            }
            SharesNews::CacheLoaded(None) => self.rescan_shares(),
            SharesNews::Scanned { index, result } => {
                self.shares.scanning = false;
                self.use_index(index);
                self.report_scan_problems(&result);
                if std::mem::take(&mut self.shares.scan_again) {
                    self.rescan_shares();
                }
            }
        }
    }

    fn use_index(&mut self, index: ShareIndex) {
        self.shares.index = Arc::new(index);
        self.shares.generation += 1;
        self.shares.share_list.forget_frame();
        self.shares_ready_for_browsing();
        let (folders, files) = self.shares.counts();
        self.emit(Event::SharesScanned { folders, files });
        if self.session.is_logged_in() {
            self.announce_shares();
        }
    }

    pub(super) fn announce_shares(&self) {
        let (folders, files) = self.shares.counts();
        self.send(ToServer::SharedFoldersFiles { folders, files });
    }

    fn report_scan_problems(&self, result: &ScanResult) {
        for folder in &result.offline_shares {
            self.notice(
                NoticeLevel::Warning,
                format!(
                    "The shared folder {} is not available; its files are not shared",
                    folder.display()
                ),
            );
        }
        if result.unreadable_entries > 0 {
            self.notice(
                NoticeLevel::Warning,
                format!(
                    "{} files or folders in your shares could not be read and are not shared",
                    result.unreadable_entries
                ),
            );
        }
        if let Some(error) = &result.cache_error {
            self.notice(
                NoticeLevel::Warning,
                format!("Could not save the share cache: {error}"),
            );
        }
    }

    fn shares_cache_file(&self) -> PathBuf {
        self.paths.cache_dir.join(CACHE_FILE)
    }

    /// Runs `work` against the current index on a blocking thread and
    /// delivers what it returns to the engine.
    pub(super) fn with_index(
        &self,
        work: impl FnOnce(&ShareIndex) -> Option<Background> + Send + 'static,
    ) {
        let index = Arc::clone(&self.shares.index);
        let inbox = self.inbox.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(news) = work(&index) {
                let _ = inbox.send(news);
            }
        });
    }
}
