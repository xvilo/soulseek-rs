//! Where `F` connections and transfer messages arrive, and where they are
//! handed to the transfer module.

use slsk_proto::peer::PeerMessage;
use slsk_proto::types::{ConnectionType, TransferDirection};
use tokio::net::TcpStream;

use super::Engine;
use super::connect::Purpose;
use super::peer_connection::ConnectionId;

/// An `F` connection a peer opened to us, either with `PeerInit` (no token)
/// or by answering our request through the server (`PierceFirewall`, with
/// the token of that request). Nothing has been read past the init message.
/// Either way the uploader sends the transfer token next, so `token` is
/// not needed to tell transfers apart.
#[derive(Debug)]
pub(super) struct FileConnection {
    pub username: String,
    pub token: Option<u32>,
    pub stream: TcpStream,
}

impl Engine {
    /// Opens an `F` connection to `username` for an upload. The result
    /// arrives in [`Engine::outgoing_file_connection`] or
    /// [`Engine::file_connection_failed`].
    pub(super) fn open_file_connection(&mut self, username: &str, transfer_token: u32) {
        self.connect_to_peer(
            username,
            ConnectionType::File,
            Purpose::File { transfer_token },
            None,
        );
    }

    /// The peer-init has been sent; the transfer token goes next.
    pub(super) fn outgoing_file_connection(
        &mut self,
        username: &str,
        transfer_token: u32,
        stream: TcpStream,
    ) {
        self.upload_connection_ready(username, transfer_token, stream);
    }

    pub(super) fn file_connection_failed(
        &mut self,
        username: &str,
        transfer_token: u32,
        reason: &str,
    ) {
        tracing::debug!(%username, transfer_token, %reason, "could not open a file connection");
        self.upload_connection_failed(username, transfer_token, reason);
    }

    /// Transfer negotiation on a `P` connection: `TransferRequest`,
    /// `QueueUpload`, `PlaceInQueueRequest` and the rest.
    pub(super) fn transfer_message(
        &mut self,
        connection: ConnectionId,
        username: &str,
        message: PeerMessage,
    ) {
        match message {
            PeerMessage::QueueUpload { filename } => {
                self.upload_requested(connection, username, filename);
            }
            PeerMessage::TransferRequest {
                direction: TransferDirection::Upload,
                token,
                filename,
                size,
            } => self.download_offered(connection, username, token, &filename, size),
            PeerMessage::TransferRequest {
                direction: TransferDirection::Download,
                token,
                filename,
                ..
            } => self.legacy_download_request(connection, username, token, filename),
            PeerMessage::TransferResponse { token, reply } => {
                self.transfer_response_received(username, token, &reply);
            }
            PeerMessage::PlaceInQueueRequest { filename } => {
                self.place_in_queue_requested(connection, username, filename);
            }
            PeerMessage::PlaceInQueueResponse { filename, place } => {
                self.place_in_queue_received(username, &filename, place);
            }
            PeerMessage::UploadFailed { filename } => {
                self.upload_failed_received(username, &filename);
            }
            PeerMessage::UploadDenied { filename, reason } => {
                self.upload_denied_received(username, &filename, &reason);
            }
            PeerMessage::FolderContentsResponse { token, folders, .. } => {
                self.folder_contents_received(username, token, folders);
            }
            other => tracing::debug!(connection, %username, ?other, "peer message not handled"),
        }
    }

    /// A message queued with [`Engine::send_to_peer`] could not be sent
    /// because the user can't be reached.
    pub(super) fn transfer_message_undelivered(
        &mut self,
        username: &str,
        message: &PeerMessage,
        reason: &str,
    ) {
        tracing::debug!(%username, ?message, %reason, "dropped a message for an unreachable user");
        match message {
            PeerMessage::QueueUpload { filename } => {
                self.download_request_undelivered(username, filename);
            }
            PeerMessage::TransferRequest { token, .. } => {
                self.upload_offer_undelivered(username, *token);
            }
            PeerMessage::FolderContentsRequest { folder, .. } => {
                self.folder_request_undelivered(username, folder);
            }
            _ => {}
        }
    }
}
