use std::fs;
use std::path::{Path, PathBuf};

use slsk_shares::{DEFAULT_MAX_RESULTS, ScanResult, Scanner, ShareConfig, ShareIndex, load_cache};

fn wav_bytes(seconds: u32, sample_rate: u32) -> Vec<u8> {
    let data_len = seconds * sample_rate * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.resize(bytes.len() + data_len as usize, 0);
    bytes
}

struct Setup {
    _dir: tempfile::TempDir,
    music: PathBuf,
    cache: PathBuf,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir_all(music.join("Album")).unwrap();
    fs::write(music.join("Album/tone.wav"), wav_bytes(1, 8000)).unwrap();
    let cache = dir.path().join("shares.cache");
    Setup {
        music,
        cache,
        _dir: dir,
    }
}

fn scan(folder: &Path, cache: &Path) -> (ShareIndex, ScanResult) {
    let scanner = Scanner::new(ShareConfig {
        folders: vec![folder.to_path_buf()],
    });
    let (shares, result) = scanner.scan_with_cache(cache);
    (ShareIndex::build(&shares), result)
}

#[test]
fn first_scan_writes_the_cache() {
    let setup = setup();

    let (index, result) = scan(&setup.music, &setup.cache);

    assert_eq!(result.files, 1);
    assert_eq!(result.attribute_reads, 1);
    assert_eq!(
        index.search("tone", &[], DEFAULT_MAX_RESULTS)[0].name,
        "Music\\Album\\tone.wav"
    );
    assert_eq!(
        load_cache(&setup.cache).unwrap().shares[0].virtual_name,
        "Music"
    );
}

#[test]
fn rescan_reads_no_tags_when_nothing_changed() {
    let setup = setup();
    scan(&setup.music, &setup.cache);

    let (index, result) = scan(&setup.music, &setup.cache);

    assert_eq!(result.attribute_reads, 0);
    assert_eq!(index.file_count(), 1);
    let found = index.search("tone", &[], DEFAULT_MAX_RESULTS);
    assert_eq!(found[0].attributes.sample_rate, Some(8000));
}

#[test]
fn corrupt_cache_falls_back_to_a_full_scan() {
    let setup = setup();
    scan(&setup.music, &setup.cache);
    fs::write(&setup.cache, b"\x00\x01garbage").unwrap();

    let (index, result) = scan(&setup.music, &setup.cache);

    assert_eq!(result.attribute_reads, 1);
    assert_eq!(index.file_count(), 1);
    assert!(load_cache(&setup.cache).is_some());
}

#[test]
fn unplugged_share_stays_cached_and_comes_back_without_tag_reads() {
    let setup = setup();
    scan(&setup.music, &setup.cache);
    let unplugged = setup.music.with_file_name("Music unplugged");
    fs::rename(&setup.music, &unplugged).unwrap();

    let (index, result) = scan(&setup.music, &setup.cache);
    assert_eq!(result.offline_shares, vec![setup.music.clone()]);
    assert_eq!(index.file_count(), 0);
    assert_eq!(index.resolve("Music\\Album\\tone.wav"), None);
    assert_eq!(index.shared_folders().len(), 0);
    assert_eq!(load_cache(&setup.cache).unwrap().shares[0].folders.len(), 2);

    fs::rename(&unplugged, &setup.music).unwrap();
    let (index, result) = scan(&setup.music, &setup.cache);
    assert_eq!(result.offline_shares, Vec::<PathBuf>::new());
    assert_eq!(result.attribute_reads, 0);
    assert_eq!(
        index.resolve("Music\\Album\\tone.wav"),
        Some(setup.music.join("Album").join("tone.wav"))
    );
}

#[test]
fn failing_to_write_the_cache_keeps_the_scan() {
    let setup = setup();
    let unwritable = setup.music.join("no such folder").join("shares.cache");

    let (index, result) = scan(&setup.music, &unwritable);

    assert_eq!(index.file_count(), 1);
    assert!(result.cache_error.is_some());
}
