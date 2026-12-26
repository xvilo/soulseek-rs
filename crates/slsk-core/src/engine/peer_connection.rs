//! One established `P` or `D` connection to a peer. A task owns the socket:
//! it writes the frames the engine queues and reports every decoded message,
//! and the end of the connection, back to the engine.

use std::collections::HashMap;
use std::fmt;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use slsk_proto::Message;
use slsk_proto::distributed::DistributedMessage;
use slsk_proto::error::DecodeError;
use slsk_proto::frame::{CodeWidth, take_frame};
use slsk_proto::peer::PeerMessage;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::Background;
use crate::stats::Held;

const READ_CHUNK: usize = 64 * 1024;

/// Tells connections apart, so news from a closed connection is ignored.
pub(super) type ConnectionId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConnectionKind {
    Peer,
    Distributed,
}

#[derive(Debug)]
pub(super) enum PeerEvent {
    Message {
        connection: ConnectionId,
        message: PeerMessage,
    },
    Distributed {
        connection: ConnectionId,
        message: DistributedMessage,
    },
    Closed {
        connection: ConnectionId,
        reason: CloseReason,
    },
}

/// Why a connection ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CloseReason {
    PeerClosed,
    Lost(String),
    /// A message declared a length over our limit for its kind.
    TooLarge {
        code: u32,
    },
    BadFrame(String),
    Unreadable {
        code: u32,
        error: DecodeError,
    },
    StoppedReading,
    Idle,
    /// We closed it.
    Closed,
}

impl CloseReason {
    /// Whether the message that ended the connection was a shared file list
    /// too large for us to read.
    pub fn is_file_list_too_large(&self) -> bool {
        match self {
            Self::TooLarge { code } => PeerMessage::is_shared_file_list(*code),
            Self::Unreadable { code, error } => {
                PeerMessage::is_shared_file_list(*code)
                    && matches!(
                        error,
                        DecodeError::TooLarge(_) | DecodeError::ListTooLong(_)
                    )
            }
            _ => false,
        }
    }
}

impl fmt::Display for CloseReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PeerClosed => f.write_str("The peer closed the connection"),
            Self::Lost(err) => write!(f, "Lost the connection: {err}"),
            Self::TooLarge { .. } => f.write_str("The peer sent a message that is too large"),
            Self::BadFrame(err) => write!(f, "The peer sent bad data: {err}"),
            Self::Unreadable { code, error } => write!(
                f,
                "The peer sent a message we couldn't read (code {code}): {error}"
            ),
            Self::StoppedReading => f.write_str("The peer stopped reading"),
            Self::Idle => f.write_str("Closed after a quiet spell"),
            Self::Closed => f.write_str("Closed"),
        }
    }
}

#[derive(Clone)]
pub(super) struct ConnectionLimits {
    pub idle_timeout: Duration,
    pub max_message_len: usize,
    /// The largest shared file list, which only peers we asked may send.
    pub max_file_list_len: usize,
    pub expected_lists: ExpectedLists,
}

/// What the connection task has read, for the engine to tell a connection
/// that is receiving a large message from one that has gone dead: neither
/// sends a whole message for a while.
#[derive(Default)]
pub(super) struct ReadProgress {
    bytes: AtomicU64,
    /// Milliseconds from the connection's start to its last read.
    last_read_ms: AtomicU64,
}

impl ReadProgress {
    fn record(&self, bytes: usize, since_start: Duration) {
        self.bytes
            .fetch_add(u64::try_from(bytes).unwrap_or(u64::MAX), Ordering::Relaxed);
        self.last_read_ms.store(
            u64::try_from(since_start.as_millis()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }
}

/// The users we asked for a file list or folder contents, and until when
/// their answer is welcome. Connection tasks check it before decoding a
/// list, because decoding a large one is expensive and a list nobody asked
/// for would be thrown away anyway.
#[derive(Clone, Default)]
pub(super) struct ExpectedLists(Arc<Mutex<HashMap<String, Instant>>>);

impl ExpectedLists {
    pub fn expect(&self, username: &str, until: Instant) {
        let mut expected = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        expected.retain(|_, deadline| *deadline > now);
        let deadline = expected.entry(username.to_owned()).or_insert(until);
        *deadline = (*deadline).max(until);
    }

    fn is_expected(&self, username: &str) -> bool {
        let expected = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        expected
            .get(username)
            .is_some_and(|deadline| *deadline > Instant::now())
    }
}

pub(super) struct PeerConnection {
    pub username: String,
    pub kind: ConnectionKind,
    /// When a message last went either way; the least recently used
    /// connection is closed first when there are too many.
    pub last_activity: Instant,
    /// Our end of the socket, to spot a connection that reached ourselves.
    pub local_addr: Option<SocketAddr>,
    started: Instant,
    progress: Arc<ReadProgress>,
    outgoing: mpsc::UnboundedSender<Outgoing>,
    task: JoinHandle<()>,
    _open: Held,
}

/// Requests that make us do expensive work, of which a connection lets
/// one of each kind through at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Owed {
    ShareList,
    FolderContents,
    UserInfo,
}

impl Owed {
    fn of(code: u32) -> Option<Self> {
        [Self::ShareList, Self::FolderContents, Self::UserInfo]
            .into_iter()
            .find(|owed| owed.request_code() == code)
    }

