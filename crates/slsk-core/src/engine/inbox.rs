//! News for the engine from the tasks it starts: peer connections, the
//! listener, connection attempts, share scans, the router and timers.

use std::time::Duration;

use bytes::Bytes;

use slsk_proto::peer::PeerMessage;

use super::Engine;
use super::browse::BuiltShareList;
use super::connect::ConnectNews;
use super::listener::IncomingConnection;
use super::peer_connection::{ConnectionId, Owed, PeerEvent};
use super::requests::Request;
use super::server::LinkId;
use super::shares::SharesNews;
use super::transfers::{TransferNews, TransferTimer};
use crate::api::{PortCheck, PortStatus};

#[derive(Debug)]
pub(super) enum Background {
    Peer(PeerEvent),
    Incoming(IncomingConnection),
    Connect(ConnectNews),
    Shares(SharesNews),
    Port(PortStatus),
    PortCheck {
        id: u64,
        outcome: PortCheck,
    },
    Timer(Timer),
    /// An answer prepared off the engine task, for the connection the
    /// request came in on. It comes encoded, because encoding a large file
    /// list compresses it and that would stall the engine.
    Reply {
        connection: ConnectionId,
        answering: Owed,
        frame: Vec<u8>,
    },
    /// Our share list, built from the index of this generation; `None`
    /// when building it failed.
    ShareList {
        generation: u64,
        built: Option<BuiltShareList>,
    },
    SendToPeer {
        username: String,
        message: PeerMessage,
    },
    Transfer(TransferNews),
}

#[derive(Debug)]
pub(super) enum Timer {
    /// Reaching a peer took too long.
    Connect(u32),
    /// A browse request got no answer.
    Browse {
        username: String,
        request: u64,
    },
    /// A user-info request got no answer.
    UserInfo {
        username: String,
        request: u64,
    },
    Transfer(TransferTimer),
    /// The server took too long to answer the login on this connection.
    Login(LinkId),
    /// Time to check whether anything arrived on a quiet connection a
    /// request went out on, which had read `bytes` by then.
    StaleRequest {
        username: String,
        request: Request,
        connection: ConnectionId,
        bytes: u64,
    },
    /// Peers asked for our share list before our shares first loaded, and
    /// have waited long enough.
    FirstShareLoad,
}

impl Engine {
    pub(super) fn handle_background(&mut self, news: Background) {
        match news {
            Background::Peer(event) => self.handle_peer_event(event),
            Background::Incoming(incoming) => self.incoming_connection(incoming),
            Background::Connect(news) => self.handle_connect_news(news),
            Background::Shares(news) => self.handle_shares_news(news),
            Background::Port(status) => {
                // Renewing the lease reports the same status again.
                let changed = self.port_status != status;
                self.set_port_status(status);
                if changed {
                    self.port_settled();
                }
            }
            Background::PortCheck { id, outcome } => self.port_checked(id, outcome),
            Background::Timer(timer) => self.timer_fired(timer),
            Background::Reply {
                connection,
                answering,
                frame,
            } => self.send_answer_on(connection, answering, Bytes::from(frame)),
            Background::ShareList { generation, built } => {
                self.share_list_built(generation, built);
            }
            Background::SendToPeer { username, message } => self.send_to_peer(&username, message),
            Background::Transfer(news) => self.handle_transfer_news(news),
        }
    }

    pub(super) fn start_timer(&self, after: Duration, timer: Timer) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            let _ = inbox.send(Background::Timer(timer));
        });
    }

    fn timer_fired(&mut self, timer: Timer) {
        match timer {
            Timer::Connect(token) => self.connect_timed_out(token),
            Timer::Browse { username, request } => {
                self.browse_timed_out(&username, request);
            }
            Timer::UserInfo { username, request } => {
                self.user_info_timed_out(&username, request);
            }
            Timer::Transfer(timer) => self.transfer_timer_fired(timer),
            Timer::Login(link) => self.login_timed_out(link),
            Timer::StaleRequest {
                username,
                request,
                connection,
                bytes,
            } => self.stale_request_check(&username, request, connection, bytes),
            Timer::FirstShareLoad => self.first_share_load_overdue(),
        }
    }
}
