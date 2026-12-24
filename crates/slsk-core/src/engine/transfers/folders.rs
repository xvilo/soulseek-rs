//! Downloading a whole folder: we ask the peer for the folder's contents,
//! which include its subfolders, and queue every file, keeping the folder
//! structure from the requested folder down.

use slsk_proto::peer::PeerMessage;
use slsk_proto::types::SharedFolder;

use super::{FolderRequest, TransferTimer, download_destination};
use crate::api::{NoticeLevel, RemoteFile};
use crate::engine::{Engine, Timer};

impl Engine {
    pub(in crate::engine) fn download_folder(&mut self, username: &str, folder: String) {
        if !self.ensure_logged_in() {
            return;
        }
        let token = self.next_token();
        self.transfers.folder_requests.insert(
            token,
            FolderRequest {
                username: username.to_owned(),
                folder: folder.clone(),
            },
        );
        self.send_to_peer(
            username,
            PeerMessage::FolderContentsRequest { token, folder },
        );
        self.start_timer(
            self.config.peer_request_timeout,
            Timer::Transfer(TransferTimer::FolderRequest { token }),
        );
    }

    pub(in crate::engine) fn folder_contents_received(
        &mut self,
        username: &str,
        token: u32,
        folders: Vec<SharedFolder>,
    ) {
        let ours = self
            .transfers
            .folder_requests
            .get(&token)
            .is_some_and(|request| request.username == username);
        if !ours {
            return;
        }
        let request = self
            .transfers
            .folder_requests
            .remove(&token)
            .expect("checked above");
        for (file, subfolders) in files_to_download(&request.folder, folders) {
            let subfolders: Vec<&str> = subfolders.iter().map(String::as_str).collect();
            let destination = download_destination(
                &self.settings.downloads,
                Some(username),
                &subfolders,
                file.file_name(),
            );
            self.download(username.to_owned(), file, destination);
        }
    }

    pub(in crate::engine) fn folder_request_undelivered(&mut self, username: &str, folder: &str) {
        let before = self.transfers.folder_requests.len();
        self.transfers
            .folder_requests
            .retain(|_, request| request.username != username || request.folder != folder);
        if self.transfers.folder_requests.len() != before {
            self.notice_folder_failed(username, folder);
        }
    }

    pub(super) fn folder_request_timed_out(&mut self, token: u32) {
        if let Some(request) = self.transfers.folder_requests.remove(&token) {
            self.notice_folder_failed(&request.username, &request.folder);
        }
    }

    fn notice_folder_failed(&self, username: &str, folder: &str) {
        self.notice(
            NoticeLevel::Warning,
            format!("Could not get the folder {folder} from {username}"),
        );
    }
}

/// Every file in `requested` and below, with the folder names to recreate
/// for it, starting at the requested folder's own name. Folders outside
/// `requested` are ignored, whatever the peer sent.
fn files_to_download(
    requested: &str,
    folders: Vec<SharedFolder>,
) -> Vec<(RemoteFile, Vec<String>)> {
    let parent_len = requested.rfind('\\').map_or(0, |at| at + 1);
    let inside = format!("{requested}\\");
    folders
        .into_iter()
        .filter(|folder| folder.path == requested || folder.path.starts_with(&inside))
        .flat_map(|folder| {
            let subfolders: Vec<String> = folder.path[parent_len..]
                .split('\\')
                .map(str::to_owned)
                .collect();
            folder.files.into_iter().map(move |file| {
                let remote = RemoteFile {
                    path: format!("{}\\{}", folder.path, file.name),
                    size: file.size,
                    attributes: file.attributes,
                };
                (remote, subfolders.clone())
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use slsk_proto::types::{FileAttributes, FileEntry};

    use super::*;

    fn folder(path: &str, files: &[&str]) -> SharedFolder {
        SharedFolder {
            path: path.into(),
            files: files
                .iter()
                .map(|name| FileEntry {
                    name: (*name).into(),
                    size: 1,
                    attributes: FileAttributes::default(),
                })
                .collect(),
        }
    }

    #[test]
    fn subfolders_keep_their_place_below_the_requested_folder() {
        let folders = vec![
            folder("Music\\Album", &["a.mp3"]),
            folder("Music\\Album\\CD2", &["b.mp3"]),
            folder("Music\\Other", &["c.mp3"]),
            folder("Music\\Album2", &["d.mp3"]),
        ];
        let files: Vec<(String, Vec<String>)> = files_to_download("Music\\Album", folders)
            .into_iter()
            .map(|(file, subfolders)| (file.path, subfolders))
            .collect();
        assert_eq!(
            files,
            [
                ("Music\\Album\\a.mp3".to_owned(), vec!["Album".to_owned()]),
                (
                    "Music\\Album\\CD2\\b.mp3".to_owned(),
                    vec!["Album".to_owned(), "CD2".to_owned()]
                ),
            ]
        );
    }

    #[test]
    fn a_top_level_folder_keeps_its_name() {
        let files = files_to_download("Music", vec![folder("Music", &["a.mp3"])]);
        assert_eq!(files[0].1, ["Music"]);
    }
}