    fn request_code(self) -> u32 {
        match self {
            Self::ShareList => PeerMessage::GetSharedFileList.code(),
            Self::FolderContents => PeerMessage::FolderContentsRequest {
                token: 0,
                folder: String::new(),
            }
            .code(),
            Self::UserInfo => PeerMessage::UserInfoRequest.code(),
        }
    }
}

#[derive(Default)]
struct OwedAnswers {
    share_list: bool,
    folder_contents: bool,
    user_info: bool,
}

impl OwedAnswers {
    fn slot(&mut self, owed: Owed) -> &mut bool {
        match owed {
            Owed::ShareList => &mut self.share_list,
            Owed::FolderContents => &mut self.folder_contents,
            Owed::UserInfo => &mut self.user_info,
        }
    }
}

enum Outgoing {
    Frame(Bytes),
    /// Answers the one request of its kind let through while none was
    /// owed; `None` when the request goes unanswered.
    Answer(Owed, Option<Bytes>),
}

impl PeerConnection {
    pub fn start(
        id: ConnectionId,
        username: String,
        kind: ConnectionKind,
        stream: TcpStream,
        limits: ConnectionLimits,
        open: Held,
        events: mpsc::UnboundedSender<Background>,
    ) -> Self {
        let (outgoing, queued) = mpsc::unbounded_channel();
        let peer = username.clone();
        let local_addr = stream.local_addr().ok();
        let started = Instant::now();
        let progress = Arc::new(ReadProgress::default());
        let reads = Arc::clone(&progress);
        let task = tokio::spawn(async move {
            let socket = Socket {
                id,
                username: &peer,
                kind,
                started,
                reads: &reads,
            };
            let reason = run_connection(socket, stream, limits, queued, &events).await;
            let _ = events.send(Background::Peer(PeerEvent::Closed {
                connection: id,
                reason,
            }));
        });
        Self {
            username,
            kind,
            last_activity: started,
            local_addr,
            started,
            progress,
            outgoing,
            task,
            _open: open,
        }
    }

    /// Bytes read so far, which moves while a large message arrives.
    pub fn bytes_read(&self) -> u64 {
        self.progress.bytes.load(Ordering::Relaxed)
    }

    /// How long since anything was read, or since the connection started.
    pub fn quiet_for(&self) -> Duration {
        let last_read = Duration::from_millis(self.progress.last_read_ms.load(Ordering::Relaxed));
        self.started.elapsed().saturating_sub(last_read)
    }

    pub fn send(&mut self, message: &PeerMessage) {
        self.send_frame(message.to_frame());
    }

    pub fn send_frame(&mut self, frame: Vec<u8>) {
        self.last_activity = Instant::now();
        let _ = self.outgoing.send(Outgoing::Frame(Bytes::from(frame)));
    }

    pub fn send_answer(&mut self, owed: Owed, frame: Bytes) {
        self.last_activity = Instant::now();
        let _ = self.outgoing.send(Outgoing::Answer(owed, Some(frame)));
    }

