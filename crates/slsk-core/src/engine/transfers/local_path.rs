//! Where a download is written on disk. Every part of the path comes from
//! another user, so each is cleaned before use and the result can never
//! leave the downloads folder.

use std::path::{Path, PathBuf};

use slsk_config::settings::Downloads;

/// Used for a name with nothing usable left in it.
const EMPTY_NAME: &str = "_";

/// macOS treats `/` and `:` as separators and hides names starting with a
/// dot; Windows peers send backslashes. Control characters are dropped.
pub(super) fn sanitize_component(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| {
            if matches!(c, '/' | ':' | '\\') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.');
    if cleaned.is_empty() {
        EMPTY_NAME.to_owned()
    } else {
        cleaned.to_owned()
    }
}

/// `folders` are the remote folder names to recreate below the downloads
/// folder (and the user's folder), outermost first.
pub(super) fn download_destination(
    downloads: &Downloads,
    username: &str,
    folders: &[&str],
    file_name: &str,
) -> PathBuf {
    let mut path = downloads.folder.clone();
    if downloads.per_user_folders {
        path.push(sanitize_component(username));
    }
    for folder in folders.iter().filter(|folder| !folder.trim().is_empty()) {
        path.push(sanitize_component(folder));
    }
    path.push(sanitize_component(file_name));
    path
}

pub(super) fn incomplete_path(downloads: &Downloads, id: u64, file_name: &str) -> PathBuf {
    downloads
        .incomplete_folder
        .join(format!("{id}-{}", sanitize_component(file_name)))
}

/// `target`, or the first of "name (1).ext", "name (2).ext", … that
/// `exists` says is free.
pub(super) fn free_name(target: &Path, exists: impl Fn(&Path) -> bool) -> PathBuf {
    if !exists(target) {
        return target.to_path_buf();
    }
    let stem = target
        .file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    let extension = target.extension().map_or_else(String::new, |extension| {
        format!(".{}", extension.to_string_lossy())
    });
    let mut number: u64 = 1;
    loop {
        let candidate = target.with_file_name(format!("{stem} ({number}){extension}"));
        if !exists(&candidate) {
            return candidate;
        }
        number += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn downloads() -> Downloads {
        Downloads {
            folder: "/dl".into(),
            incomplete_folder: "/inc".into(),
            per_user_folders: true,
        }
    }

    #[test]
    fn traversal_and_separators_are_neutralised() {
        assert_eq!(sanitize_component(".."), "_");
        assert_eq!(sanitize_component("."), "_");
        assert_eq!(sanitize_component("..\\..\\etc"), "_.._etc");
        assert_eq!(sanitize_component("AC/DC: Live"), "AC_DC_ Live");
        assert_eq!(sanitize_component(".hidden"), "hidden");
        assert_eq!(sanitize_component("a\u{0}b\u{7}c\nd"), "abcd");
        assert_eq!(sanitize_component("  "), "_");
    }

    #[test]
    fn destination_uses_user_and_folder_names() {
        let path = download_destination(&downloads(), "bob", &["Album"], "01 song.mp3");
        assert_eq!(path, Path::new("/dl/bob/Album/01 song.mp3"));
    }

    #[test]
    fn per_user_folders_can_be_off() {
        let mut settings = downloads();
        settings.per_user_folders = false;
        let path = download_destination(&settings, "bob", &["Album"], "a.mp3");
        assert_eq!(path, Path::new("/dl/Album/a.mp3"));
    }

    #[test]
    fn hostile_names_stay_inside_the_downloads_folder() {
        let path = download_destination(&downloads(), "../../x", &["..", "/etc", ":"], "..");
        assert!(path.starts_with("/dl"), "{}", path.display());
        assert_eq!(path, Path::new("/dl/_.._x/_/_etc/_/_"));
        for part in path.components().skip(2) {
            assert!(matches!(part, std::path::Component::Normal(_)), "{part:?}");
        }
    }

    #[test]
    fn empty_folder_names_are_skipped() {
        let path = download_destination(&downloads(), "bob", &[""], "a.mp3");
        assert_eq!(path, Path::new("/dl/bob/a.mp3"));
    }

    #[test]
    fn incomplete_files_are_named_after_the_transfer() {
        let path = incomplete_path(&downloads(), 7, "../a:b.mp3");
        assert_eq!(path, Path::new("/inc/7-_a_b.mp3"));
    }

    #[test]
    fn taken_names_get_a_number() {
        let taken = [Path::new("/dl/a.mp3"), Path::new("/dl/a (1).mp3")];
        let exists = |path: &Path| taken.contains(&path);
        assert_eq!(
            free_name(Path::new("/dl/a.mp3"), exists),
            Path::new("/dl/a (2).mp3")
        );
        assert_eq!(
            free_name(Path::new("/dl/b.mp3"), exists),
            Path::new("/dl/b.mp3")
        );
        let readme = Path::new("/dl/README");
        assert_eq!(
            free_name(readme, |path| path == readme),
            Path::new("/dl/README (1)")
        );
    }
}
