//! Messages on a `P` connection between two peers. Both sides use the same
//! message set. Field layouts follow
//! <https://nicotine-plus.org/doc/SLSKPROTOCOL.html#peer-messages>.

use crate::Message;
use crate::compress::{deflate, inflate_limited};
use crate::error::DecodeError;
use crate::frame::CodeWidth;
use crate::types::{FileEntry, SharedFolder, TransferDirection, Wire};
use crate::wire::{Reader, Writer};

const MIB: usize = 1024 * 1024;

/// The largest shared file list or folder contents we read, once inflated.
/// Nicotine+ reads share lists of up to 448 MiB compressed. A file entry
/// is its name plus 20 to 60 bytes, so a million files with 60-byte names
/// come to about 120 MiB, and this leaves room for several times that.
pub const MAX_FILE_LIST_INFLATED_LEN: usize = 512 * MIB;
/// The largest compressed shared file list we accept on the wire, half
/// the inflated limit, since file lists compress well.
pub const MAX_FILE_LIST_MESSAGE_LEN: usize = 256 * MIB;
/// Entries one file list may hold, its private section included.
pub const MAX_FILE_LIST_FOLDERS: u32 = 1_000_000;
pub const MAX_FILE_LIST_FILES: u32 = 5_000_000;

mod code {
    pub const GET_SHARED_FILE_LIST: u32 = 4;
    pub const SHARED_FILE_LIST: u32 = 5;
    pub const SEARCH_RESPONSE: u32 = 9;
    pub const USER_INFO_REQUEST: u32 = 15;
    pub const USER_INFO_RESPONSE: u32 = 16;
    pub const FOLDER_CONTENTS_REQUEST: u32 = 36;
    pub const FOLDER_CONTENTS_RESPONSE: u32 = 37;
    pub const TRANSFER_REQUEST: u32 = 40;
    pub const TRANSFER_RESPONSE: u32 = 41;
    pub const QUEUE_UPLOAD: u32 = 43;
    pub const PLACE_IN_QUEUE_RESPONSE: u32 = 44;
    pub const UPLOAD_FAILED: u32 = 46;
    pub const UPLOAD_DENIED: u32 = 50;
    pub const PLACE_IN_QUEUE_REQUEST: u32 = 51;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferReply {
    /// `size` is only sent by old clients answering a download request.
    Allowed {
        size: Option<u64>,
    },
    Denied {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerMessage {
    GetSharedFileList,
    SharedFileList {
        folders: Vec<SharedFolder>,
        private_folders: Vec<SharedFolder>,
    },
    SearchResponse {
        username: String,
        token: u32,
        results: Vec<FileEntry>,
        slot_free: bool,
        avg_speed: u32,
        queue_length: u32,
        private_results: Vec<FileEntry>,
    },
    UserInfoRequest,
    UserInfoResponse {
        description: String,
        picture: Option<Vec<u8>>,
        total_uploads: u32,
        queue_size: u32,
        slots_free: bool,
        upload_permission: Option<u32>,
    },
    FolderContentsRequest {
        token: u32,
        folder: String,
    },
    FolderContentsResponse {
        token: u32,
        folder: String,
        folders: Vec<SharedFolder>,
    },
    /// `size` is present exactly when `direction` is `Upload`.
    TransferRequest {
        direction: TransferDirection,
        token: u32,
        filename: String,
        size: Option<u64>,
    },
    TransferResponse {
        token: u32,
        reply: TransferReply,
    },
    QueueUpload {
        filename: String,
    },
    PlaceInQueueResponse {
        filename: String,
        place: u32,
    },
    UploadFailed {
        filename: String,
    },
    UploadDenied {
        filename: String,
        reason: String,
    },
    PlaceInQueueRequest {
        filename: String,
    },
    Unknown {
        code: u32,
        payload: Vec<u8>,
    },
}

impl PeerMessage {
    /// Shared file lists and folder contents, which a peer only sends when
    /// asked for them.
    #[must_use]
    pub fn is_requested_file_list(code: u32) -> bool {
        matches!(
            code,
            code::SHARED_FILE_LIST | code::FOLDER_CONTENTS_RESPONSE
        )
    }

    fn is_compressed(code: u32) -> bool {
        Self::max_inflated_len(code).is_some()
    }

    /// Whether `code` is a shared file list, the one message whose size
    /// grows with the sender's whole share.
    #[must_use]
    pub fn is_shared_file_list(code: u32) -> bool {
        code == code::SHARED_FILE_LIST
    }

    /// Decoded entries take several times their wire size in memory, so each
    /// cap is set well above what an honest peer sends but low enough that a
    /// small compressed message can't exhaust memory. Search responses arrive
    /// unasked from any peer and get the tightest cap; file lists are only
    /// read from peers we asked.
    fn max_inflated_len(code: u32) -> Option<usize> {
        match code {
            code::SEARCH_RESPONSE => Some(8 * MIB),
            code::FOLDER_CONTENTS_RESPONSE | code::SHARED_FILE_LIST => {
                Some(MAX_FILE_LIST_INFLATED_LEN)
            }
            _ => None,
        }
    }

    fn encode_body(&self, w: &mut Writer) {
        match self {
            Self::GetSharedFileList | Self::UserInfoRequest => {}
            Self::SharedFileList {
                folders,
                private_folders,
            } => {
                put_folders(w, folders);
                w.put_u32(0);
                put_folders(w, private_folders);
            }
            Self::SearchResponse {
                username,
                token,
                results,
                slot_free,
                avg_speed,
                queue_length,
                private_results,
            } => {
                w.put_str(username);
                w.put_u32(*token);
                put_files(w, results);
                w.put_bool(*slot_free);
                w.put_u32(*avg_speed);
                w.put_u32(*queue_length);
                w.put_u32(0);
                put_files(w, private_results);
            }
            Self::UserInfoResponse {
                description,
                picture,
                total_uploads,
                queue_size,
                slots_free,
                upload_permission,
            } => {
                w.put_str(description);
                w.put_bool(picture.is_some());
                if let Some(picture) = picture {
                    w.put_bytes(picture);
                }
                w.put_u32(*total_uploads);
                w.put_u32(*queue_size);
                w.put_bool(*slots_free);
                if let Some(permission) = upload_permission {
                    w.put_u32(*permission);
                }
            }
            Self::FolderContentsRequest { token, folder } => {
                w.put_u32(*token);
                w.put_str(folder);
            }
            Self::FolderContentsResponse {
                token,
                folder,
                folders,
            } => {
                w.put_u32(*token);
                w.put_str(folder);
                put_folders(w, folders);
            }
            Self::TransferRequest {
                direction,
                token,
                filename,
                size,
            } => {
                direction.encode(w);
                w.put_u32(*token);
                w.put_str(filename);
                if let Some(size) = size {
                    w.put_u64(*size);
                }
            }
            Self::TransferResponse { token, reply } => {
                w.put_u32(*token);
                match reply {
                    TransferReply::Allowed { size } => {
                        w.put_bool(true);
                        if let Some(size) = size {
                            w.put_u64(*size);
                        }
                    }
                    TransferReply::Denied { reason } => {
                        w.put_bool(false);
                        w.put_str(reason);
                    }
                }
            }
            Self::QueueUpload { filename }
            | Self::UploadFailed { filename }
            | Self::PlaceInQueueRequest { filename } => w.put_str(filename),
            Self::PlaceInQueueResponse { filename, place } => {
                w.put_str(filename);
                w.put_u32(*place);
            }
            Self::UploadDenied { filename, reason } => {
                w.put_str(filename);
                w.put_str(reason);
            }
            Self::Unknown { payload, .. } => w.put_raw(payload),
        }
    }

    fn decode_body(code: u32, body: &[u8]) -> Result<Self, DecodeError> {
        let r = &mut Reader::new(body);
        Ok(match code {
            code::GET_SHARED_FILE_LIST => Self::GetSharedFileList,
            code::SHARED_FILE_LIST => {
                let mut budget = EntryBudget::FILE_LIST;
                let folders = get_folders(r, &mut budget)?;
                skip_unknown_u32(r)?;
                let private_folders = if r.is_empty() {
                    Vec::new()
                } else {
                    get_folders(r, &mut budget)?
                };
                Self::SharedFileList {
                    folders,
                    private_folders,
                }
            }
            code::SEARCH_RESPONSE => {
                let mut budget = EntryBudget::SEARCH_RESPONSE;
                let username = r.get_string()?;
                let token = r.get_u32()?;
                let results = get_files(r, &mut budget)?;
                let slot_free = r.get_bool()?;
                let avg_speed = r.get_u32()?;
                let queue_length = r.get_u32()?;
                skip_unknown_u32(r)?;
                let private_results = if r.is_empty() {
                    Vec::new()
                } else {
                    get_files(r, &mut budget)?
                };
                Self::SearchResponse {
                    username,
                    token,
                    results,
                    slot_free,
                    avg_speed,
                    queue_length,
                    private_results,
                }
            }
            code::USER_INFO_REQUEST => Self::UserInfoRequest,
            code::USER_INFO_RESPONSE => {
                let description = r.get_string()?;
                let picture = if r.get_bool()? {
                    Some(r.get_bytes()?)
                } else {
                    None
                };
                Self::UserInfoResponse {
                    description,
                    picture,
                    total_uploads: r.get_u32()?,
                    queue_size: r.get_u32()?,
                    slots_free: r.get_bool()?,
                    upload_permission: if r.is_empty() {
                        None
                    } else {
                        Some(r.get_u32()?)
                    },
                }
            }
            code::FOLDER_CONTENTS_REQUEST => Self::FolderContentsRequest {
                token: r.get_u32()?,
                folder: r.get_string()?,
            },
            code::FOLDER_CONTENTS_RESPONSE => {
                let mut budget = EntryBudget::FILE_LIST;
                Self::FolderContentsResponse {
                    token: r.get_u32()?,
                    folder: r.get_string()?,
                    folders: get_folders(r, &mut budget)?,
                }
            }
            code::TRANSFER_REQUEST => {
                let direction = TransferDirection::decode(r)?;
                let token = r.get_u32()?;
                let filename = r.get_string()?;
                let size = match direction {
                    TransferDirection::Upload => Some(r.get_u64()?),
                    TransferDirection::Download => None,
                };
                Self::TransferRequest {
                    direction,
                    token,
                    filename,
                    size,
                }
            }
            code::TRANSFER_RESPONSE => {
                let token = r.get_u32()?;
                let reply = if r.get_bool()? {
                    TransferReply::Allowed {
                        size: if r.remaining() >= 8 {
                            Some(r.get_u64()?)
                        } else {
                            None
                        },
                    }
                } else {
                    TransferReply::Denied {
                        reason: r.get_string()?,
                    }
                };
                Self::TransferResponse { token, reply }
            }
            code::QUEUE_UPLOAD => Self::QueueUpload {
                filename: r.get_string()?,
            },
            code::PLACE_IN_QUEUE_RESPONSE => Self::PlaceInQueueResponse {
                filename: r.get_string()?,
                place: r.get_u32()?,
            },
            code::UPLOAD_FAILED => Self::UploadFailed {
                filename: r.get_string()?,
            },
            code::UPLOAD_DENIED => Self::UploadDenied {
                filename: r.get_string()?,
                reason: r.get_string()?,
            },
            code::PLACE_IN_QUEUE_REQUEST => Self::PlaceInQueueRequest {
                filename: r.get_string()?,
            },
            other => Self::Unknown {
                code: other,
                payload: body.to_vec(),
            },
        })
    }
}

/// The three file-list messages compress everything after the message code,
/// as the protocol reference describes for each of them.
impl Message for PeerMessage {
    const WIDTH: CodeWidth = CodeWidth::U32;

    fn code(&self) -> u32 {
        match self {
            Self::GetSharedFileList => code::GET_SHARED_FILE_LIST,
            Self::SharedFileList { .. } => code::SHARED_FILE_LIST,
            Self::SearchResponse { .. } => code::SEARCH_RESPONSE,
            Self::UserInfoRequest => code::USER_INFO_REQUEST,
            Self::UserInfoResponse { .. } => code::USER_INFO_RESPONSE,
            Self::FolderContentsRequest { .. } => code::FOLDER_CONTENTS_REQUEST,
            Self::FolderContentsResponse { .. } => code::FOLDER_CONTENTS_RESPONSE,
            Self::TransferRequest { .. } => code::TRANSFER_REQUEST,
            Self::TransferResponse { .. } => code::TRANSFER_RESPONSE,
            Self::QueueUpload { .. } => code::QUEUE_UPLOAD,
            Self::PlaceInQueueResponse { .. } => code::PLACE_IN_QUEUE_RESPONSE,
            Self::UploadFailed { .. } => code::UPLOAD_FAILED,
            Self::UploadDenied { .. } => code::UPLOAD_DENIED,
            Self::PlaceInQueueRequest { .. } => code::PLACE_IN_QUEUE_REQUEST,
            Self::Unknown { code, .. } => *code,
        }
    }

    fn encode_payload(&self, w: &mut Writer) {
        if Self::is_compressed(self.code()) {
            let mut body = Writer::new();
            self.encode_body(&mut body);
            w.put_raw(&deflate(&body.into_bytes()));
        } else {
            self.encode_body(w);
        }
    }

    fn decode(code: u32, payload: &[u8]) -> Result<Self, DecodeError> {
        match Self::max_inflated_len(code) {
            Some(limit) => Self::decode_body(code, &inflate_limited(payload, limit)?),
            None => Self::decode_body(code, payload),
        }
    }
}

fn put_files(w: &mut Writer, files: &[FileEntry]) {
    w.put_list(files, |w, file| file.encode(w));
}

fn get_files(r: &mut Reader, budget: &mut EntryBudget) -> Result<Vec<FileEntry>, DecodeError> {
    budget.take_files(r.peek_u32()?)?;
    r.get_list(FileEntry::decode)
}

fn put_folders(w: &mut Writer, folders: &[SharedFolder]) {
    w.put_list(folders, |w, folder| folder.encode(w));
}

fn get_folders(r: &mut Reader, budget: &mut EntryBudget) -> Result<Vec<SharedFolder>, DecodeError> {
    budget.take_folders(r.peek_u32()?)?;
    r.get_list(|r| {
        Ok(SharedFolder {
            path: r.get_string()?,
            files: get_files(r, budget)?,
        })
    })
}

/// An empty folder is 8 bytes on the wire but several times that once
/// decoded, so the inflate cap alone still lets a small compressed message
/// expand into gigabytes. This caps the entries of one whole message, its
/// private section included, well above what real clients send.
struct EntryBudget {
    folders: u32,
    files: u32,
}

impl EntryBudget {
    const FILE_LIST: Self = Self {
        folders: MAX_FILE_LIST_FOLDERS,
        files: MAX_FILE_LIST_FILES,
    };
    const SEARCH_RESPONSE: Self = Self {
        folders: 0,
        files: 10_000,
    };

    fn take_folders(&mut self, count: u32) -> Result<(), DecodeError> {
        self.folders = self
            .folders
            .checked_sub(count)
            .ok_or(DecodeError::ListTooLong(count))?;
        Ok(())
    }

    fn take_files(&mut self, count: u32) -> Result<(), DecodeError> {
        self.files = self
            .files
            .checked_sub(count)
            .ok_or(DecodeError::ListTooLong(count))?;
        Ok(())
    }
}

/// Some clients send an unused `u32` before the private section; older ones
/// end the message instead.
fn skip_unknown_u32(r: &mut Reader) -> Result<(), DecodeError> {
    if r.remaining() >= 4 {
        r.get_u32()?;
    }
    Ok(())
}
