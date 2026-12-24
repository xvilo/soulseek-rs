//! Where a download is written on disk. Every part of the path comes from
//! another user, so each is cleaned before use and the result can never
//! leave the downloads folder.

use std::path::{Path, PathBuf};

use slsk_config::settings::Downloads;

/// Used for a name with nothing usable left in it.
const EMPTY_NAME: &str = "_";

/// The longest file or folder name macOS and Linux file systems accept.
const MAX_NAME_BYTES: usize = 255;

/// A longer "extension" is more likely part of the name, and keeping it
/// whole could leave no room for the rest.
const MAX_KEPT_EXTENSION_BYTES: usize = 16;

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
        fit_name(cleaned, MAX_NAME_BYTES)
    }
}

/// Shortens `name` to at most `max_bytes`, cutting the end of the stem so
/// the extension survives.
fn fit_name(name: &str, max_bytes: usize) -> String {
    if name.len() <= max_bytes {
        return name.to_owned();
    }
    let (stem, extension) = split_extension(name);
    let stem = cut_to(stem, max_bytes.saturating_sub(extension.len()));
    format!("{stem}{extension}")
}

/// The extension comes with its dot, and is empty when there is none or it
/// is too long to be one.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= MAX_KEPT_EXTENSION_BYTES => name.split_at(dot),
        _ => (name, ""),
    }
}

fn cut_to(text: &str, max_bytes: usize) -> &str {
    let mut end = max_bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `folders` are the remote folder names to recreate below the downloads
/// folder, outermost first. With a `username` they go in that user's folder
/// when the settings ask for one.
pub(in crate::engine) fn download_destination(
    downloads: &Downloads,
    username: Option<&str>,
    folders: &[&str],
    file_name: &str,
) -> PathBuf {
    let mut path = downloads.folder.clone();
    if let Some(username) = username.filter(|_| downloads.per_user_folders) {
        path.push(sanitize_component(username));
    }
    for folder in folders.iter().filter(|folder| !folder.trim().is_empty()) {
        path.push(sanitize_component(folder));
    }
    path.push(sanitize_component(file_name));
    path
}

pub(super) fn incomplete_path(downloads: &Downloads, id: u64, file_name: &str) -> PathBuf {
    let prefix = format!("{id}-");
    let name = fit_name(
        &sanitize_component(file_name),
        MAX_NAME_BYTES - prefix.len(),
    );
    downloads.incomplete_folder.join(format!("{prefix}{name}"))
}

/// `target`, or the first of "name (1).ext", "name (2).ext", … that
/// `exists` says is free.
pub(super) fn free_name(target: &Path, exists: impl Fn(&Path) -> bool) -> PathBuf {
    if !exists(target) {
        return target.to_path_buf();
    }
    let name = target
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let (stem, extension) = split_extension(&name);
    let mut number: u64 = 1;
    loop {
        let suffix = format!(" ({number}){extension}");
        let stem = cut_to(stem, MAX_NAME_BYTES - suffix.len());
        let candidate = target.with_file_name(format!("{stem}{suffix}"));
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
        let path = download_destination(&downloads(), Some("bob"), &["Album"], "01 song.mp3");
        assert_eq!(path, Path::new("/dl/bob/Album/01 song.mp3"));
    }

    #[test]
    fn per_user_folders_can_be_off() {
        let mut settings = downloads();
        settings.per_user_folders = false;
        let path = download_destination(&settings, Some("bob"), &["Album"], "a.mp3");
        assert_eq!(path, Path::new("/dl/Album/a.mp3"));
    }

    #[test]
    fn hostile_names_stay_inside_the_downloads_folder() {
        let path = download_destination(&downloads(), Some("../../x"), &["..", "/etc", ":"], "..");
        assert!(path.starts_with("/dl"), "{}", path.display());
        assert_eq!(path, Path::new("/dl/_.._x/_/_etc/_/_"));
        for part in path.components().skip(2) {
            assert!(matches!(part, std::path::Component::Normal(_)), "{part:?}");
        }
    }

    #[test]
    fn empty_folder_names_are_skipped() {
        let path = download_destination(&downloads(), Some("bob"), &[""], "a.mp3");
        assert_eq!(path, Path::new("/dl/bob/a.mp3"));
    }

    #[test]
    fn incomplete_files_are_named_after_the_transfer() {
        let path = incomplete_path(&downloads(), 7, "../a:b.mp3");
        assert_eq!(path, Path::new("/inc/7-_a_b.mp3"));
    }

    fn name_of(path: &Path) -> &str {
        path.file_name().unwrap().to_str().unwrap()
    }

    #[test]
    fn long_names_are_cut_to_fit_keeping_the_extension() {
        let name = format!("{}.mp3", "a".repeat(300));
        let path = download_destination(&downloads(), Some("bob"), &[], &name);
        assert_eq!(name_of(&path).len(), 255);
        assert!(name_of(&path).ends_with("aaa.mp3"));
    }

    #[test]
    fn long_folder_names_are_cut_to_fit() {
        let folder = "b".repeat(300);
        let path = download_destination(&downloads(), Some("bob"), &[&folder], "a.mp3");
        let folder = path.parent().unwrap();
        assert_eq!(name_of(folder), "b".repeat(255));
    }

    #[test]
    fn cjk_names_are_cut_on_a_character_boundary() {
        let name = format!("{}.flac", "日".repeat(90));
        let path = download_destination(&downloads(), Some("bob"), &[], &name);
        let fitted = name_of(&path);
        assert!(fitted.len() <= 255, "{}", fitted.len());
        assert_eq!(fitted, format!("{}.flac", "日".repeat(83)));
    }

    #[test]
    fn incomplete_names_leave_room_for_the_id() {
        let name = format!("{}.mp3", "日".repeat(83));
        let path = incomplete_path(&downloads(), u64::MAX, &name);
        let fitted = name_of(&path);
        assert!(fitted.len() <= 255, "{}", fitted.len());
        assert!(fitted.starts_with(&format!("{}-日", u64::MAX)), "{fitted}");
        assert!(fitted.ends_with("日.mp3"), "{fitted}");
    }

    #[test]
    fn a_long_extension_is_cut_like_the_rest_of_the_name() {
        let name = format!("a.{}", "x".repeat(300));
        let path = download_destination(&downloads(), Some("bob"), &[], &name);
        assert_eq!(name_of(&path), format!("a.{}", "x".repeat(253)));

        let taken = free_name(&path, |candidate| candidate == path);
        let fitted = name_of(&taken);
        assert!(fitted.len() <= 255, "{}", fitted.len());
        assert!(fitted.ends_with(" (1)"), "{fitted}");
    }

    #[test]
    fn numbered_names_still_fit() {
        let name = format!("{}.mp3", "日".repeat(84));
        let target = download_destination(&downloads(), Some("bob"), &[], &name);
        let numbered = free_name(&target, |path| path == target);
        let fitted = name_of(&numbered);
        assert!(fitted.len() <= 255, "{}", fitted.len());
        assert!(fitted.ends_with("日 (1).mp3"), "{fitted}");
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
