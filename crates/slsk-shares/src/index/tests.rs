use std::path::PathBuf;

use slsk_proto::types::SharedFolder;

use super::{DEFAULT_MAX_RESULTS, ShareIndex};
use crate::model::{
    ScannedFile, ScannedFolder, ScannedShare, ScannedShares, StoredAttributes, Timestamp,
};

fn folder(relative: &[&str], files: &[&str]) -> ScannedFolder {
    ScannedFolder {
        relative_path: relative.iter().map(|part| (*part).to_string()).collect(),
        modified: Timestamp::default(),
        files: files
            .iter()
            .map(|name| ScannedFile {
                name: (*name).to_string(),
                size: 100,
                modified: Timestamp::default(),
                attributes: StoredAttributes {
                    bitrate: Some(320),
                    ..StoredAttributes::default()
                },
            })
            .collect(),
    }
}

fn share(root: &str, name: &str, online: bool, folders: Vec<ScannedFolder>) -> ScannedShare {
    ScannedShare {
        root: PathBuf::from(root),
        virtual_name: name.to_string(),
        online,
        folders,
    }
}

fn library() -> ShareIndex {
    ShareIndex::build(&ScannedShares {
        shares: vec![
            share(
                "/home/me/Music",
                "Music",
                true,
                vec![
                    folder(&[], &["loose.mp3"]),
                    folder(&["Daft Punk"], &[]),
                    folder(
                        &["Daft Punk", "Discovery"],
                        &["01 One More Time.flac", "02 Aerodynamic.flac", "cover.jpg"],
                    ),
                    folder(&["Daft Punk", "Alive 2007"], &["01 Robot Rock (Live).mp3"]),
                    folder(&["Sigur Rós", "Ágætis byrjun"], &["01 Intro.ogg"]),
                    folder(&["Empty"], &[]),
                ],
            ),
            share(
                "/media/usb/Music",
                "Music (2)",
                false,
                vec![folder(&[], &["One More Time (offline copy).mp3"])],
            ),
        ],
    })
}

fn names(results: &[slsk_proto::types::FileEntry]) -> Vec<&str> {
    results.iter().map(|entry| entry.name.as_str()).collect()
}

fn search(index: &ShareIndex, query: &str) -> Vec<String> {
    names(&index.search(query, &[], DEFAULT_MAX_RESULTS))
        .into_iter()
        .map(String::from)
        .collect()
}

#[test]
fn search_requires_every_word() {
    assert_eq!(
        search(&library(), "daft time"),
        ["Music\\Daft Punk\\Discovery\\01 One More Time.flac"]
    );
}

#[test]
fn search_matches_whole_words_only() {
    assert_eq!(search(&library(), "tim"), Vec::<String>::new());
}

#[test]
fn search_is_case_insensitive() {
    assert_eq!(
        search(&library(), "AERODYNAMIC"),
        ["Music\\Daft Punk\\Discovery\\02 Aerodynamic.flac"]
    );
}

#[test]
fn search_matches_folder_names_in_the_path() {
    assert_eq!(search(&library(), "discovery flac").len(), 2);
}

#[test]
fn search_excludes_words_with_a_minus() {
    assert_eq!(
        search(&library(), "daft punk -flac -jpg"),
        ["Music\\Daft Punk\\Alive 2007\\01 Robot Rock (Live).mp3"]
    );
}

#[test]
fn search_star_matches_word_endings() {
    assert_eq!(
        search(&library(), "*dynamic"),
        ["Music\\Daft Punk\\Discovery\\02 Aerodynamic.flac"]
    );
    assert_eq!(search(&library(), "*ock live").len(), 1);
}

#[test]
fn search_handles_unicode_names() {
    assert_eq!(
        search(&library(), "sigur RÓS ágætis"),
        ["Music\\Sigur Rós\\Ágætis byrjun\\01 Intro.ogg"]
    );
}

#[test]
fn search_with_no_positive_terms_returns_nothing() {
    let index = library();
    assert_eq!(search(&index, ""), Vec::<String>::new());
    assert_eq!(search(&index, "-flac"), Vec::<String>::new());
    assert_eq!(search(&index, "  - * "), Vec::<String>::new());
}

#[test]
fn search_unknown_word_returns_nothing() {
    assert_eq!(search(&library(), "daft zzz"), Vec::<String>::new());
}

