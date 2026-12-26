//! The open peer connections. We keep one `P` connection per user to send
//! on and reuse it, but read every connection a peer opens, since search
//! results arrive on whichever connection the peer chose.

use std::collections::HashMap;
use std::net::SocketAddr;

use bytes::Bytes;

use slsk_proto::peer::PeerMessage;
use slsk_proto::peer_init::PeerInit;
use slsk_proto::types::ConnectionType;
use tokio::net::TcpStream;
use tokio::time::Instant;

use super::connect::Purpose;
use super::files::FileConnection;
use super::listener::IncomingConnection;
use super::peer_connection::{
    CloseReason, ConnectionId, ConnectionKind, ConnectionLimits, ExpectedLists, Owed,
    PeerConnection, PeerEvent,
};
use super::requests::{PendingRequests, Request, Sent};
use super::{Engine, Timer};
use crate::stats::Held;

/// Why a request fails when the address we reached is our own listener.
pub(super) const LEADS_BACK_TO_US: &str =
    "Their address leads back to this Seek, so they can't be reached there";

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
    /// Connections that arrived from ourselves, by their source address.
    from_ourselves: Vec<(Option<SocketAddr>, Instant)>,
    /// When a connection from ourselves arrived that matched none of ours,
    /// as happens through a router that rewrites the source address.
    pub unmatched_from_ourselves: Option<Instant>,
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

    pub fn username_of(&self, connection: ConnectionId) -> Option<String> {
        self.connections
            .get(&connection)
            .map(|open| open.username.clone())
    }

    /// Whether `address`, our end of a new connection, is where a
    /// connection from ourselves came from.
    pub fn leads_back_to_us(&self, address: Option<SocketAddr>) -> bool {
        address.is_some() && self.from_ourselves.iter().any(|(from, _)| *from == address)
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
    fn requests(&self, request: Request) -> &PendingRequests {
        match request {
            Request::Browse => &self.browses,
            Request::UserInfo => &self.user_infos,
        }
    }

    fn requests_mut(&mut self, request: Request) -> &mut PendingRequests {
        match request {
            Request::Browse => &mut self.browses,
            Request::UserInfo => &mut self.user_infos,
        }
    }

    /// Sends a browse or user-info request. One sent on a connection that
    /// has been quiet a while is checked on after `stale_request_timeout`,
    /// so a connection that died unnoticed costs that long rather than the
    /// whole request timeout.
    pub(super) fn send_request(&mut self, username: &str, request: Request) {
        let open = self
            .peers
            .by_user
            .get(username)
            .and_then(|id| Some((*id, self.peers.connections.get(id)?)));
        let Some((id, connection)) = open else {
            tracing::debug!(%username, ?request, "opening a connection for a request");
            self.send_to_peer(username, request.message());
            return;
        };
        let reused_at =
            (!self.requests(request).has_retried(username)).then(|| connection.bytes_read());
        let quiet = connection.quiet_for() >= self.config.stale_request_timeout;
        tracing::debug!(%username, ?request, connection = id, quiet, "sent a request on an open connection");
        self.send_to_peer(username, request.message());
        self.requests_mut(request).sent(
            username,
            Sent {
                connection: id,
                reused_at,
            },
        );
        if quiet && let Some(bytes) = reused_at {
            self.start_timer(
                self.config.stale_request_timeout,
                Timer::StaleRequest {
                    username: username.to_owned(),
                    request,
                    connection: id,
                    bytes,
                },
            );
        }
    }

    /// Nothing has arrived on the quiet connection since the request went
    /// out, so it is taken for dead and the request is sent on a new one.
    pub(super) fn stale_request_check(
        &mut self,
        username: &str,
        request: Request,
        connection: ConnectionId,
        bytes: u64,
    ) {
        let still_waiting = self.requests(request).sent_on(username)
            == Some(Sent {
                connection,
                reused_at: Some(bytes),
            });
        let silent = self
            .peers
            .connections
            .get(&connection)
            .is_some_and(|open| open.bytes_read() == bytes);
        if still_waiting && silent {
            tracing::debug!(%username, ?request, connection, "no answer on a quiet connection; trying a new one");
            self.peers.close(connection);
            self.retry_request(username, request);
        }
    }

    fn retry_request(&mut self, username: &str, request: Request) {
        if self.requests_mut(request).retry(username) {
            self.send_request(username, request);
        }
    }

    /// Requests that went out on a connection that has closed. One sent
    /// on a connection that was already open, which closed before anything
    /// came back, likely raced the peer closing an idle connection and is
    /// sent again once; the others fail now rather than at their timeout.
    fn connection_closed_under_requests(
        &mut self,
        connection: ConnectionId,
        bytes_read: u64,
        reason: &CloseReason,
    ) {
        for request in [Request::Browse, Request::UserInfo] {
            for (username, sent) in self.requests(request).sent_on_connection(connection) {
                if sent.reused_at == Some(bytes_read) {
                    tracing::debug!(%username, ?request, %reason, "connection closed before an answer; trying a new one");
                    self.retry_request(&username, request);
                    continue;
                }
                let text = self.closed_request_text(request, reason);
                self.request_failed(request, &username, &text);
            }
        }
    }

    fn closed_request_text(&self, request: Request, reason: &CloseReason) -> String {
        let looped_back = self
            .peers
            .unmatched_from_ourselves
            .is_some_and(|at| at.elapsed() < self.config.peer_connect_timeout);
        if looped_back {
            return LEADS_BACK_TO_US.to_owned();
        }
        if request == Request::Browse && reason.is_file_list_too_large() {
            return "Their share list is too large for Seek to read".to_owned();
        }
        match (request, reason) {
            (Request::Browse, CloseReason::Unreadable { error, .. }) => {
                format!("Their share list couldn't be read: {error}")
            }
            (Request::Browse, _) => {
                format!("The connection closed before the list arrived: {reason}")
            }
            (Request::UserInfo, _) => {
                format!("The connection closed before their info arrived: {reason}")
            }
        }
    }

    fn request_failed(&mut self, request: Request, username: &str, reason: &str) {
        match request {
            Request::Browse => self.browse_failed(username, reason),
            Request::UserInfo => self.user_info_failed(username, reason),
        }
    }

    /// Someone connected to us with our own name: one of our own attempts
    /// to reach a peer came back to our listener. The connection is
    /// dropped, and whichever of ours it belongs to fails, whether that one
    /// is already open or still connecting.
    fn connection_from_ourselves(&mut self, stream: TcpStream) {
        let source = stream.peer_addr().ok();
        drop(stream);
        tracing::debug!(?source, "a connection came from ourselves; closed it");
        let now = Instant::now();
        let keep = self.config.peer_connect_timeout;
        self.peers
            .from_ourselves
            .retain(|(_, at)| now.duration_since(*at) < keep);
        self.peers.from_ourselves.push((source, now));
        let looped: Vec<ConnectionId> = self
            .peers
            .connections
            .iter()
            .filter(|(_, open)| source.is_some() && open.local_addr == source)
            .map(|(id, _)| *id)
            .collect();
        if looped.is_empty() {
            self.peers.unmatched_from_ourselves = Some(now);
        }
        for id in looped {
            self.peers.close(id);
            for request in [Request::Browse, Request::UserInfo] {
                for (username, _) in self.requests(request).sent_on_connection(id) {
                    self.request_failed(request, &username, LEADS_BACK_TO_US);
                }
            }
        }
    }

    fn is_own_name(&self, username: &str) -> bool {
        let own = self.session.username();
        !own.is_empty() && own == username
    }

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
        let Some(connection) = self.peers.connections.get_mut(&id) else {
            return;
        };
        for message in &queued {
            connection.send(message);
        }
        for request in queued.iter().filter_map(Request::of) {
            tracing::debug!(%username, ?request, connection = id, "sent a request on a new connection");
            self.requests_mut(request).sent(
                username,
                Sent {
                    connection: id,
                    reused_at: None,
                },
            );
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
            max_file_list_len: self.config.max_file_list_len,
            expected_lists: self.peers.expected_lists.clone(),
        };
        let stats = &self.config.stats;
        let open = Held::new(match kind {
            ConnectionKind::Peer => &stats.open_peers,
            ConnectionKind::Distributed => &stats.open_parents,
        });
        let inbox = self.inbox.clone();
        let connection = PeerConnection::start(id, username, kind, stream, limits, open, inbox);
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
            PeerInit::PeerInit { username, .. } if self.is_own_name(&username) => {
                self.connection_from_ourselves(stream);
            }
            PeerInit::PeerInit {
                username,
                kind: ConnectionType::Peer,
                ..
            } => {
                self.config.stats.peers_incoming.add(1);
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
            } => {
                self.config.stats.peers_incoming.add(1);
                self.incoming_file_connection(FileConnection {
                    username,
                    token: None,
                    stream,
                });
            }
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
                self.connection_closed_under_requests(connection, closed.bytes_read(), &reason);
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
