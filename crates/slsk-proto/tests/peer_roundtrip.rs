use proptest::prelude::*;
use slsk_proto::compress::{deflate, inflate, inflate_limited};
use slsk_proto::error::DecodeError;
use slsk_proto::peer::{
    MAX_FILE_LIST_FILES, MAX_FILE_LIST_FOLDERS, MAX_FILE_LIST_INFLATED_LEN, PeerMessage,
    TransferReply,
};
use slsk_proto::types::{FileAttributes, FileEntry, SharedFolder, TransferDirection};
use slsk_proto::wire::{Reader, Writer};
use slsk_proto::{Message, Wire};

fn decode_frame(frame: &[u8]) -> Result<PeerMessage, DecodeError> {
    let code = u32::from_le_bytes(frame[4..8].try_into().unwrap());
    PeerMessage::decode(code, &frame[8..])
}

fn file(name: &str) -> FileEntry {
    FileEntry {
        name: name.into(),
        size: 1234,
        attributes: FileAttributes {
            bitrate: Some(320),
            ..FileAttributes::default()
        },
    }
}

#[test]
fn search_response_payload_is_compressed() {
    let frame = PeerMessage::SearchResponse {
        username: "alice".into(),
        token: 5,
        results: vec![file("Music\\a.mp3")],
        slot_free: true,
        avg_speed: 100,
        queue_length: 0,
        private_results: Vec::new(),
    }
    .to_frame();
    let body = inflate(&frame[8..]).unwrap();
    assert_eq!(Reader::new(&body).get_string().unwrap(), "alice");
}

#[test]
fn search_response_without_private_block() {
    let mut w = Writer::new();
    w.put_str("bob");
    w.put_u32(9);
    w.put_list(&[file("x.flac")], |w, f| f.encode(w));
    w.put_bool(false);
    w.put_u32(50);
    w.put_u32(3);
    let compressed = deflate(&w.into_bytes());

    assert_eq!(
        PeerMessage::decode(9, &compressed).unwrap(),
        PeerMessage::SearchResponse {
            username: "bob".into(),
            token: 9,
            results: vec![file("x.flac")],
            slot_free: false,
            avg_speed: 50,
            queue_length: 3,
            private_results: Vec::new(),
        }
    );
}

#[test]
fn user_info_without_permission() {
    let mut w = Writer::new();
    w.put_str("hi");
    w.put_bool(false);
    w.put_u32(2);
    w.put_u32(0);
    w.put_bool(true);

    assert_eq!(
        PeerMessage::decode(16, &w.into_bytes()).unwrap(),
        PeerMessage::UserInfoResponse {
            description: "hi".into(),
            picture: None,
            total_uploads: 2,
            queue_size: 0,
            slots_free: true,
            upload_permission: None,
        }
    );
}

#[test]
fn inflate_rejects_bomb() {
    let zeros = deflate(&vec![0u8; 2 * 1024 * 1024]);
    assert!(matches!(
        inflate_limited(&zeros, 1024 * 1024),
        Err(DecodeError::TooLarge(_))
    ));
    assert_eq!(
        inflate_limited(&zeros, 4 * 1024 * 1024).unwrap().len(),
        2 * 1024 * 1024
    );
}

#[test]
fn inflate_rejects_garbage() {
    assert!(matches!(
        inflate(&[1, 2, 3]),
        Err(DecodeError::Decompress(_))
    ));
}

#[test]
fn transfer_request_download_has_no_size() {
    let message = PeerMessage::TransferRequest {
        direction: TransferDirection::Download,
        token: 1,
        filename: "a".into(),
        size: None,
    };
    let frame = message.to_frame();
    assert_eq!(frame.len(), 4 + 4 + 4 + 4 + 4 + 1);
    assert_eq!(decode_frame(&frame).unwrap(), message);
}

#[test]
fn legacy_allowed_transfer_response_carries_size() {
    let message = PeerMessage::TransferResponse {
        token: 3,
        reply: TransferReply::Allowed { size: Some(99) },
    };
    assert_eq!(decode_frame(&message.to_frame()).unwrap(), message);
}

fn name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 \\\\.]{0,16}"
}

fn any_file() -> impl Strategy<Value = FileEntry> {
    (
        name(),
        any::<u64>(),
        proptest::option::of(any::<u32>()),
        proptest::option::of(any::<u32>()),
        proptest::option::of(any::<bool>()),
    )
        .prop_map(|(name, size, bitrate, duration_secs, vbr)| FileEntry {
            name,
            size,
            attributes: FileAttributes {
                bitrate,
                duration_secs,
                vbr,
                ..FileAttributes::default()
            },
        })
}

fn files() -> impl Strategy<Value = Vec<FileEntry>> {
    proptest::collection::vec(any_file(), 0..4)
}

fn folders() -> impl Strategy<Value = Vec<SharedFolder>> {
    proptest::collection::vec(
        (name(), files()).prop_map(|(path, files)| SharedFolder { path, files }),
        0..3,
    )
}

