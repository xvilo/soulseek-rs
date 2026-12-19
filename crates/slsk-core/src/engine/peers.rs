//! The open peer connections. We keep one `P` connection per user to send
//! on and reuse it, but read every connection a peer opens, since search
//! results arrive on whichever connection the peer chose.

use std::collections::HashMap;

use bytes::Bytes;

use slsk_proto::peer::PeerMessage;
use slsk_proto::peer_init::PeerInit;
use slsk_proto::types::ConnectionType;
use tokio::net::TcpStream;

use super::Engine;
use super::connect::Purpose;
use super::files::FileConnection;
use super::listener::IncomingConnection;
use super::peer_connection::{
    ConnectionId, ConnectionKind, ConnectionLimits, ExpectedLists, Owed, PeerConnection, PeerEvent,
};

#[derive(Default)]
pub(super) struct Peers {
    connections: HashMap<ConnectionId, PeerConnection>,
    /// The connection we send on for each user.
    by_user: HashMap<String, ConnectionId>,
    /// Messages waiting for a connection to their user. A user with an entry
    /// here is being connected to.
    queued: HashMap<String, Vec<PeerMessage>>,
    expected_lists: ExpectedLists,
    next_id: ConnectionId,
}

impl Peers {
    pub fn len(&self) -> usize {
        self.connections.len()
    }

    pub fn close(&mut self, connection: ConnectionId) {
        self.forget(connection);
    }

    fn forget(&mut self, connection: ConnectionId) -> Option<PeerConnection> {
        let removed = self.connections.remove(&connection)?;
        if self.by_user.get(&removed.username) == Some(&connection) {
            self.by_user.remove(&removed.username);
        }
        Some(removed)
    }

    /// The connection that has been quiet longest, other than those in
    /// `keep`.
    fn least_recently_used(&self, keep: &[ConnectionId]) -> Option<ConnectionId> {
        self.connections
            .iter()
            .filter(|(id, _)| !keep.contains(id))
            .min_by_key(|(_, connection)| connection.last_activity)
            .map(|(id, _)| *id)
    }
}

impl Engine {
    /// Sends on the user's connection, opening one first if needed.
    pub(super) fn send_to_peer(&mut self, username: &str, message: PeerMessage) {
        if matches!(
            message,
            PeerMessage::GetSharedFileList | PeerMessage::FolderContentsRequest { .. }
        ) {
            let until = tokio::time::Instant::now() + self.config.peer_request_timeout;
            self.peers.expected_lists.expect(username, until);
        }
        if let Some(id) = self.peers.by_user.get(username).copied()
            && let Some(connection) = self.peers.connections.get_mut(&id)
        {
            connection.send(&message);
            return;
        }
        let already_connecting = self.peers.queued.contains_key(username);
        if !already_connecting
            && matches!(message, PeerMessage::SearchResponse { .. })
            && self.at_connect_cap()
        {
            tracing::debug!(%username, "too many connections opening; dropped a search answer");
            return;
        }
        self.peers
            .queued
            .entry(username.to_owned())
            .or_default()
            .push(message);
        if !already_connecting {
            self.connect_to_peer(username, ConnectionType::Peer, Purpose::Messages, None);
        }
    }

    /// Answers on the connection a request came in on.
    pub(super) fn send_on(&mut self, connection: ConnectionId, message: &PeerMessage) {
        if let Some(connection) = self.peers.connections.get_mut(&connection) {
            connection.send(message);
        }
    }

    pub(super) fn send_answer_on(&mut self, connection: ConnectionId, owed: Owed, frame: Bytes) {
        if let Some(connection) = self.peers.connections.get_mut(&connection) {
            connection.send_answer(owed, frame);
        }
    }

    pub(super) fn leave_unanswered_on(&mut self, connection: ConnectionId, owed: Owed) {
        if let Some(connection) = self.peers.connections.get_mut(&connection) {
            connection.leave_unanswered(owed);
        }
    }

    pub(super) fn peer_connected(&mut self, username: String, stream: TcpStream) {
        let id = self.start_connection(username.clone(), ConnectionKind::Peer, stream);
        self.flush_queue(&username, id);
        self.peers.by_user.insert(username, id);
    }

    fn flush_queue(&mut self, username: &str, id: ConnectionId) {
        let queued = self.peers.queued.remove(username).unwrap_or_default();
        if let Some(connection) = self.peers.connections.get_mut(&id) {
            for message in &queued {
                connection.send(message);
            }
        }
    }

    pub(super) fn peer_unreachable(&mut self, username: &str, reason: &str) {
        for message in self.peers.queued.remove(username).unwrap_or_default() {
            match message {
                PeerMessage::GetSharedFileList => self.browse_failed(username, reason),
                PeerMessage::UserInfoRequest => self.user_info_failed(username, reason),
                other => self.transfer_message_undelivered(username, &other, reason),
            }
        }
    }

