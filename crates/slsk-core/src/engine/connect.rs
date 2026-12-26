//! Reaching a peer, both ways at once. We connect to the address the server
//! gives us and send `PeerInit`; at the same time we ask the server to have
//! the peer connect to us, in which case they open with `PierceFirewall`
//! and our token. Whichever arrives first wins. If neither works before the
//! timeout, the peer is unreachable.
//!
//! The other half: when a peer can't reach us, the server passes on their
//! request and we connect to them with `PierceFirewall` and their token.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use slsk_proto::Message;
use slsk_proto::peer_init::PeerInit;
use slsk_proto::server::ToServer;
use slsk_proto::types::ConnectionType;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;

use super::files::FileConnection;
use super::peers::LEADS_BACK_TO_US;
use super::{Background, Engine, Timer};
use crate::api::PortStatus;

/// What to do with the connection once it's up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// A `P` connection for messages queued in [`super::peers::Peers`].
    Messages,
    /// A `D` connection to a possible distributed parent.
    Parent,
    /// An `F` connection for the upload with this transfer token.
    File { transfer_token: u32 },
}

#[derive(Debug)]
pub(super) enum ConnectNews {
    /// Our own connection attempt to the peer's address finished.
    Direct {
        token: u32,
        result: Result<TcpStream, String>,
    },
    /// Our answer to the peer's indirect request finished.
    ConnectedBack {
        username: String,
        kind: ConnectionType,
        token: u32,
        result: Result<TcpStream, String>,
    },
}

#[derive(Default)]
pub(super) struct PendingConnects {
    by_token: HashMap<u32, PendingConnect>,
    /// Our answers to peers' indirect requests that are still connecting.
    connecting_back: usize,
}

impl PendingConnects {
    fn len(&self) -> usize {
        self.by_token.len() + self.connecting_back
    }
}

struct PendingConnect {
    username: String,
    kind: ConnectionType,
    purpose: Purpose,
    direct: DirectAttempt,
    indirect_failed: bool,
}

enum DirectAttempt {
    WaitingForAddress,
    Trying(JoinHandle<()>),
    Failed,
}

impl Drop for PendingConnect {
    fn drop(&mut self) {
        if let DirectAttempt::Trying(task) = &self.direct {
            task.abort();
        }
    }
}

impl Engine {
    /// Each connection being opened holds a file descriptor for up to the
    /// connect timeout, so ones other users set off are refused beyond the
    /// cap. Ones the user started are not.
    pub(super) fn at_connect_cap(&self) -> bool {
        self.pending_connects.len() >= self.config.max_pending_connects
    }

    /// Starts reaching `username`. `address` skips asking the server for it,
    /// for peers whose address we already have.
    pub(super) fn connect_to_peer(
        &mut self,
        username: &str,
        kind: ConnectionType,
        purpose: Purpose,
        address: Option<SocketAddrV4>,
    ) {
        let token = self.next_token();
        tracing::debug!(%username, ?kind, token, "reaching a peer directly and through the server");
        self.pending_connects.by_token.insert(
            token,
            PendingConnect {
                username: username.to_owned(),
                kind,
                purpose,
                direct: DirectAttempt::WaitingForAddress,
                indirect_failed: false,
            },
        );
        self.send(ToServer::ConnectToPeer {
            token,
            username: username.to_owned(),
            kind,
        });
        match address {
            Some(address) => self.start_direct(token, address),
            None => self.send(ToServer::GetPeerAddress {
                username: username.to_owned(),
            }),
        }
        self.start_timer(self.config.peer_connect_timeout, Timer::Connect(token));
    }

    /// Port 0 is how the server says it doesn't know where the user is.
    pub(super) fn peer_address_received(&mut self, username: &str, ip: Ipv4Addr, port: u32) {
        let waiting: Vec<u32> = self
            .pending_connects
            .by_token
            .iter()
            .filter(|(_, pending)| {
                pending.username == username
                    && matches!(pending.direct, DirectAttempt::WaitingForAddress)
            })
            .map(|(token, _)| *token)
            .collect();
        let port = u16::try_from(port).unwrap_or(0);
        for token in waiting {
            if port == 0 || ip.is_unspecified() {
                tracing::debug!(%username, token, "the server has no address for the peer");
                self.direct_failed(token);
            } else {
                self.start_direct(token, SocketAddrV4::new(ip, port));
            }
        }
    }

