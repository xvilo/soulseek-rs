//! The TCP connection to the Soulseek server. A task owns the socket: it
//! writes the messages the engine queues and reports every decoded message,
//! and the end of the connection, back to the engine.

use std::time::Duration;

use bytes::BytesMut;
use slsk_proto::Message;
use slsk_proto::frame::{CodeWidth, take_frame};
use slsk_proto::server::{FromServer, ToServer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// Tells connections apart, so news from a connection the engine has
/// already replaced is ignored.
pub(super) type LinkId = u64;

#[derive(Debug)]
pub(super) enum LinkEvent {
    Message { link: LinkId, message: FromServer },
    Closed { link: LinkId, reason: String },
}

pub(super) struct ServerLink {
    pub id: LinkId,
    outgoing: mpsc::UnboundedSender<ToServer>,
    task: JoinHandle<()>,
}

impl ServerLink {
    /// Connects in the background. Messages sent before the connection is
    /// up are queued and written once it is.
    pub fn open(
        id: LinkId,
        host: String,
        port: u16,
        silence_timeout: Duration,
        events: mpsc::UnboundedSender<LinkEvent>,
    ) -> Self {
        let (outgoing, queued) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let reason = run_connection(id, &host, port, silence_timeout, queued, &events).await;
            let _ = events.send(LinkEvent::Closed { link: id, reason });
        });
        Self { id, outgoing, task }
    }

    pub fn send(&self, message: ToServer) {
        let _ = self.outgoing.send(message);
    }
}

impl Drop for ServerLink {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Returns why the connection ended.
async fn run_connection(
    link: LinkId,
    host: &str,
    port: u16,
    silence_timeout: Duration,
    mut queued: mpsc::UnboundedReceiver<ToServer>,
    events: &mpsc::UnboundedSender<LinkEvent>,
) -> String {
    let stream = match TcpStream::connect((host, port)).await {
        Ok(stream) => stream,
        Err(err) => return format!("Could not connect to {host}:{port}: {err}"),
    };
    let _ = stream.set_nodelay(true);
    let (mut reader, mut writer) = stream.into_split();
    let mut buffer = BytesMut::new();
    // Writes succeed into the socket buffer long after a sleep or a silent
    // network drop has killed the connection, so only reads show it is
    // alive.
    let silence = tokio::time::sleep(silence_timeout);
    tokio::pin!(silence);
    loop {
        tokio::select! {
            read = reader.read_buf(&mut buffer) => {
                silence.as_mut().reset(Instant::now() + silence_timeout);
                if let Err(reason) = handle_read(read, &mut buffer, link, events) {
                    return reason;
                }
            }
            message = queued.recv() => {
                let Some(message) = message else {
                    return "Disconnected".into();
                };
                if let Err(err) = writer.write_all(&message.to_frame()).await {
                    return format!("Lost the connection to the server: {err}");
                }
            }
            () = &mut silence => return "The server stopped answering".into(),
        }
    }
}

fn handle_read(
    read: std::io::Result<usize>,
    buffer: &mut BytesMut,
    link: LinkId,
    events: &mpsc::UnboundedSender<LinkEvent>,
) -> Result<(), String> {
    match read {
        Ok(0) => return Err("The server closed the connection".into()),
        Ok(_) => {}
        Err(err) => return Err(format!("Lost the connection to the server: {err}")),
    }
    for message in drain_messages(buffer)? {
        let _ = events.send(LinkEvent::Message { link, message });
    }
    Ok(())
}

/// Takes every complete message out of `buffer`. A frame error means the
/// stream is out of step and can't be trusted further, so it ends the
/// connection; `take_frame` refuses oversized lengths, which also bounds how
/// large `buffer` can grow. A message that fails to decode is skipped.
fn drain_messages(buffer: &mut BytesMut) -> Result<Vec<FromServer>, String> {
    let mut messages = Vec::new();
    loop {
        let frame = take_frame(buffer, CodeWidth::U32)
            .map_err(|err| format!("The server sent bad data: {err}"))?;
        let Some(frame) = frame else {
            return Ok(messages);
        };
        match FromServer::decode(frame.code, &frame.payload) {
            Ok(message) => messages.push(message),
            Err(err) => tracing::warn!(code = frame.code, %err, "skipped a server message"),
        }
    }
}

#[cfg(test)]
mod tests {
    use slsk_proto::frame::MAX_FRAME_LEN;

    use super::*;

    #[test]
    fn complete_messages_are_taken_and_partial_ones_kept() {
        let mut buffer = BytesMut::new();
        buffer.extend_from_slice(&FromServer::Relogged.to_frame());
        let second = FromServer::AdminMessage {
            message: "hi".into(),
        }
        .to_frame();
        buffer.extend_from_slice(&second[..5]);

        assert_eq!(drain_messages(&mut buffer), Ok(vec![FromServer::Relogged]));
        assert_eq!(&buffer[..], &second[..5]);
    }

    #[test]
    fn undecodable_message_is_skipped() {
        let mut buffer = BytesMut::from(&[8, 0, 0, 0, 22, 0, 0, 0, 1, 0, 0, 0][..]);
        buffer.extend_from_slice(&FromServer::Relogged.to_frame());
        assert_eq!(drain_messages(&mut buffer), Ok(vec![FromServer::Relogged]));
    }

    #[test]
    fn oversized_frame_ends_the_connection() {
        let mut buffer = BytesMut::from(&(MAX_FRAME_LEN + 1).to_le_bytes()[..]);
        assert!(drain_messages(&mut buffer).is_err());
    }
}