    pub(super) fn start_connection(
        &mut self,
        username: String,
        kind: ConnectionKind,
        stream: TcpStream,
    ) -> ConnectionId {
        let keep = self.connections_in_use();
        while self.peers.len() >= self.config.max_peer_connections {
            let Some(oldest) = self.peers.least_recently_used(&keep) else {
                break;
            };
            tracing::debug!(connection = oldest, "closed the quietest peer connection");
            self.peers.close(oldest);
        }
        self.peers.next_id += 1;
        let id = self.peers.next_id;
        // A quiet parent is as useless as a dead one: it should be passing
        // searches down all the time.
        let limits = ConnectionLimits {
            idle_timeout: self.config.peer_idle_timeout,
            max_message_len: self.config.max_peer_message_len,
            expected_lists: self.peers.expected_lists.clone(),
        };
        let connection =
            PeerConnection::start(id, username, kind, stream, limits, self.inbox.clone());
        self.peers.connections.insert(id, connection);
        id
    }

    /// The parent, and connections we're waiting on for an answer, even if
    /// a large one is still arriving and the connection looks quiet.
    fn connections_in_use(&self) -> Vec<ConnectionId> {
        let waiting = self.peers.by_user.iter().filter(|(username, _)| {
            self.browses.is_waiting_on(username) || self.user_infos.is_waiting_on(username)
        });
        waiting
            .map(|(_, id)| *id)
            .chain(self.parent_connection())
            .collect()
    }

    pub(super) fn incoming_connection(&mut self, incoming: IncomingConnection) {
        let IncomingConnection { init, stream } = incoming;
        match init {
            PeerInit::PeerInit {
                username,
                kind: ConnectionType::Peer,
                ..
            } => {
                let id = self.start_connection(username.clone(), ConnectionKind::Peer, stream);
                if !self.peers.by_user.contains_key(&username) {
                    self.peers.by_user.insert(username.clone(), id);
                    self.flush_queue(&username, id);
                }
            }
            PeerInit::PeerInit {
                username,
                kind: ConnectionType::File,
                ..
            } => self.incoming_file_connection(FileConnection {
                username,
                token: None,
                stream,
            }),
            PeerInit::PierceFirewall { token } => {
                if self.pierced_in(token, stream).is_some() {
                    tracing::debug!(token, "peer connected with a token we don't know");
                }
            }
            // We stay a leaf of the distributed network, so would-be
            // children are turned away.
            PeerInit::PeerInit {
                kind: ConnectionType::Distributed,
                ..
            }
            | PeerInit::Unknown { .. } => {}
        }
    }

    pub(super) fn handle_peer_event(&mut self, event: PeerEvent) {
        match event {
            PeerEvent::Message {
                connection,
                message,
            } => {
                let Some(open) = self.peers.connections.get_mut(&connection) else {
                    return;
                };
                open.last_activity = tokio::time::Instant::now();
                let username = open.username.clone();
                self.peer_message(connection, &username, message);
            }
            PeerEvent::Distributed {
                connection,
                message,
            } => self.distributed_message(connection, message),
            PeerEvent::Closed { connection, reason } => {
                let Some(closed) = self.peers.forget(connection) else {
                    return;
                };
                tracing::debug!(username = %closed.username, %reason, "peer connection closed");
                if closed.kind == ConnectionKind::Distributed {
                    self.parent_closed(connection);
                }
            }
        }
    }

    fn peer_message(&mut self, connection: ConnectionId, username: &str, message: PeerMessage) {
        match message {
            PeerMessage::SearchResponse {
                token,
                results,
                slot_free,
                avg_speed,
                queue_length,
                ..
            } => self.search_response_received(
                username,
                token,
                results,
                super::search::PeerStatus {
                    slot_free,
                    avg_speed,
                    queue_length,
                },
            ),
            PeerMessage::GetSharedFileList => self.share_list_requested(connection, username),
            PeerMessage::SharedFileList { folders, .. } => {
                self.shared_file_list_received(username, folders);
            }
            PeerMessage::FolderContentsRequest { token, folder } => {
                self.folder_contents_requested(connection, username, token, folder);
            }
            PeerMessage::UserInfoRequest => self.user_info_requested(connection, username),
            PeerMessage::UserInfoResponse {
                description,
                picture,
                total_uploads,
                queue_size,
                slots_free,
                ..
            } => self.user_info_received(
                username,
                crate::api::UserInfo {
                    description,
                    picture,
                    upload_slots: total_uploads,
                    queue_size,
                    slots_free,
                },
            ),
            other => self.transfer_message(connection, username, other),
        }
    }
}