fn any_peer_message() -> impl Strategy<Value = PeerMessage> {
    prop_oneof![
        Just(PeerMessage::GetSharedFileList),
        (folders(), folders()).prop_map(|(folders, private_folders)| {
            PeerMessage::SharedFileList {
                folders,
                private_folders,
            }
        }),
        (
            name(),
            any::<u32>(),
            files(),
            any::<bool>(),
            any::<u32>(),
            any::<u32>(),
            files()
        )
            .prop_map(
                |(
                    username,
                    token,
                    results,
                    slot_free,
                    avg_speed,
                    queue_length,
                    private_results,
                )| {
                    PeerMessage::SearchResponse {
                        username,
                        token,
                        results,
                        slot_free,
                        avg_speed,
                        queue_length,
                        private_results,
                    }
                }
            ),
        Just(PeerMessage::UserInfoRequest),
        (
            name(),
            proptest::option::of(proptest::collection::vec(any::<u8>(), 0..8)),
            any::<u32>(),
            any::<u32>(),
            any::<bool>(),
            proptest::option::of(any::<u32>())
        )
            .prop_map(
                |(
                    description,
                    picture,
                    total_uploads,
                    queue_size,
                    slots_free,
                    upload_permission,
                )| {
                    PeerMessage::UserInfoResponse {
                        description,
                        picture,
                        total_uploads,
                        queue_size,
                        slots_free,
                        upload_permission,
                    }
                }
            ),
        (any::<u32>(), name())
            .prop_map(|(token, folder)| PeerMessage::FolderContentsRequest { token, folder }),
        (any::<u32>(), name(), folders()).prop_map(|(token, folder, folders)| {
            PeerMessage::FolderContentsResponse {
                token,
                folder,
                folders,
            }
        }),
        (any::<u32>(), name(), any::<u64>(), any::<bool>()).prop_map(
            |(token, filename, size, upload)| PeerMessage::TransferRequest {
                direction: if upload {
                    TransferDirection::Upload
                } else {
                    TransferDirection::Download
                },
                token,
                filename,
                size: upload.then_some(size),
            }
        ),
        (
            any::<u32>(),
            prop_oneof![
                proptest::option::of(any::<u64>()).prop_map(|size| TransferReply::Allowed { size }),
                name().prop_map(|reason| TransferReply::Denied { reason }),
            ]
        )
            .prop_map(|(token, reply)| PeerMessage::TransferResponse { token, reply }),
        name().prop_map(|filename| PeerMessage::QueueUpload { filename }),
        (name(), any::<u32>())
            .prop_map(|(filename, place)| PeerMessage::PlaceInQueueResponse { filename, place }),
        name().prop_map(|filename| PeerMessage::UploadFailed { filename }),
        (name(), name())
            .prop_map(|(filename, reason)| PeerMessage::UploadDenied { filename, reason }),
        name().prop_map(|filename| PeerMessage::PlaceInQueueRequest { filename }),
    ]
}

proptest! {
    #[test]
    fn roundtrip_every_peer_variant(message in any_peer_message()) {
        prop_assert_eq!(decode_frame(&message.to_frame())?, message);
    }
}

fn repetitive_search_body(entries: usize) -> Vec<u8> {
    let entry = file("a");
    let mut w = Writer::new();
    w.put_str("mallory");
    w.put_u32(1);
    w.put_u32(u32::try_from(entries).unwrap());
    for _ in 0..entries {
        entry.encode(&mut w);
    }
    w.put_bool(true);
    w.put_u32(0);
    w.put_u32(0);
    w.into_bytes()
}

#[test]
fn oversized_search_response_is_rejected() {
    let body = repetitive_search_body(400_000);
    assert!(body.len() > 8 * 1024 * 1024);
    assert!(matches!(
        PeerMessage::decode(9, &deflate(&body)),
        Err(DecodeError::TooLarge(_))
    ));
}

#[test]
fn large_but_plausible_search_response_is_accepted() {
    let body = repetitive_search_body(5_000);
    let PeerMessage::SearchResponse { results, .. } =
        PeerMessage::decode(9, &deflate(&body)).unwrap()
    else {
        panic!("expected a search response");
    };
    assert_eq!(results.len(), 5_000);
}

const MAX_LIST_FOLDERS: usize = MAX_FILE_LIST_FOLDERS as usize;
const MAX_LIST_FILES: usize = MAX_FILE_LIST_FILES as usize;
const MAX_SEARCH_FILES: usize = 10_000;

/// Folders with no name and no files: 8 bytes each on the wire and far more
/// once decoded.
fn put_empty_folders(w: &mut Writer, count: usize) {
    w.put_u32(u32::try_from(count).unwrap());
    for _ in 0..count {
        w.put_str("");
        w.put_u32(0);
    }
}

