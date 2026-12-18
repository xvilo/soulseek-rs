//! The distributed network, which carries other users' searches to us. We
//! join as a leaf: we connect to one parent the server suggests and answer
//! the searches it passes down, but never take children of our own.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddrV4};

use slsk_proto::distributed::{DistributedMessage, decode_embedded};
use slsk_proto::server::ToServer;
use slsk_proto::types::ConnectionType;
use tokio::net::TcpStream;

use super::Engine;
use super::connect::Purpose;
use super::peer_connection::{ConnectionId, ConnectionKind};

#[derive(Default)]
pub(super) struct Distributed {
    parent: Option<Parent>,
    candidates: VecDeque<(String, SocketAddrV4)>,
    trying: Option<String>,
}

struct Parent {
    connection: ConnectionId,
    username: String,
}

impl Engine {
    pub(super) fn parent_connection(&self) -> Option<ConnectionId> {
        self.distributed
            .parent
            .as_ref()
            .map(|parent| parent.connection)
    }

    pub(super) fn possible_parents_received(&mut self, parents: Vec<(String, Ipv4Addr, u32)>) {
        if self.distributed.parent.is_some() || self.distributed.trying.is_some() {
            return;
        }
        let ours = self.session.username().to_owned();
        self.distributed.candidates = parents
            .into_iter()
            .filter(|(username, _, port)| *username != ours && *port != 0)
            .filter_map(|(username, ip, port)| {
                let port = u16::try_from(port).ok()?;
                Some((username, SocketAddrV4::new(ip, port)))
            })
            .collect();
        self.try_next_parent();
    }

    fn try_next_parent(&mut self) {
        let Some((username, address)) = self.distributed.candidates.pop_front() else {
            return;
        };
        self.distributed.trying = Some(username.clone());
        self.connect_to_peer(
            &username,
            ConnectionType::Distributed,
            Purpose::Parent,
            Some(address),
        );
    }

    pub(super) fn parent_connected(&mut self, username: String, stream: TcpStream) {
        if self.distributed.trying.as_deref() != Some(username.as_str())
            || self.distributed.parent.is_some()
            || !self.session.is_logged_in()
        {
            return;
        }
        self.distributed.trying = None;
        self.distributed.candidates.clear();
        let connection =
            self.start_connection(username.clone(), ConnectionKind::Distributed, stream);
        self.distributed.parent = Some(Parent {
            connection,
            username,
        });
        self.send(ToServer::HaveNoParent { no_parent: false });
    }

    pub(super) fn parent_attempt_failed(&mut self, username: &str, reason: &str) {
        tracing::debug!(%username, %reason, "could not reach a possible parent");
        if self.distributed.trying.as_deref() == Some(username) {
            self.distributed.trying = None;
            self.try_next_parent();
        }
    }

    pub(super) fn distributed_message(
        &mut self,
        connection: ConnectionId,
        message: DistributedMessage,
    ) {
        let Some(parent) = &self.distributed.parent else {
            return;
        };
        if parent.connection != connection {
            return;
        }
        let parent_name = parent.username.clone();
        match message {
            DistributedMessage::BranchLevel { level } => {
                let ours = u32::try_from(level).unwrap_or(0).saturating_add(1);
                self.send(ToServer::BranchLevel { level: ours });
                // A parent at level 0 is the root of the branch itself.
                if level == 0 {
                    self.send(ToServer::BranchRoot {
                        username: parent_name,
                    });
                }
            }
            DistributedMessage::BranchRoot { username } => {
                self.send(ToServer::BranchRoot { username });
            }
            DistributedMessage::Embedded { code, message } => {
                self.embedded_message_received(code, &message);
            }
            other => self.distributed_search(other),
        }
    }

    /// The server wraps distributed messages this way when we are, or our
    /// parent is, at the root of a branch.
    pub(super) fn embedded_message_received(&mut self, code: u8, message: &[u8]) {
        match decode_embedded(code, message) {
            Ok(inner) => self.distributed_search(inner),
            Err(err) => tracing::debug!(code, %err, "skipped an embedded message"),
        }
    }

    fn distributed_search(&mut self, message: DistributedMessage) {
        if let DistributedMessage::Search {
            username,
            token,
            query,
        } = message
        {
            self.answer_search(username, token, &query);
        }
    }

    pub(super) fn parent_closed(&mut self, connection: ConnectionId) {
        if self.parent_connection() == Some(connection) {
            self.distributed.parent = None;
            if self.session.is_logged_in() {
                self.send(ToServer::HaveNoParent { no_parent: true });
            }
        }
    }

    pub(super) fn reset_distributed(&mut self) {
        if let Some(parent) = self.distributed.parent.take() {
            self.peers.close(parent.connection);
        }
        self.distributed.trying = None;
        self.distributed.candidates.clear();
        if self.session.is_logged_in() {
            self.send(ToServer::HaveNoParent { no_parent: true });
        }
    }
}
