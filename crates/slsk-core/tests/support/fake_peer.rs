//! A Soulseek peer stand-in for tests. It can connect to our engine's
//! listener or accept the engine's connections, and speaks the peer-init,
//! peer and distributed message frames.

use std::net::Ipv4Addr;
use std::time::Duration;

use bytes::BytesMut;
use slsk_proto::Message;
use slsk_proto::distributed::DistributedMessage;
use slsk_proto::frame::{CodeWidth, RawFrame, take_frame};
use slsk_proto::peer::PeerMessage;
use slsk_proto::peer_init::PeerInit;
use slsk_proto::types::ConnectionType;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use super::TIMEOUT;

/// A peer listening for the engine's direct connections.
pub struct FakePeer {
    listener: TcpListener,
    pub port: u16,
}

impl FakePeer {
    pub async fn listen() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        Self { listener, port }
    }

    pub async fn accept(&self) -> PeerStream {
        let (stream, _) = timeout(TIMEOUT, self.listener.accept())
            .await
            .expect("the engine did not connect")
            .unwrap();
        PeerStream::new(stream)
    }

    pub async fn assert_no_connection_within(&self, wait: Duration) {
        if let Ok(accepted) = timeout(wait, self.listener.accept()).await {
            panic!("the engine connected: {accepted:?}");
        }
    }
}

pub struct PeerStream {
    stream: TcpStream,
    buffer: BytesMut,
}

impl PeerStream {
    fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            buffer: BytesMut::new(),
        }
    }

    pub async fn connect(port: u16) -> Self {
        let stream = timeout(TIMEOUT, TcpStream::connect((Ipv4Addr::LOCALHOST, port)))
            .await
            .expect("could not reach the engine")
            .unwrap();
        Self::new(stream)
    }

    /// Connects to the engine as `username` on a fresh `P` connection.
    pub async fn connect_as(port: u16, username: &str, kind: ConnectionType) -> Self {
        let mut stream = Self::connect(port).await;
        stream
            .send_init(PeerInit::PeerInit {
                username: username.into(),
                kind,
                token: 0,
            })
            .await;
        stream
    }

    pub async fn send_init(&mut self, init: PeerInit) {
        self.send_raw(&init.to_frame()).await;
    }

    pub async fn send(&mut self, message: PeerMessage) {
        self.send_raw(&message.to_frame()).await;
    }

    pub async fn send_distributed(&mut self, message: DistributedMessage) {
        self.send_raw(&message.to_frame()).await;
    }

    pub async fn send_raw(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).await.unwrap();
    }

    /// Reads `len` unframed bytes, as on a file connection.
    pub async fn recv_raw(&mut self, len: usize) -> Vec<u8> {
        timeout(TIMEOUT, async {
            while self.buffer.len() < len {
                let read = self.stream.read_buf(&mut self.buffer).await.unwrap();
                assert!(read > 0, "the engine closed the connection");
            }
            self.buffer.split_to(len).to_vec()
        })
        .await
        .expect("the engine sent too little")
    }

    /// Reads unframed bytes until the engine closes the connection.
    pub async fn recv_until_closed(&mut self) -> Vec<u8> {
        timeout(TIMEOUT, async {
            loop {
                match self.stream.read_buf(&mut self.buffer).await {
                    Ok(0) | Err(_) => return self.buffer.split().to_vec(),
                    Ok(_) => {}
                }
            }
        })
        .await
        .expect("the engine kept the connection open")
    }

    pub async fn recv_init(&mut self) -> PeerInit {
        let frame = self.read_frame(CodeWidth::U8).await;
        PeerInit::decode(frame.code, &frame.payload).unwrap()
    }

    pub async fn recv(&mut self) -> PeerMessage {
        let frame = self.read_frame(CodeWidth::U32).await;
        PeerMessage::decode(frame.code, &frame.payload).unwrap()
    }

    pub async fn recv_distributed(&mut self) -> DistributedMessage {
        let frame = self.read_frame(CodeWidth::U8).await;
        DistributedMessage::decode(frame.code, &frame.payload).unwrap()
    }

    /// Counts the peer messages that arrive before the engine has been quiet
    /// for `quiet`.
    pub async fn count_until_quiet(&mut self, quiet: Duration) -> usize {
        let mut count = 0;
        while timeout(quiet, self.read_frame(CodeWidth::U32))
            .await
            .is_ok()
        {
            count += 1;
        }
        count
    }

    /// Waits until the engine closes the connection.
    pub async fn expect_closed(&mut self) {
        let closed = timeout(TIMEOUT, async {
            loop {
                match self.stream.read_buf(&mut self.buffer).await {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
            }
        })
        .await;
        assert!(closed.is_ok(), "the engine kept the connection open");
    }

    async fn read_frame(&mut self, width: CodeWidth) -> RawFrame {
        timeout(TIMEOUT, async {
            loop {
                if let Some(frame) = take_frame(&mut self.buffer, width).unwrap() {
                    return frame;
                }
                let read = self.stream.read_buf(&mut self.buffer).await.unwrap();
                assert!(read > 0, "the engine closed the connection");
            }
        })
        .await
        .expect("the engine sent nothing")
    }
}
