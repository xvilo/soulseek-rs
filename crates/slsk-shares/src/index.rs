use std::collections::HashMap;
use std::path::PathBuf;

use slsk_proto::types::{FileAttributes, FileEntry};

use crate::model::{ScannedFolder, ScannedShare, ScannedShares};
use crate::words::split_words;

mod browse;
mod search;
#[cfg(test)]
mod tests;

pub const DEFAULT_MAX_RESULTS: usize = 500;

/// Every file in the online shares, ready to answer searches, browse requests
/// and upload requests from peers.
#[derive(Debug, Default)]
pub struct ShareIndex {
    files: Vec<IndexedFile>,
    folders: Vec<IndexedFolder>,
    /// Each list holds file ids in ascending order.
    words: HashMap<String, Vec<usize>>,
    by_virtual_path: HashMap<String, usize>,
}

#[derive(Debug)]
struct IndexedFile {
    virtual_path: String,
    real_path: PathBuf,
    size: u64,
    attributes: FileAttributes,
}

#[derive(Debug)]
struct IndexedFolder {
    virtual_path: String,
    /// Files of one folder get consecutive ids.
    first_file: usize,
    file_count: usize,
}

impl ShareIndex {
    #[must_use]
    pub fn build(scanned: &ScannedShares) -> Self {
        let mut index = Self::default();
        for share in scanned.shares.iter().filter(|share| share.online) {
            for folder in &share.folders {
                index.add_folder(share, folder);
            }
        }
        index
    }

    fn add_folder(&mut self, share: &ScannedShare, folder: &ScannedFolder) {
        let mut virtual_folder = share.virtual_name.clone();
        let mut real_folder = share.root.clone();
        for part in &folder.relative_path {
            virtual_folder.push('\\');
            virtual_folder.push_str(part);
            real_folder.push(part);
        }
        self.folders.push(IndexedFolder {
            virtual_path: virtual_folder.clone(),
            first_file: self.files.len(),
            file_count: folder.files.len(),
        });
        for file in &folder.files {
            let id = self.files.len();
            let virtual_path = format!("{virtual_folder}\\{}", file.name);
            self.add_words(id, &virtual_path);
            self.by_virtual_path.insert(virtual_path.clone(), id);
            self.files.push(IndexedFile {
                virtual_path,
                real_path: real_folder.join(&file.name),
                size: file.size,
                attributes: (&file.attributes).into(),
            });
        }
    }

    fn add_words(&mut self, id: usize, virtual_path: &str) {
        for word in split_words(virtual_path) {
            let ids = self.words.entry(word).or_default();
            if ids.last() != Some(&id) {
                ids.push(id);
            }
        }
    }

    #[must_use]
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    #[must_use]
    pub fn folder_count(&self) -> usize {
        self.folders.len()
    }

    /// Maps a path a peer asked for back to the file on disk. Only exact
    /// matches of files we index are accepted, so a peer can't reach anything
    /// else with `..` or an absolute path.
    #[must_use]
    pub fn resolve(&self, virtual_path: &str) -> Option<PathBuf> {
        let id = *self.by_virtual_path.get(virtual_path)?;
        Some(self.files[id].real_path.clone())
    }

    fn entry(&self, id: usize, name: &str) -> FileEntry {
        let file = &self.files[id];
        FileEntry {
            name: name.to_string(),
            size: file.size,
            attributes: file.attributes.clone(),
        }
    }
}