    /// Lets further requests of this kind through without answering the
    /// one owed.
    pub fn leave_unanswered(&mut self, owed: Owed) {
        let _ = self.outgoing.send(Outgoing::Answer(owed, None));
    }
}

impl Drop for PeerConnection {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Who the connection task reads for.
struct Socket<'a> {
    id: ConnectionId,
    username: &'a str,
    kind: ConnectionKind,
    started: Instant,
    reads: &'a ReadProgress,
}

/// Returns why the connection ended.
async fn run_connection(
    socket_info: Socket<'_>,
    stream: TcpStream,
    limits: ConnectionLimits,
    mut queued: mpsc::UnboundedReceiver<Outgoing>,
    events: &mpsc::UnboundedSender<Background>,
) -> CloseReason {
    let Socket {
        id,
        username,
        kind,
        started,
        reads,
    } = socket_info;
    // Set from reading an expensive request until its answer is written.
    // Requests of the same kind read meanwhile were sent before the peer
    // could have seen our answer, so they are dropped: a peer can't make us
    // start or queue many copies of the same work.
    let mut owed = OwedAnswers::default();
    let _ = stream.set_nodelay(true);
    let (mut reader, mut socket) = stream.into_split();
    let mut buffer = BytesMut::new();
    loop {
        // Without spare room `read_buf` reads 64 bytes at a time.
        buffer.reserve(READ_CHUNK);
        let idle = tokio::time::sleep(limits.idle_timeout);
        tokio::select! {
            read = reader.read_buf(&mut buffer) => {
                match read {
                    Ok(0) => return CloseReason::PeerClosed,
                    Ok(bytes) => reads.record(bytes, started.elapsed()),
                    Err(err) => return CloseReason::Lost(err.to_string()),
                }
                match drain_messages(id, username, kind, &mut buffer, &limits, &mut owed) {
                    Ok(messages) => {
                        for message in messages {
                            let _ = events.send(Background::Peer(message));
                        }
                    }
                    Err(reason) => return reason,
                }
            }
            outgoing = queued.recv() => {
                let (frame, answered) = match outgoing {
                    Some(Outgoing::Frame(frame)) => (Some(frame), None),
                    Some(Outgoing::Answer(kind, frame)) => (frame, Some(kind)),
                    None => return CloseReason::Closed,
                };
                if let Some(frame) = frame
                    && let Err(reason) = write_frame(&mut socket, &frame, limits.idle_timeout).await
                {
                    return reason;
                }
                if let Some(kind) = answered {
                    *owed.slot(kind) = false;
                }
            }
            () = idle => return CloseReason::Idle,
        }
    }
}

/// A peer that stops reading would otherwise hold the write, and the
/// connection, forever.
async fn write_frame(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    frame: &[u8],
    limit: Duration,
) -> Result<(), CloseReason> {
    tokio::time::timeout(limit, writer.write_all(frame))
        .await
        .map_err(|_| CloseReason::StoppedReading)?
        .map_err(|err| CloseReason::Lost(err.to_string()))
}

/// Takes every complete message out of `buffer`. Anything that doesn't
/// decode means the peer is broken or hostile, so it ends the connection.
fn drain_messages(
    id: ConnectionId,
    username: &str,
    kind: ConnectionKind,
    buffer: &mut BytesMut,
    limits: &ConnectionLimits,
    owed: &mut OwedAnswers,
) -> Result<Vec<PeerEvent>, CloseReason> {
    let mut messages = Vec::new();
    loop {
        if let Some(length) = declared_length(buffer)
            && length > limits.max_message_len
        {
            check_large_message(username, kind, buffer, length, limits)?;
        }
        let width = match kind {
            ConnectionKind::Peer => CodeWidth::U32,
            ConnectionKind::Distributed => CodeWidth::U8,
        };
        let frame =
            take_frame(buffer, width).map_err(|err| CloseReason::BadFrame(err.to_string()))?;
        let Some(frame) = frame else {
            return Ok(messages);
        };
        let event = match kind {
            ConnectionKind::Peer
                if PeerMessage::is_requested_file_list(frame.code)
                    && !limits.expected_lists.is_expected(username) =>
            {
                tracing::debug!(%username, code = frame.code, "dropped a file list we did not ask for");
                continue;
            }
            ConnectionKind::Peer
                if Owed::of(frame.code)
                    .is_some_and(|kind| std::mem::replace(owed.slot(kind), true)) =>
            {
                tracing::debug!(%username, code = frame.code, "dropped a request repeated before our answer");
                continue;
            }
            ConnectionKind::Peer => {
                PeerMessage::decode(frame.code, &frame.payload).map(|message| PeerEvent::Message {
                    connection: id,
                    message,
                })
            }
            ConnectionKind::Distributed => DistributedMessage::decode(frame.code, &frame.payload)
                .map(|message| PeerEvent::Distributed {
                    connection: id,
                    message,
                }),
        };
        let event = event.map_err(|error| CloseReason::Unreadable {
            code: frame.code,
            error,
        })?;
        messages.push(event);
    }
}

/// Only a shared file list we asked for may be larger than the usual
/// limit. The code follows the length, so a message that declares a large
/// length is held until its code has arrived.
fn check_large_message(
    username: &str,
    kind: ConnectionKind,
    buffer: &[u8],
    length: usize,
    limits: &ConnectionLimits,
) -> Result<(), CloseReason> {
    let code = match kind {
        ConnectionKind::Peer => buffer
            .get(4..8)
            .and_then(|code| code.try_into().ok())
            .map(u32::from_le_bytes),
        ConnectionKind::Distributed => buffer.get(4).copied().map(u32::from),
    };
    let Some(code) = code else {
        return Ok(());
    };
    let allowed = kind == ConnectionKind::Peer
        && PeerMessage::is_shared_file_list(code)
        && length <= limits.max_file_list_len
        && limits.expected_lists.is_expected(username);
    if allowed {
        Ok(())
    } else {
        tracing::debug!(%username, code, length, "refused a message over the size limit");
        Err(CloseReason::TooLarge { code })
    }
}

fn declared_length(buffer: &[u8]) -> Option<usize> {
    let prefix: [u8; 4] = buffer.get(..4)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(prefix)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(max_message_len: usize) -> ConnectionLimits {
        ConnectionLimits {
            idle_timeout: Duration::from_secs(1),
            max_message_len,
            max_file_list_len: max_message_len * 4,
            expected_lists: ExpectedLists::default(),
        }
    }

    #[test]
    fn complete_messages_are_taken_and_partial_ones_kept() {
        let mut buffer = BytesMut::new();
        buffer.extend_from_slice(&PeerMessage::UserInfoRequest.to_frame());
        let second = PeerMessage::GetSharedFileList.to_frame();
        buffer.extend_from_slice(&second[..5]);

        let messages = drain_messages(
            1,
            "bob",
            ConnectionKind::Peer,
            &mut buffer,
            &limits(1024),
            &mut OwedAnswers::default(),
        )
        .unwrap();
        assert!(matches!(
            messages[..],
            [PeerEvent::Message {
                connection: 1,
                message: PeerMessage::UserInfoRequest
            }]
        ));
        assert_eq!(&buffer[..], &second[..5]);
    }

    #[test]
    fn share_list_requests_are_dropped_while_one_is_owed() {
        let request = PeerMessage::GetSharedFileList.to_frame();
        let mut buffer = BytesMut::from(&request.repeat(3)[..]);
        let mut owed = OwedAnswers::default();

        let messages = drain_messages(
            1,
            "bob",
            ConnectionKind::Peer,
            &mut buffer,
            &limits(1024),
            &mut owed,
        )
        .unwrap();
        assert_eq!(messages.len(), 1);
        assert!(owed.share_list);

        buffer.extend_from_slice(&request);
        let messages = drain_messages(
            1,
            "bob",
            ConnectionKind::Peer,
            &mut buffer,
            &limits(1024),
            &mut owed,
        )
        .unwrap();
        assert!(messages.is_empty());
    }

    fn large_header(length: u32, code: u32) -> BytesMut {
        let mut buffer = BytesMut::from(&length.to_le_bytes()[..]);
        buffer.extend_from_slice(&code.to_le_bytes());
        buffer
    }

    fn drain_as_bob(
        buffer: &mut BytesMut,
        limits: &ConnectionLimits,
    ) -> Result<usize, CloseReason> {
        drain_messages(
            1,
            "bob",
            ConnectionKind::Peer,
            buffer,
            limits,
            &mut OwedAnswers::default(),
        )
        .map(|messages| messages.len())
    }

    #[test]
    fn a_message_over_the_limit_is_refused_before_it_arrives() {
        let mut buffer = large_header(2048, PeerMessage::UserInfoRequest.code());
        assert_eq!(
            drain_as_bob(&mut buffer, &limits(1024)),
            Err(CloseReason::TooLarge { code: 15 })
        );
    }

    #[test]
    fn only_a_share_list_we_asked_for_may_pass_the_usual_limit() {
        let share_list = 5;
        let limits = limits(1024);
        assert!(drain_as_bob(&mut large_header(2048, share_list), &limits).is_err());

        limits
            .expected_lists
            .expect("bob", Instant::now() + Duration::from_secs(60));
        assert_eq!(
            drain_as_bob(&mut large_header(2048, share_list), &limits),
            Ok(0)
        );
        let too_large = drain_as_bob(&mut large_header(8192, share_list), &limits).unwrap_err();
        assert!(too_large.is_file_list_too_large(), "{too_large}");
    }

    #[test]
    fn an_unreadable_message_ends_the_connection() {
        let mut buffer = BytesMut::from(&[5, 0, 0, 0, 9, 0, 0, 0, 1][..]);
        assert!(
            drain_messages(
                1,
                "bob",
                ConnectionKind::Peer,
                &mut buffer,
                &limits(1024),
                &mut OwedAnswers::default()
            )
            .is_err()
        );
    }

    #[test]
    fn distributed_connections_use_one_byte_codes() {
        let mut buffer = BytesMut::from(&DistributedMessage::Ping.to_frame()[..]);
        let messages = drain_messages(
            1,
            "bob",
            ConnectionKind::Distributed,
            &mut buffer,
            &limits(1024),
            &mut OwedAnswers::default(),
        )
        .unwrap();
        assert!(matches!(
            messages[..],
            [PeerEvent::Distributed {
                message: DistributedMessage::Ping,
                ..
            }]
        ));
    }
}
