use std::fs;
use std::path::{Path, PathBuf};

use crate::cache::{load_cache, save_cache};
use crate::model::{ScannedShare, ScannedShares};
use crate::virtual_root::virtual_root_names;
use crate::walk::{ShareWalker, WalkCounts};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShareConfig {
    pub folders: Vec<PathBuf>,
}

/// What a scan found. Counts cover online shares only, since those are what
/// we announce to the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanResult {
    pub folders: usize,
    pub files: usize,
    pub offline_shares: Vec<PathBuf>,
    /// Files and folders skipped because they couldn't be read, or have names
    /// we can't share (not UTF-8, or containing a backslash).
    pub unreadable_entries: usize,
    /// Audio files opened to read their attributes; cached files don't count.
    pub attribute_reads: usize,
    /// Set when [`Scanner::scan_with_cache`] couldn't write the cache. The
    /// scan itself is still good; the next one just can't reuse it.
    pub cache_error: Option<String>,
}

pub struct Scanner {
    config: ShareConfig,
}

impl Scanner {
    #[must_use]
    pub fn new(config: ShareConfig) -> Self {
        Self { config }
    }

    /// A folder whose mtime matches `previous` keeps its cached files without
    /// a stat or tag read per file; that is what makes rescanning a large,
    /// unchanged share cheap.
    #[must_use]
    pub fn scan(&self, previous: Option<&ScannedShares>) -> (ScannedShares, ScanResult) {
        let names = virtual_root_names(&self.config.folders);
        let mut counts = WalkCounts::default();
        let mut result = ScanResult::default();
        let mut shares = Vec::with_capacity(names.len());
        for (root, virtual_name) in self.config.folders.iter().zip(names) {
            let cached = previous
                .and_then(|previous| previous.shares.iter().find(|share| share.root == *root));
            let share = scan_share(root, virtual_name, cached, &mut counts);
            if share.online {
                result.folders += share.folders.len();
                result.files += share
                    .folders
                    .iter()
                    .map(|folder| folder.files.len())
                    .sum::<usize>();
            } else {
                result.offline_shares.push(root.clone());
            }
            shares.push(share);
        }
        result.unreadable_entries = counts.unreadable_entries;
        result.attribute_reads = counts.attribute_reads;
        (ScannedShares { shares }, result)
    }

    #[must_use]
    pub fn scan_with_cache(&self, cache_path: &Path) -> (ScannedShares, ScanResult) {
        let previous = load_cache(cache_path);
        let (scanned, mut result) = self.scan(previous.as_ref());
        if let Err(error) = save_cache(cache_path, &scanned) {
            result.cache_error = Some(error.to_string());
        }
        (scanned, result)
    }
}

fn scan_share(
    root: &Path,
    virtual_name: String,
    cached: Option<&ScannedShare>,
    counts: &mut WalkCounts,
) -> ScannedShare {
    let cached_folders = cached.map_or(&[][..], |share| share.folders.as_slice());
    if !is_readable_folder(root) {
        return ScannedShare {
            root: root.to_path_buf(),
            virtual_name,
            online: false,
            folders: cached_folders.to_vec(),
        };
    }
    ScannedShare {
        root: root.to_path_buf(),
        virtual_name,
        online: true,
        folders: ShareWalker::new(root, cached_folders, counts).walk(),
    }
}

