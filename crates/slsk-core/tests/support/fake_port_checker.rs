//! Stands in for the port checker on Soulseek's website.

use std::net::Ipv4Addr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use super::TIMEOUT;

pub struct FakePortChecker {
    pub url: String,
    listener: TcpListener,
}

/// A request that has been read and waits for its answer.
pub struct Question {
    stream: TcpStream,
    head: String,
}

impl FakePortChecker {
    pub async fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let url = format!("http://{}/porttest.php", listener.local_addr().unwrap());
        Self { url, listener }
    }

    pub async fn question(&mut self) -> Question {
        let (mut stream, _) = timeout(TIMEOUT, self.listener.accept())
            .await
            .expect("the engine did not check its port")
            .unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(stream.read_u8().await.unwrap());
        }
        Question {
            stream,
            head: String::from_utf8(head).unwrap(),
        }
    }

    pub async fn answer(&mut self, port: u16, verdict: &str) {
        self.question().await.answer(port, verdict).await;
    }
}

impl Question {
    /// Checks that the question was about `port` and answers it the way the
    /// real page does.
    pub async fn answer(mut self, port: u16, verdict: &str) {
        assert!(
            self.head
                .starts_with(&format!("GET /porttest.php?port={port} ")),
            "{}",
            self.head
        );
        let page = format!("<html>IP: 192.0.2.7 Port: {port}/tcp {verdict}. Your router</html>");
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        self.stream.write_all(response.as_bytes()).await.unwrap();
    }
}
