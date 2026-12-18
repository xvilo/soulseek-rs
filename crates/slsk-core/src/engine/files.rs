//! Where `F` connections and transfer messages arrive. Transfers are not
//! built yet: these handlers log and close, and the transfer module will
//! replace their bodies.

use slsk_proto::peer::PeerMessage;
use slsk_proto::types::ConnectionType;
use tokio::net::TcpStream;

use super::Engine;
use super::connect::Purpose;
use super::peer_connection::ConnectionId;

/// An `F` connection a peer opened to us, either with `PeerInit` (no token)
/// or by answering our request through the server (`PierceFirewall`, with
/// the token of that request). Nothing has been read past the init message.
#[derive(Debug)]
pub(super) struct FileConnection {
    pub username: String,
    pub token: Option<u32>,
    pub stream: TcpStream,
}

impl Engine {
    #[expect(clippy::unused_self, reason = "a placeholder until transfers exist")]
    pub(super) fn incoming_file_connection(&mut self, connection: FileConnection) {
        tracing::info!(
            username = %connection.username,
            token = ?connection.token,
            "closed a file connection: transfers are not supported yet"
        );
        drop(connection.stream);
    }

    /// Opens an `F` connection to `username` for an upload. The result
    /// arrives in [`Engine::outgoing_file_connection`] or
    /// [`Engine::file_connection_failed`].
    #[expect(dead_code, reason = "the transfer module will call this")]
    pub(super) fn open_file_connection(&mut self, username: &str, transfer_token: u32) {
        self.connect_to_peer(
            username,
            ConnectionType::File,
            Purpose::File { transfer_token },
            None,
        );
    }

    /// The peer-init has been sent; the transfer token goes next.
    #[expect(clippy::unused_self, reason = "a placeholder until transfers exist")]
    pub(super) fn outgoing_file_connection(
        &mut self,
        username: &str,
        transfer_token: u32,
        stream: TcpStream,
    ) {
        tracing::info!(%username, transfer_token, "file connection open, but transfers are not supported yet");
        drop(stream);
    }

    #[expect(clippy::unused_self, reason = "a placeholder until transfers exist")]
    pub(super) fn file_connection_failed(
        &mut self,
        username: &str,
        transfer_token: u32,
        reason: &str,
    ) {
        tracing::info!(%username, transfer_token, %reason, "could not open a file connection");
    }

    /// Transfer negotiation on a `P` connection: `TransferRequest`,
    /// `QueueUpload`, `PlaceInQueueRequest` and the rest. Answer on
    /// `connection` with [`Engine::send_on`], or to the user with
    /// [`Engine::send_to_peer`].
    #[expect(clippy::unused_self, reason = "a placeholder until transfers exist")]
    pub(super) fn transfer_message(
        &mut self,
        connection: ConnectionId,
        username: &str,
        message: &PeerMessage,
    ) {
        tracing::debug!(connection, %username, ?message, "peer message not handled yet");
    }

    /// A message queued with [`Engine::send_to_peer`] could not be sent
    /// because the user can't be reached.
    #[expect(clippy::unused_self, reason = "a placeholder until transfers exist")]
    pub(super) fn transfer_message_undelivered(
        &mut self,
        username: &str,
        message: &PeerMessage,
        reason: &str,
    ) {
        tracing::debug!(%username, ?message, %reason, "dropped a message for an unreachable user");
    }
}