#[test]
fn search_skips_queries_with_excluded_phrases() {
    let index = library();
    let excluded = vec!["One More".to_string()];
    assert_eq!(
        index
            .search("one more time", &excluded, DEFAULT_MAX_RESULTS)
            .len(),
        0
    );
    assert_eq!(
        index
            .search("aerodynamic", &excluded, DEFAULT_MAX_RESULTS)
            .len(),
        1
    );
}

#[test]
fn search_caps_results() {
    let index = library();
    let results = index.search("music", &[], 2);
    assert_eq!(
        names(&results),
        [
            "Music\\loose.mp3",
            "Music\\Daft Punk\\Discovery\\01 One More Time.flac"
        ]
    );
}

#[test]
fn search_returns_size_and_attributes() {
    let results = library().search("aerodynamic", &[], DEFAULT_MAX_RESULTS);
    assert_eq!(results[0].size, 100);
    assert_eq!(results[0].attributes.bitrate, Some(320));
}

#[test]
fn offline_shares_are_not_searched() {
    assert_eq!(search(&library(), "offline"), Vec::<String>::new());
}

#[test]
fn counts_cover_online_shares() {
    let index = library();
    assert_eq!(index.folder_count(), 6);
    assert_eq!(index.file_count(), 6);
}

fn folder_summary(folders: &[SharedFolder]) -> Vec<(String, Vec<String>)> {
    folders
        .iter()
        .map(|folder| {
            (
                folder.path.clone(),
                folder.files.iter().map(|file| file.name.clone()).collect(),
            )
        })
        .collect()
}

fn summary(path: &str, files: &[&str]) -> (String, Vec<String>) {
    (
        path.to_string(),
        files.iter().map(|file| (*file).to_string()).collect(),
    )
}

#[test]
fn shared_folders_lists_every_online_folder_with_file_names() {
    assert_eq!(
        folder_summary(&library().shared_folders()),
        vec![
            summary("Music", &["loose.mp3"]),
            summary("Music\\Daft Punk", &[]),
            summary(
                "Music\\Daft Punk\\Discovery",
                &["01 One More Time.flac", "02 Aerodynamic.flac", "cover.jpg"]
            ),
            summary(
                "Music\\Daft Punk\\Alive 2007",
                &["01 Robot Rock (Live).mp3"]
            ),
            summary("Music\\Sigur Rós\\Ágætis byrjun", &["01 Intro.ogg"]),
            summary("Music\\Empty", &[]),
        ]
    );
}

#[test]
fn shared_folders_keep_sizes_and_attributes() {
    let folders = library().shared_folders();
    assert_eq!(folders[0].files[0].size, 100);
    assert_eq!(folders[0].files[0].attributes.bitrate, Some(320));
}

#[test]
fn folder_contents_returns_the_folder_and_its_subfolders() {
    let contents = library().folder_contents("Music\\Daft Punk").unwrap();
    assert_eq!(
        folder_summary(&contents),
        vec![
            summary("Music\\Daft Punk", &[]),
            summary(
                "Music\\Daft Punk\\Discovery",
                &["01 One More Time.flac", "02 Aerodynamic.flac", "cover.jpg"]
            ),
            summary(
                "Music\\Daft Punk\\Alive 2007",
                &["01 Robot Rock (Live).mp3"]
            ),
        ]
    );
}

#[test]
fn folder_contents_needs_a_whole_folder_name() {
    let index = library();
    assert_eq!(index.folder_contents("Music\\Daft"), None);
    assert_eq!(index.folder_contents("Music\\Daft Punk\\Disc"), None);
    assert_eq!(index.folder_contents("Music (2)"), None);
}

#[test]
fn resolve_maps_a_shared_file_to_disk() {
    assert_eq!(
        library().resolve("Music\\Daft Punk\\Discovery\\cover.jpg"),
        Some(PathBuf::from(
            "/home/me/Music/Daft Punk/Discovery/cover.jpg"
        ))
    );
}

#[test]
fn resolve_refuses_anything_not_in_the_index() {
    let index = library();
    for path in [
        "Music\\Daft Punk\\..\\..\\..\\etc\\passwd",
        "Music\\..\\Music\\loose.mp3",
        "/home/me/Music/loose.mp3",
        "Music/loose.mp3",
        "music\\loose.mp3",
        "Music\\Daft Punk",
        "Music\\missing.mp3",
        "",
    ] {
        assert_eq!(index.resolve(path), None, "{path}");
    }
}

#[test]
fn resolve_refuses_offline_shares() {
    assert_eq!(
        library().resolve("Music (2)\\One More Time (offline copy).mp3"),
        None
    );
}