fn put_tiny_files(w: &mut Writer, count: usize) {
    w.put_u32(u32::try_from(count).unwrap());
    for _ in 0..count {
        FileEntry {
            name: String::new(),
            size: 0,
            attributes: FileAttributes::default(),
        }
        .encode(w);
    }
}

fn shared_list_body(public: usize, private: usize) -> Vec<u8> {
    let mut w = Writer::new();
    put_empty_folders(&mut w, public);
    w.put_u32(0);
    put_empty_folders(&mut w, private);
    w.into_bytes()
}

fn assert_too_many(result: Result<PeerMessage, DecodeError>) {
    assert!(
        matches!(result, Err(DecodeError::ListTooLong(_))),
        "expected the entry cap to reject the message, got {:?}",
        result.map(|_| "a decoded message")
    );
}

#[test]
fn a_tiny_shared_list_claiming_too_many_folders_is_rejected() {
    let compressed = deflate(&shared_list_body(MAX_LIST_FOLDERS + 1, 0));
    assert!(compressed.len() < 64 * 1024);
    assert_too_many(PeerMessage::decode(5, &compressed));
}

#[test]
fn private_folders_count_toward_the_same_cap() {
    let half = MAX_LIST_FOLDERS / 2 + 1;
    assert_too_many(PeerMessage::decode(
        5,
        &deflate(&shared_list_body(half, half)),
    ));
}

#[test]
fn a_shared_list_at_the_folder_cap_decodes() {
    let message = PeerMessage::decode(5, &deflate(&shared_list_body(MAX_LIST_FOLDERS, 0))).unwrap();
    let PeerMessage::SharedFileList { folders, .. } = message else {
        panic!("expected a shared file list");
    };
    assert_eq!(folders.len(), MAX_LIST_FOLDERS);
}

#[test]
fn files_are_capped_across_all_folders_of_a_shared_list() {
    let mut w = Writer::new();
    w.put_u32(2);
    for count in [MAX_LIST_FILES / 2, MAX_LIST_FILES / 2 + 1] {
        w.put_str("folder");
        put_tiny_files(&mut w, count);
    }
    let body = w.into_bytes();
    assert!(body.len() < MAX_FILE_LIST_INFLATED_LEN);
    assert_too_many(PeerMessage::decode(5, &deflate(&body)));
}

#[test]
fn a_moderate_shared_list_still_decodes() {
    let folders: Vec<SharedFolder> = (0..2_000)
        .map(|i| SharedFolder {
            path: format!("Music\\Album {i}"),
            files: (0..10)
                .map(|n| file(&format!("{n:02} track.mp3")))
                .collect(),
        })
        .collect();
    let message = PeerMessage::SharedFileList {
        folders,
        private_folders: Vec::new(),
    };
    assert_eq!(decode_frame(&message.to_frame()).unwrap(), message);
}

#[test]
fn a_shared_list_inflating_past_the_old_32_mib_cap_is_read() {
    let mut w = Writer::new();
    w.put_u32(1);
    w.put_str(&"a".repeat(40 * 1024 * 1024));
    w.put_u32(0);
    let PeerMessage::SharedFileList { folders, .. } =
        PeerMessage::decode(5, &deflate(&w.into_bytes())).unwrap()
    else {
        panic!("expected a shared file list");
    };
    assert_eq!(folders[0].path.len(), 40 * 1024 * 1024);
}

#[test]
fn folder_contents_with_too_many_folders_is_rejected() {
    let mut w = Writer::new();
    w.put_u32(1);
    w.put_str("Music");
    put_empty_folders(&mut w, MAX_LIST_FOLDERS + 1);
    assert_too_many(PeerMessage::decode(37, &deflate(&w.into_bytes())));
}

fn search_body(public: usize, private: usize) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_str("mallory");
    w.put_u32(1);
    put_tiny_files(&mut w, public);
    w.put_bool(true);
    w.put_u32(0);
    w.put_u32(0);
    w.put_u32(0);
    put_tiny_files(&mut w, private);
    w.into_bytes()
}

#[test]
fn a_search_response_with_too_many_results_is_rejected() {
    let compressed = deflate(&search_body(MAX_SEARCH_FILES + 1, 0));
    assert!(compressed.len() < 64 * 1024);
    assert_too_many(PeerMessage::decode(9, &compressed));
}

#[test]
fn private_search_results_count_toward_the_same_cap() {
    let half = MAX_SEARCH_FILES / 2 + 1;
    assert_too_many(PeerMessage::decode(9, &deflate(&search_body(half, half))));
}

#[test]
fn a_search_response_at_the_cap_decodes() {
    let message = PeerMessage::decode(9, &deflate(&search_body(MAX_SEARCH_FILES, 0))).unwrap();
    let PeerMessage::SearchResponse { results, .. } = message else {
        panic!("expected a search response");
    };
    assert_eq!(results.len(), MAX_SEARCH_FILES);
}