    fn start_direct(&mut self, token: u32, address: SocketAddrV4) {
        let Some(pending) = self.pending_connects.by_token.get_mut(&token) else {
            return;
        };
        let init = PeerInit::PeerInit {
            username: self.session.username().to_owned(),
            kind: pending.kind,
            token: 0,
        };
        let timeout = self.config.peer_connect_timeout;
        let inbox = self.inbox.clone();
        tracing::debug!(username = %pending.username, token, %address, "connecting to the peer's address");
        pending.direct = DirectAttempt::Trying(tokio::spawn(async move {
            let result = open_with(address, &init, timeout).await;
            let _ = inbox.send(Background::Connect(ConnectNews::Direct { token, result }));
        }));
    }

    pub(super) fn handle_connect_news(&mut self, news: ConnectNews) {
        match news {
            ConnectNews::Direct {
                token,
                result: Ok(stream),
            } => {
                let Some(pending) = self.take_pending(token) else {
                    return;
                };
                if self.peers.leads_back_to_us(stream.local_addr().ok()) {
                    self.peers.unmatched_from_ourselves = None;
                    tracing::debug!(username = %pending.username, token, "the peer's address leads back to us");
                    self.connect_failed(&pending, LEADS_BACK_TO_US);
                    return;
                }
                tracing::debug!(username = %pending.username, token, "connected to the peer directly");
                self.config.stats.peers_direct.add(1);
                self.connected(&pending, stream);
            }
            ConnectNews::Direct {
                token,
                result: Err(reason),
            } => {
                tracing::debug!(token, %reason, "direct connection failed");
                self.direct_failed(token);
            }
            ConnectNews::ConnectedBack {
                username,
                kind,
                token,
                result,
            } => self.connected_back(username, kind, token, result),
        }
    }

    /// The server tells us the peer couldn't connect to us.
    pub(super) fn indirect_failed(&mut self, token: u32) {
        if let Some(pending) = self.pending_connects.by_token.get_mut(&token) {
            tracing::debug!(username = %pending.username, token, "the peer could not connect to us");
            pending.indirect_failed = true;
            self.give_up_if_both_failed(token);
        }
    }

    fn direct_failed(&mut self, token: u32) {
        if let Some(pending) = self.pending_connects.by_token.get_mut(&token) {
            pending.direct = DirectAttempt::Failed;
            self.give_up_if_both_failed(token);
        }
    }

    fn give_up_if_both_failed(&mut self, token: u32) {
        let both_failed = self
            .pending_connects
            .by_token
            .get(&token)
            .is_some_and(|pending| {
                pending.indirect_failed && matches!(pending.direct, DirectAttempt::Failed)
            });
        if both_failed && let Some(pending) = self.take_pending(token) {
            self.config.stats.peers_unreachable.add(1);
            let reason = self.unreachable_reason("Neither of you could reach the other");
            self.connect_failed(&pending, &reason);
        }
    }

    /// Both directions failing usually means neither side's listening port
    /// is open from the internet, so the reason points at ours, which is
    /// the one the user can fix.
    fn unreachable_reason(&self, what: &str) -> String {
        let hint = format!("{what}: check that your listening port is reachable");
        match &self.port_status {
            PortStatus::Failed { reason } => format!("{hint} ({reason})"),
            _ => hint,
        }
    }

    /// Without the server, neither the peer's address nor their connection
    /// back can arrive, so every attempt fails now rather than at its
    /// timeout.
    pub(super) fn fail_all_connects(&mut self, reason: &str) {
        let pending: Vec<PendingConnect> = self
            .pending_connects
            .by_token
            .drain()
            .map(|(_, pending)| pending)
            .collect();
        for pending in &pending {
            self.connect_failed(pending, reason);
        }
    }