/// A root we can't list is treated like an unplugged volume: walking it
/// would find nothing and throw away the cached files.
fn is_readable_folder(root: &Path) -> bool {
    root.is_dir() && fs::read_dir(root).is_ok()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::model::{ScannedFolder, ScannedShare};
    use crate::test_support::wav_bytes;

    fn scan(folders: &[&Path], previous: Option<&ScannedShares>) -> (ScannedShares, ScanResult) {
        let config = ShareConfig {
            folders: folders.iter().map(|folder| folder.to_path_buf()).collect(),
        };
        Scanner::new(config).scan(previous)
    }

    fn folder<'a>(share: &'a ScannedShare, relative: &[&str]) -> &'a ScannedFolder {
        share
            .folders
            .iter()
            .find(|folder| folder.relative_path == relative)
            .unwrap_or_else(|| panic!("no folder {relative:?}"))
    }

    fn file_names(folder: &ScannedFolder) -> Vec<&str> {
        folder.files.iter().map(|file| file.name.as_str()).collect()
    }

    /// Some filesystems tick mtimes coarsely, so a file added right after a
    /// scan could leave the folder's mtime unchanged.
    fn set_old_mtime(folder: &Path) {
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        open_for_times(folder).set_modified(old).unwrap();
    }

    #[cfg(unix)]
    fn open_for_times(folder: &Path) -> fs::File {
        fs::File::open(folder).unwrap()
    }

    /// Windows opens a folder only with backup semantics, and changing its
    /// times needs the right to write its attributes.
    #[cfg(windows)]
    fn open_for_times(folder: &Path) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(folder)
            .unwrap()
    }

    fn write(path: &Path, contents: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    #[test]
    fn collects_files_and_folders_with_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        write(&music.join("Artist/Album/01 Song.mp3"), b"12345");
        write(&music.join("Artist/Album/cover.jpg"), b"12");
        write(&music.join("loose.txt"), b"1");
        fs::create_dir_all(music.join("Empty")).unwrap();

        let (scanned, result) = scan(&[&music], None);

        let share = &scanned.shares[0];
        assert_eq!(share.virtual_name, "Music");
        assert!(share.online);
        let relative_paths: Vec<Vec<String>> = share
            .folders
            .iter()
            .map(|folder| folder.relative_path.clone())
            .collect();
        assert_eq!(
            relative_paths,
            vec![
                vec![],
                vec!["Artist".to_string()],
                vec!["Artist".to_string(), "Album".to_string()],
                vec!["Empty".to_string()],
            ]
        );
        let album = folder(share, &["Artist", "Album"]);
        assert_eq!(file_names(album), ["01 Song.mp3", "cover.jpg"]);
        assert_eq!(album.files[0].size, 5);
        assert_eq!(file_names(folder(share, &[])), ["loose.txt"]);
        assert_eq!(result.folders, 4);
        assert_eq!(result.files, 3);
        assert_eq!(result.unreadable_entries, 0);
    }

    #[test]
    fn skips_hidden_files_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        write(&music.join(".DS_Store"), b"x");
        write(&music.join(".secret/song.mp3"), b"x");
        write(&music.join("visible.mp3"), b"x");

        let (scanned, result) = scan(&[&music], None);

        let share = &scanned.shares[0];
        assert_eq!(share.folders.len(), 1);
        assert_eq!(file_names(&share.folders[0]), ["visible.mp3"]);
        assert_eq!(result.files, 1);
    }

    #[test]
    fn reads_audio_attributes() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        write(&music.join("tone.wav"), &wav_bytes(1, 8000));

        let (scanned, result) = scan(&[&music], None);

        let file = &scanned.shares[0].folders[0].files[0];
        assert_eq!(file.attributes.sample_rate, Some(8000));
        assert_eq!(file.attributes.duration_secs, Some(1));
        assert_eq!(result.attribute_reads, 1);
    }

    #[test]
    fn duplicate_folder_names_are_numbered() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("a/Music");
        let second = dir.path().join("b/Music");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();

        let (scanned, _) = scan(&[&first, &second], None);

        assert_eq!(scanned.shares[0].virtual_name, "Music");
        assert_eq!(scanned.shares[1].virtual_name, "Music (2)");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_loops_are_visited_once() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        write(&music.join("Album/song.mp3"), b"x");
        std::os::unix::fs::symlink(&music, music.join("Album/back to top")).unwrap();

        let (scanned, result) = scan(&[&music], None);

        assert_eq!(scanned.shares[0].folders.len(), 2);
        assert_eq!(result.files, 1);
    }

    #[cfg(unix)]
    #[test]
    fn broken_symlinks_count_as_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        write(&music.join("song.mp3"), b"x");
        std::os::unix::fs::symlink(dir.path().join("gone"), music.join("dangling.mp3")).unwrap();

        let (_, result) = scan(&[&music], None);

        assert_eq!(result.files, 1);
        assert_eq!(result.unreadable_entries, 1);
    }

    #[test]
    fn missing_folder_is_reported_offline() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("Unplugged");

        let (scanned, result) = scan(&[&missing], None);

        assert!(!scanned.shares[0].online);
        assert_eq!(scanned.shares[0].folders.len(), 0);
        assert_eq!(result.offline_shares, vec![missing]);
        assert_eq!(result.folders, 0);
    }

    #[test]
    fn unplugged_folder_keeps_its_cached_files_but_goes_offline() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        write(&music.join("Album/song.mp3"), b"x");
        let (first, _) = scan(&[&music], None);

        fs::remove_dir_all(&music).unwrap();
        let (second, result) = scan(&[&music], Some(&first));

        let share = &second.shares[0];
        assert!(!share.online);
        assert_eq!(share.folders, first.shares[0].folders);
        assert_eq!(result.offline_shares, vec![music]);
        assert_eq!(result.files, 0);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_root_keeps_its_cache_and_goes_offline() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        write(&music.join("song.mp3"), b"x");
        let (first, _) = scan(&[&music], None);

        fs::set_permissions(&music, fs::Permissions::from_mode(0o000)).unwrap();
        let (second, result) = scan(&[&music], Some(&first));
        fs::set_permissions(&music, fs::Permissions::from_mode(0o755)).unwrap();

        assert!(!second.shares[0].online);
        assert_eq!(second.shares[0].folders, first.shares[0].folders);
        assert_eq!(result.offline_shares, vec![music]);
    }

    #[test]
    fn folders_removed_from_the_config_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        let books = dir.path().join("Books");
        fs::create_dir_all(&music).unwrap();
        fs::create_dir_all(&books).unwrap();
        let (first, _) = scan(&[&music, &books], None);

        let (second, _) = scan(&[&books], Some(&first));

        assert_eq!(second.shares.len(), 1);
        assert_eq!(second.shares[0].root, books);
    }

    #[test]
    fn rescan_of_an_unchanged_folder_reuses_cached_attributes() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        let track = music.join("Album/tone.wav");
        write(&track, &wav_bytes(1, 8000));
        let (first, _) = scan(&[&music], None);

        // Overwriting in place changes the file but not its folder's mtime.
        fs::write(&track, b"garbage that lofty can't parse").unwrap();
        let (second, result) = scan(&[&music], Some(&first));

        let cached = &folder(&second.shares[0], &["Album"]).files[0];
        assert_eq!(cached.attributes.sample_rate, Some(8000));
        assert_eq!(result.attribute_reads, 0);
        assert_eq!(second, first);
    }

    #[test]
    fn rescan_of_a_changed_folder_reads_only_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        write(&music.join("Album/one.wav"), &wav_bytes(1, 8000));
        set_old_mtime(&music.join("Album"));
        let (first, _) = scan(&[&music], None);

        write(&music.join("Album/two.wav"), &wav_bytes(1, 16000));
        let (second, result) = scan(&[&music], Some(&first));

        let album = folder(&second.shares[0], &["Album"]);
        assert_eq!(file_names(album), ["one.wav", "two.wav"]);
        assert_eq!(album.files[1].attributes.sample_rate, Some(16000));
        assert_eq!(result.attribute_reads, 1);
    }
}
