//! The TCP port other peers connect to. Each accepted connection first
//! sends a peer-init message saying who it is and what it's for; the
//! listener reads that and hands the connection to the engine.

use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use slsk_proto::Message;
use slsk_proto::peer_init::PeerInit;
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinHandle;

use super::{Background, Engine};
use crate::api::{NoticeLevel, PortStatus};

/// A real peer-init message is a username and a few bytes; anything longer
/// is not a Soulseek peer.
const MAX_INIT_LEN: usize = 4096;

/// Every peer connection, transfer and shared file being read holds a file
/// descriptor. Started from Finder, the app gets launchd's soft limit of
/// 256, which a few hundred peers use up.
const OPEN_FILE_LIMIT: u64 = 10_240;

#[derive(Debug)]
pub(super) struct IncomingConnection {
    pub init: PeerInit,
    pub stream: TcpStream,
}

pub(super) struct Listener {
    pub port: u16,
    task: JoinHandle<()>,
}

impl Listener {
    /// Binds right away, so a port that is taken is reported at once.
    pub fn bind(
        ip: Ipv4Addr,
        port: u16,
        handshake: Handshake,
        events: mpsc::UnboundedSender<Background>,
    ) -> io::Result<Self> {
        let std_listener = std::net::TcpListener::bind((ip, port))?;
        std_listener.set_nonblocking(true)?;
        let listener = TcpListener::from_std(std_listener)?;
        let port = listener.local_addr()?.port();
        let task = tokio::spawn(accept_loop(listener, handshake, events));
        Ok(Self { port, task })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// How long an accepted connection may take to send its init message, and
/// how many may be waiting to at once.
#[derive(Debug, Clone, Copy)]
pub(super) struct Handshake {
    pub timeout: Duration,
    pub max_pending: usize,
}

async fn accept_loop(
    listener: TcpListener,
    handshake: Handshake,
    events: mpsc::UnboundedSender<Background>,
) {
    let pending = Arc::new(Semaphore::new(handshake.max_pending));
    loop {
        let (stream, address) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(err) => {
                tracing::warn!(%err, "could not accept a peer connection");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Ok(slot) = Arc::clone(&pending).try_acquire_owned() else {
            tracing::debug!(%address, "too many connections waiting to say who they are");
            continue;
        };
        let events = events.clone();
        tokio::spawn(async move {
            let _slot = slot;
            match tokio::time::timeout(handshake.timeout, read_init(stream)).await {
                Ok(Ok(incoming)) => {
                    let _ = events.send(Background::Incoming(incoming));
                }
                Ok(Err(err)) => tracing::debug!(%address, %err, "dropped a peer connection"),
                Err(_) => tracing::debug!(%address, "peer sent no init in time"),
            }
        });
    }
}

/// Reads exactly the init frame and nothing after it, so whatever the peer
/// sent next is still in the socket for the connection's new owner.
async fn read_init(mut stream: TcpStream) -> io::Result<IncomingConnection> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).await?;
    let length = usize::try_from(u32::from_le_bytes(length)).unwrap_or(usize::MAX);
    if length == 0 || length > MAX_INIT_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("peer init of {length} bytes"),
        ));
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await?;
    let init = PeerInit::decode(u32::from(body[0]), &body[1..])
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.to_string()))?;
    Ok(IncomingConnection { init, stream })
}

impl Engine {
    /// Raises the soft limit as far as the hard limit allows. Failing is
    /// not fatal: the engine works with the lower limit, just with fewer
    /// connections at once.
    pub(super) fn raise_open_file_limit(&self) {
        match rlimit::increase_nofile_limit(OPEN_FILE_LIMIT) {
            Ok(limit) => tracing::debug!(limit, "open file limit"),
            Err(err) => {
                tracing::warn!(%err, "could not raise the open file limit");
                self.notice(
                    NoticeLevel::Warning,
                    format!("Could not raise the limit on open files: {err}"),
                );
            }
        }
    }

    /// Binds the listen port from the settings, replacing any earlier
    /// listener, and maps it on the router. A port that is taken is
    /// reported, not fatal: we can still reach peers that accept us.
    pub(super) fn start_listening(&mut self) {
        self.listener = None;
        let port = self.settings.network.listen_port;
        let handshake = Handshake {
            timeout: self.config.peer_connect_timeout,
            max_pending: self.config.max_pending_handshakes,
        };
        let bound = Listener::bind(self.config.listen_ip, port, handshake, self.inbox.clone());
        match bound {
            Ok(listener) => {
                self.listener = Some(listener);
                self.start_port_mapping();
            }
            Err(err) => {
                self.stop_port_mapping();
                self.forget_port_check();
                let reason = format!("Could not listen on port {port}: {err}");
                self.set_port_status(PortStatus::Failed {
                    reason: reason.clone(),
                });
                self.notice(NoticeLevel::Error, reason);
            }
        }
    }
}