    pub(super) fn connect_timed_out(&mut self, token: u32) {
        if let Some(pending) = self.take_pending(token) {
            tracing::debug!(username = %pending.username, token, "reaching the peer timed out");
            self.config.stats.peers_unreachable.add(1);
            let reason = self.unreachable_reason("Neither of you could reach the other in time");
            self.connect_failed(&pending, &reason);
        }
    }

    /// A peer connected to us with the token of one of our requests.
    /// Returns the stream back when the token is not ours.
    pub(super) fn pierced_in(&mut self, token: u32, stream: TcpStream) -> Option<TcpStream> {
        let Some(pending) = self.take_pending(token) else {
            return Some(stream);
        };
        tracing::debug!(username = %pending.username, token, "the peer connected to us through the server");
        self.config.stats.peers_indirect.add(1);
        self.connected(&pending, stream);
        None
    }

    fn take_pending(&mut self, token: u32) -> Option<PendingConnect> {
        self.pending_connects.by_token.remove(&token)
    }

    fn connected(&mut self, pending: &PendingConnect, stream: TcpStream) {
        let username = pending.username.clone();
        match pending.purpose {
            Purpose::Messages => self.peer_connected(username, stream),
            Purpose::Parent => self.parent_connected(username, stream),
            Purpose::File { transfer_token } => {
                self.outgoing_file_connection(&username, transfer_token, stream);
            }
        }
    }

    fn connect_failed(&mut self, pending: &PendingConnect, reason: &str) {
        let username = pending.username.clone();
        match pending.purpose {
            Purpose::Messages => self.peer_unreachable(&username, reason),
            Purpose::Parent => self.parent_attempt_failed(&username, reason),
            Purpose::File { transfer_token } => {
                self.file_connection_failed(&username, transfer_token, reason);
            }
        }
    }

    /// The server passes on a peer's request to connect to them. We never
    /// take distributed children, so those requests are not answered.
    pub(super) fn connect_back(
        &mut self,
        username: String,
        kind: ConnectionType,
        address: SocketAddrV4,
        token: u32,
    ) {
        if kind == ConnectionType::Distributed || self.is_banned(&username) {
            return;
        }
        if self.at_connect_cap() {
            tracing::debug!(%username, "too many connections opening to connect back");
            self.send(ToServer::CantConnectToPeer { token, username });
            return;
        }
        self.pending_connects.connecting_back += 1;
        let timeout = self.config.peer_connect_timeout;
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let init = PeerInit::PierceFirewall { token };
            let result = open_with(address, &init, timeout).await;
            let _ = inbox.send(Background::Connect(ConnectNews::ConnectedBack {
                username,
                kind,
                token,
                result,
            }));
        });
    }

    fn connected_back(
        &mut self,
        username: String,
        kind: ConnectionType,
        token: u32,
        result: Result<TcpStream, String>,
    ) {
        self.pending_connects.connecting_back -= 1;
        let stream = match result {
            Ok(stream) => stream,
            Err(reason) => {
                tracing::debug!(%username, %reason, "could not connect back to a peer");
                self.send(ToServer::CantConnectToPeer { token, username });
                return;
            }
        };
        self.config.stats.peers_connected_back.add(1);
        match kind {
            ConnectionType::Peer => self.peer_connected(username, stream),
            ConnectionType::File => self.incoming_file_connection(FileConnection {
                username,
                token: Some(token),
                stream,
            }),
            ConnectionType::Distributed => {}
        }
    }
}

async fn open_with(
    address: SocketAddrV4,
    init: &PeerInit,
    timeout: Duration,
) -> Result<TcpStream, String> {
    let open = async {
        let mut stream = TcpStream::connect(address)
            .await
            .map_err(|err| err.to_string())?;
        stream
            .write_all(&init.to_frame())
            .await
            .map_err(|err| err.to_string())?;
        Ok(stream)
    };
    tokio::time::timeout(timeout, open)
        .await
        .unwrap_or_else(|_| Err("timed out".into()))
}
