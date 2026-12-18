use std::collections::{HashMap, HashSet};
use std::fs::{self, DirEntry, Metadata};
use std::path::{Path, PathBuf};

use crate::attributes::{is_audio_file, read_attributes};
use crate::model::{ScannedFile, ScannedFolder, StoredAttributes, Timestamp};

#[derive(Debug, Default)]
pub struct WalkCounts {
    pub unreadable_entries: usize,
    pub attribute_reads: usize,
}

/// Walks one shared folder, reusing what `cached` knows about folders whose
/// mtime hasn't changed.
pub struct ShareWalker<'a> {
    root: PathBuf,
    cached: HashMap<&'a [String], &'a ScannedFolder>,
    visited: HashSet<PathBuf>,
    counts: &'a mut WalkCounts,
}

struct Entries {
    subfolders: Vec<(String, PathBuf)>,
    files: Vec<(String, PathBuf)>,
}

impl<'a> ShareWalker<'a> {
    pub fn new(root: &Path, cached: &'a [ScannedFolder], counts: &'a mut WalkCounts) -> Self {
        Self {
            root: root.to_path_buf(),
            cached: cached
                .iter()
                .map(|folder| (folder.relative_path.as_slice(), folder))
                .collect(),
            visited: HashSet::new(),
            counts,
        }
    }

    /// Folders come out depth-first with names sorted, so two scans of the
    /// same tree give the same result.
    pub fn walk(mut self) -> Vec<ScannedFolder> {
        let mut folders = Vec::new();
        if let Ok(canonical) = fs::canonicalize(&self.root) {
            self.visited.insert(canonical);
        }
        let root = self.root.clone();
        self.walk_folder(&root, &[], &mut folders);
        folders
    }

    fn walk_folder(&mut self, path: &Path, relative_path: &[String], out: &mut Vec<ScannedFolder>) {
        let Ok(metadata) = fs::metadata(path) else {
            self.counts.unreadable_entries += 1;
            return;
        };
        let Some(entries) = self.read_entries(path) else {
            self.counts.unreadable_entries += 1;
            return;
        };
        let modified = modified_time(&metadata);
        let cached = self.cached.get(relative_path).copied();
        let files = match cached {
            Some(folder) if folder.modified == modified => folder.files.clone(),
            _ => self.scan_files(&entries.files, cached),
        };
        out.push(ScannedFolder {
            relative_path: relative_path.to_vec(),
            modified,
            files,
        });

        for (name, subfolder) in entries.subfolders {
            let Ok(canonical) = fs::canonicalize(&subfolder) else {
                self.counts.unreadable_entries += 1;
                continue;
            };
            if !self.visited.insert(canonical) {
                continue;
            }
            let mut child_path = relative_path.to_vec();
            child_path.push(name);
            self.walk_folder(&subfolder, &child_path, out);
        }
    }

    fn read_entries(&mut self, path: &Path) -> Option<Entries> {
        let mut entries = Entries {
            subfolders: Vec::new(),
            files: Vec::new(),
        };
        for entry in fs::read_dir(path).ok()? {
            let Ok(entry) = entry else {
                self.counts.unreadable_entries += 1;
                continue;
            };
            let Some(name) = shareable_name(&entry) else {
                if !is_hidden(&entry) {
                    self.counts.unreadable_entries += 1;
                }
                continue;
            };
            match entry_kind(&entry) {
                Some(EntryKind::Folder) => entries.subfolders.push((name, entry.path())),
                Some(EntryKind::File) => entries.files.push((name, entry.path())),
                Some(EntryKind::Other) => {}
                None => self.counts.unreadable_entries += 1,
            }
        }
        entries.subfolders.sort();
        entries.files.sort();
        Some(entries)
    }

    fn scan_files(
        &mut self,
        files: &[(String, PathBuf)],
        cached: Option<&ScannedFolder>,
    ) -> Vec<ScannedFile> {
        let mut scanned = Vec::with_capacity(files.len());
        for (name, path) in files {
            let Ok(metadata) = fs::metadata(path) else {
                self.counts.unreadable_entries += 1;
                continue;
            };
            let size = metadata.len();
            let modified = modified_time(&metadata);
            let unchanged = cached
                .and_then(|folder| folder.files.iter().find(|file| file.name == *name))
                .filter(|file| file.size == size && file.modified == modified);
            let attributes = match unchanged {
                Some(file) => file.attributes.clone(),
                None => self.attributes_for(path),
            };
            scanned.push(ScannedFile {
                name: name.clone(),
                size,
                modified,
                attributes,
            });
        }
        scanned
    }

    fn attributes_for(&mut self, path: &Path) -> StoredAttributes {
        if !is_audio_file(path) {
            return StoredAttributes::default();
        }
        self.counts.attribute_reads += 1;
        read_attributes(path).into()
    }
}

enum EntryKind {
    Folder,
    File,
    Other,
}

/// Symlinks are followed; loops are caught by the visited set in the walker.
fn entry_kind(entry: &DirEntry) -> Option<EntryKind> {
    let file_type = entry.file_type().ok()?;
    let file_type = if file_type.is_symlink() {
        fs::metadata(entry.path()).ok()?.file_type()
    } else {
        file_type
    };
    Some(if file_type.is_dir() {
        EntryKind::Folder
    } else if file_type.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    })
}

fn is_hidden(entry: &DirEntry) -> bool {
    entry.file_name().as_encoded_bytes().starts_with(b".")
}

/// Peers see backslash-separated paths, so a name with a backslash in it
/// would turn into two path components on their side.
fn shareable_name(entry: &DirEntry) -> Option<String> {
    if is_hidden(entry) {
        return None;
    }
    let name = entry.file_name().into_string().ok()?;
    (!name.contains('\\')).then_some(name)
}

fn modified_time(metadata: &Metadata) -> Timestamp {
    metadata
        .modified()
        .map_or_else(|_| Timestamp::default(), Timestamp::from)
}
