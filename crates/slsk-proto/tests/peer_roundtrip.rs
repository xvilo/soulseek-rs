use proptest::prelude::*;
use slsk_proto::Message;
use slsk_proto::compress::{deflate, inflate, inflate_limited};
use slsk_proto::error::DecodeError;
use slsk_proto::peer::{PeerMessage, TransferReply};
use slsk_proto::types::{FileAttributes, FileEntry, SharedFolder, TransferDirection};
use slsk_proto::wire::{Reader, Writer};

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
        Err(DecodeError::Decompress(_))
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
        Err(DecodeError::Decompress(_))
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
