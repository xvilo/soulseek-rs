//! One established `P` or `D` connection to a peer. A task owns the socket:
//! it writes the frames the engine queues and reports every decoded message,
//! and the end of the connection, back to the engine.

use std::time::Duration;

use bytes::BytesMut;
use slsk_proto::Message;
use slsk_proto::distributed::DistributedMessage;
use slsk_proto::frame::{CodeWidth, take_frame};
use slsk_proto::peer::PeerMessage;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::Background;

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
        reason: String,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ConnectionLimits {
    /// `None` keeps a quiet connection open.
    pub idle_timeout: Option<Duration>,
    pub max_message_len: usize,
}

pub(super) struct PeerConnection {
    pub username: String,
    pub kind: ConnectionKind,
    /// When a message last went either way; the least recently used
    /// connection is closed first when there are too many.
    pub last_activity: Instant,
    outgoing: mpsc::UnboundedSender<Vec<u8>>,
    task: JoinHandle<()>,
}

impl PeerConnection {
    pub fn start(
        id: ConnectionId,
        username: String,
        kind: ConnectionKind,
        stream: TcpStream,
        limits: ConnectionLimits,
        events: mpsc::UnboundedSender<Background>,
    ) -> Self {
        let (outgoing, queued) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let reason = run_connection(id, kind, stream, limits, queued, &events).await;
            let _ = events.send(Background::Peer(PeerEvent::Closed {
                connection: id,
                reason,
            }));
        });
        Self {
            username,
            kind,
            last_activity: Instant::now(),
            outgoing,
            task,
        }
    }

    pub fn send(&mut self, message: &PeerMessage) {
        self.last_activity = Instant::now();
        let _ = self.outgoing.send(message.to_frame());
    }
}

impl Drop for PeerConnection {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Returns why the connection ended.
async fn run_connection(
    id: ConnectionId,
    kind: ConnectionKind,
    stream: TcpStream,
    limits: ConnectionLimits,
    mut queued: mpsc::UnboundedReceiver<Vec<u8>>,
    events: &mpsc::UnboundedSender<Background>,
) -> String {
    let _ = stream.set_nodelay(true);
    let (mut reader, mut writer) = stream.into_split();
    let mut buffer = BytesMut::new();
    loop {
        let idle = sleep_or_forever(limits.idle_timeout);
        tokio::select! {
            read = reader.read_buf(&mut buffer) => {
                match read {
                    Ok(0) => return "The peer closed the connection".into(),
                    Ok(_) => {}
                    Err(err) => return format!("Lost the connection: {err}"),
                }
                match drain_messages(id, kind, &mut buffer, limits.max_message_len) {
                    Ok(messages) => {
                        for message in messages {
                            let _ = events.send(Background::Peer(message));
                        }
                    }
                    Err(reason) => return reason,
                }
            }
            frame = queued.recv() => {
                let Some(frame) = frame else {
                    return "Closed".into();
                };
                if let Err(reason) = write_frame(&mut writer, &frame, limits.idle_timeout).await {
                    return reason;
                }
            }
            () = idle => return "Closed after a quiet spell".into(),
        }
    }
}

async fn sleep_or_forever(duration: Option<Duration>) {
    match duration {
        Some(duration) => tokio::time::sleep(duration).await,
        None => std::future::pending().await,
    }
}

/// A peer that stops reading would otherwise hold the write, and the
/// connection, forever.
async fn write_frame(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    frame: &[u8],
    limit: Option<Duration>,
) -> Result<(), String> {
    let write = writer.write_all(frame);
    let result = match limit {
        Some(limit) => tokio::time::timeout(limit, write)
            .await
            .map_err(|_| "The peer stopped reading".to_owned())?,
        None => write.await,
    };
    result.map_err(|err| format!("Lost the connection: {err}"))
}

/// Takes every complete message out of `buffer`. Anything that doesn't
/// decode means the peer is broken or hostile, so it ends the connection.
fn drain_messages(
    id: ConnectionId,
    kind: ConnectionKind,
    buffer: &mut BytesMut,
    max_message_len: usize,
) -> Result<Vec<PeerEvent>, String> {
    let mut messages = Vec::new();
    loop {
        if declared_length(buffer).is_some_and(|length| length > max_message_len) {
            return Err("The peer sent a message that is too large".into());
        }
        let width = match kind {
            ConnectionKind::Peer => CodeWidth::U32,
            ConnectionKind::Distributed => CodeWidth::U8,
        };
        let frame =
            take_frame(buffer, width).map_err(|err| format!("The peer sent bad data: {err}"))?;
        let Some(frame) = frame else {
            return Ok(messages);
        };
        let event = match kind {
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
        let event = event.map_err(|err| {
            format!(
                "The peer sent a message we couldn't read (code {}): {err}",
                frame.code
            )
        })?;
        messages.push(event);
    }
}

fn declared_length(buffer: &[u8]) -> Option<usize> {
    let prefix: [u8; 4] = buffer.get(..4)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(prefix)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_messages_are_taken_and_partial_ones_kept() {
        let mut buffer = BytesMut::new();
        buffer.extend_from_slice(&PeerMessage::UserInfoRequest.to_frame());
        let second = PeerMessage::GetSharedFileList.to_frame();
        buffer.extend_from_slice(&second[..5]);

        let messages = drain_messages(1, ConnectionKind::Peer, &mut buffer, 1024).unwrap();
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
    fn a_message_over_the_limit_is_refused_before_it_arrives() {
        let mut buffer = BytesMut::from(&2048_u32.to_le_bytes()[..]);
        assert!(drain_messages(1, ConnectionKind::Peer, &mut buffer, 1024).is_err());
    }

    #[test]
    fn an_unreadable_message_ends_the_connection() {
        let mut buffer = BytesMut::from(&[5, 0, 0, 0, 9, 0, 0, 0, 1][..]);
        assert!(drain_messages(1, ConnectionKind::Peer, &mut buffer, 1024).is_err());
    }

    #[test]
    fn distributed_connections_use_one_byte_codes() {
        let mut buffer = BytesMut::from(&DistributedMessage::Ping.to_frame()[..]);
        let messages = drain_messages(1, ConnectionKind::Distributed, &mut buffer, 1024).unwrap();
        assert!(matches!(
            messages[..],
            [PeerEvent::Distributed {
                message: DistributedMessage::Ping,
                ..
            }]
        ));
    }
}
