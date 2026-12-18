//! A Soulseek server stand-in for tests. It accepts one client connection
//! at a time on a loopback port and lets a test read what the client sends
//! and script the replies.

use std::net::Ipv4Addr;
use std::time::Duration;

use bytes::BytesMut;
use slsk_proto::Message;
use slsk_proto::frame::{CodeWidth, take_frame};
use slsk_proto::server::{FromServer, ToServer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use super::TIMEOUT;

pub struct FakeServer {
    listener: TcpListener,
    connection: Option<Connection>,
    pub port: u16,
}

struct Connection {
    stream: TcpStream,
    buffer: BytesMut,
}

impl FakeServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        Self {
            listener,
            connection: None,
            port,
        }
    }

    pub async fn accept(&mut self) {
        let (stream, _) = timeout(TIMEOUT, self.listener.accept())
            .await
            .expect("the client did not connect")
            .unwrap();
        self.connection = Some(Connection {
            stream,
            buffer: BytesMut::new(),
        });
    }

    pub async fn assert_no_connection_within(&mut self, wait: Duration) {
        if let Ok(accepted) = timeout(wait, self.listener.accept()).await {
            panic!("the client connected again: {accepted:?}");
        }
    }

    pub async fn recv(&mut self) -> ToServer {
        timeout(TIMEOUT, self.read_message())
            .await
            .expect("the client sent nothing")
    }

    /// Skips messages until `matcher` accepts one.
    pub async fn expect<T>(&mut self, mut matcher: impl FnMut(&ToServer) -> Option<T>) -> T {
        let mut skipped = Vec::new();
        let found = timeout(TIMEOUT, async {
            loop {
                let message = self.read_message().await;
                if let Some(found) = matcher(&message) {
                    return found;
                }
                skipped.push(message);
            }
        })
        .await;
        found.unwrap_or_else(|_| panic!("expected message never came; got {skipped:?}"))
    }

    pub async fn expect_message(&mut self, wanted: ToServer) {
        self.expect(|message| (*message == wanted).then_some(()))
            .await;
    }

    pub async fn send(&mut self, message: FromServer) {
        self.send_raw(&message.to_frame()).await;
    }

    pub async fn send_raw(&mut self, bytes: &[u8]) {
        let connection = self.connection.as_mut().expect("no client connected");
        connection.stream.write_all(bytes).await.unwrap();
    }

    pub fn drop_connection(&mut self) {
        self.connection = None;
    }

    /// Accepts the client, answers its login and waits for the burst of
    /// messages the client sends after logging in. Returns the username.
    pub async fn accept_login(&mut self, motd: &str) -> String {
        self.accept().await;
        let username = self
            .expect(|message| match message {
                ToServer::Login { username, .. } => Some(username.clone()),
                _ => None,
            })
            .await;
        self.send(login_ok(motd)).await;
        self.expect_message(ToServer::GetRoomList).await;
        username
    }

    async fn read_message(&mut self) -> ToServer {
        let connection = self.connection.as_mut().expect("no client connected");
        loop {
            if let Some(frame) = take_frame(&mut connection.buffer, CodeWidth::U32).unwrap() {
                return ToServer::decode(frame.code, &frame.payload).unwrap();
            }
            let read = connection
                .stream
                .read_buf(&mut connection.buffer)
                .await
                .unwrap();
            assert!(read > 0, "the client closed the connection");
        }
    }
}

pub fn login_ok(motd: &str) -> FromServer {
    FromServer::LoginOk {
        motd: motd.into(),
        own_ip: Ipv4Addr::LOCALHOST,
        password_hash: String::new(),
        supporter: false,
    }
}
