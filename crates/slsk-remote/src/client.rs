//! A [`Client`] whose engine runs in a daemon (`seekd`). A thread named `slsk-remote`
//! keeps the WebSocket open, sends commands over it and turns what arrives
//! into the same events a local engine sends, so a front-end can't tell the
//! two apart.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use thiserror::Error;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode, header};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use slsk_model::api::{Command, ConnectionState, Event, NoticeLevel};
use slsk_model::client::{Client, EventReceiver};
use slsk_model::pending_browses::{self, PendingBrowses};
use slsk_model::remote::{
    ClientMessage, MAX_SERVER_MESSAGE_LEN, PROTOCOL_VERSION, SEARCH_IDS_PER_RANGE, STOPPING,
    ServerMessage,
};
use slsk_model::state::AppState;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// How long reaching the daemon and getting its hello may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The daemon pings every 30 s; this long without hearing anything means
/// the connection is gone even if the network never said so.
const SILENCE_LIMIT: Duration = Duration::from_secs(90);
/// How often to check for silence and for browses with no outcome.
const CHECK_INTERVAL: Duration = Duration::from_secs(5);

/// Waits between attempts to reach the daemon again. The last one repeats.
const RECONNECT_DELAYS: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];

#[derive(Debug, Error)]
pub enum RemoteError {
    #[error("{0} is not a WebSocket URL")]
    BadUrl(String),
    #[error("seekd refused the token")]
    Unauthorized,
    #[error("could not reach seekd: {0}")]
    Unreachable(String),
    #[error("seekd speaks protocol version {0}, this app speaks {PROTOCOL_VERSION}")]
    Version(u32),
    #[error("seekd sent something unexpected: {0}")]
    Protocol(String),
}

struct Hello {
    search_range: u32,
    state: AppState,
}

/// Attaches to a daemon at `url` (`ws://host:port/api/ws`, or `wss://`
/// behind TLS). Returns once the daemon has answered, so a wrong token
/// or address is an error here rather than a notice later. The first
/// events carry the daemon's state; after that the client behaves like
/// one running its own engine. If the daemon goes away, the client keeps
/// trying to reach it again and catches up when it does.
///
/// [`Client::shutdown`] closes the connection; the daemon keeps running.
///
/// # Panics
/// If the OS refuses to start a thread or an async runtime.
pub fn connect(url: &str, token: Option<&str>) -> Result<(Client, EventReceiver), RemoteError> {
    let request = build_request(url, token)?;
    // rustls needs a crypto provider for `wss://`; installing fails
    // harmlessly when one is set already. ring is deprecated in favour of
    // aws-lc-rs for post-quantum key exchange, but aws-lc-rs needs CMake
    // (and NASM on Windows) in every build of the apps.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (command_tx, command_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let next_search_id = Arc::new(AtomicU32::new(1));
    let mut search_ids = SearchIds {
        next: next_search_id.clone(),
        range: None,
        stopped_at: HashMap::new(),
    };
    let (stopped_tx, stopped_rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("slsk-remote".into())
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to start the async runtime")
                .block_on(async move {
                    let first = open_socket(request.clone()).await;
                    let socket = match first {
                        Ok((socket, hello)) => {
                            start_session(&hello, &mut search_ids, &event_tx);
                            let _ = ready_tx.send(Ok(()));
                            socket
                        }
                        Err(err) => {
                            let _ = ready_tx.send(Err(err));
                            return;
                        }
                    };
                    Bridge {
                        request,
                        command_rx,
                        event_tx,
                        search_ids,
                        browses: PendingBrowses::default(),
                    }
                    .run(socket)
                    .await;
                });
            let _ = stopped_tx.send(());
        })
        .expect("failed to start the remote thread");
    match ready_rx.recv() {
        Ok(Ok(())) => {}
        Ok(Err(err)) => return Err(err),
        Err(_) => return Err(RemoteError::Protocol("the remote thread stopped".into())),
    }
    let client = Client::with_search_ids(command_tx, next_search_id);
    client.set_stopped(stopped_rx);
    Ok((client, event_rx))
}

fn build_request(
    url: &str,
    token: Option<&str>,
) -> Result<tungstenite::handshake::client::Request, RemoteError> {
    if !(url.starts_with("ws://") || url.starts_with("wss://")) {
        return Err(RemoteError::BadUrl(url.to_owned()));
    }
    let mut request = url
        .into_client_request()
        .map_err(|_| RemoteError::BadUrl(url.to_owned()))?;
    if let Some(token) = token {
        let value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
            RemoteError::Protocol("the token has characters a header can't hold".into())
        })?;
        request.headers_mut().insert(header::AUTHORIZATION, value);
    }
    Ok(request)
}

async fn open_socket(
    request: tungstenite::handshake::client::Request,
) -> Result<(Socket, Hello), RemoteError> {
    tokio::time::timeout(CONNECT_TIMEOUT, connect_now(request))
        .await
        .unwrap_or_else(|_| {
            Err(RemoteError::Unreachable(
                "no answer within 10 seconds".into(),
            ))
        })
}

async fn connect_now(
    request: tungstenite::handshake::client::Request,
) -> Result<(Socket, Hello), RemoteError> {
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_SERVER_MESSAGE_LEN))
        .max_frame_size(Some(MAX_SERVER_MESSAGE_LEN));
    let (mut socket, _) =
        tokio_tungstenite::connect_async_with_config(request, Some(config), false)
            .await
            .map_err(|err| match err {
                tungstenite::Error::Http(response)
                    if response.status() == StatusCode::UNAUTHORIZED =>
                {
                    RemoteError::Unauthorized
                }
                other => RemoteError::Unreachable(other.to_string()),
            })?;
    loop {
        let Some(message) = socket.next().await else {
            return Err(RemoteError::Protocol("closed before saying hello".into()));
        };
        let message = message.map_err(|err| RemoteError::Unreachable(err.to_string()))?;
        let Message::Text(text) = message else {
            continue;
        };
        return match serde_json::from_str::<ServerMessage>(&text) {
            Ok(ServerMessage::Hello {
                version,
                search_range,
                state,
                ..
            }) => {
                if version != PROTOCOL_VERSION {
                    return Err(RemoteError::Version(version));
                }
                Ok((
                    socket,
                    Hello {
                        search_range,
                        state: *state,
                    },
                ))
            }
            Ok(ServerMessage::Event(_) | ServerMessage::History { .. }) => {
                Err(RemoteError::Protocol("an event before hello".into()))
            }
            Err(err) => Err(RemoteError::Protocol(err.to_string())),
        };
    }
}

/// Hands out search ids from the range the daemon gave this connection.
/// Search tabs outlive a reconnect, so a range given again continues where
/// it stopped instead of repeating the ids of tabs still open.
struct SearchIds {
    next: Arc<AtomicU32>,
    range: Option<u32>,
    stopped_at: HashMap<u32, u32>,
}

impl SearchIds {
    fn use_range(&mut self, range: u32) {
        if let Some(previous) = self.range {
            self.stopped_at
                .insert(previous, self.next.load(Ordering::Relaxed));
        }
        let next = self
            .stopped_at
            .get(&range)
            .copied()
            .unwrap_or(range * SEARCH_IDS_PER_RANGE + 1);
        self.next.store(next, Ordering::Relaxed);
        self.range = Some(range);
    }
}

/// Points the search ids at this connection's range and hands the state to
/// the front-end. The trailing events let it react the way it would to a
/// local engine: show the settings, switch to the main screen when logged in.
fn start_session(hello: &Hello, search_ids: &mut SearchIds, events: &mpsc::UnboundedSender<Event>) {
    search_ids.use_range(hello.search_range);
    let _ = events.send(Event::StateReplaced(Box::new(hello.state.clone())));
    if let Some(settings) = &hello.state.settings {
        let _ = events.send(Event::SettingsChanged(Box::new(settings.clone())));
    }
    let _ = events.send(Event::Connection(hello.state.connection.clone()));
}

struct Bridge {
    request: tungstenite::handshake::client::Request,
    command_rx: mpsc::UnboundedReceiver<Command>,
    event_tx: mpsc::UnboundedSender<Event>,
    search_ids: SearchIds,
    browses: PendingBrowses,
}

enum Ended {
    /// The front-end quit or sent `Shutdown`.
    Quit,
    Lost(String),
}

impl Bridge {
    async fn run(mut self, mut socket: Socket) {
        loop {
            match self.pump(&mut socket).await {
                Ended::Quit => {
                    let _ = socket.close(None).await;
                    return;
                }
                Ended::Lost(reason) => {
                    self.report_lost(&reason);
                    match self.reconnect().await {
                        Some(new_socket) => socket = new_socket,
                        None => return,
                    }
                    if let Err(err) = self.ask_again(&mut socket).await {
                        tracing::debug!("could not ask seekd again for browses: {err}");
                    }
                }
            }
        }
    }

    /// seekd sends a browse's outcome to the connection that asked, so the
    /// browses asked for on the lost one are asked for again, once.
    async fn ask_again(&mut self, socket: &mut Socket) -> Result<(), tungstenite::Error> {
        let after = self.browses.reconnected(std::time::Instant::now());
        for username in after.give_up {
            self.fail_browse(username, pending_browses::LOST_AGAIN);
        }
        for username in after.ask_again {
            send_command(socket, Command::BrowseUser(username)).await?;
        }
        Ok(())
    }

    fn fail_browse(&self, username: String, reason: &str) {
        let _ = self
            .event_tx
            .send(pending_browses::browse_failed(username, reason));
    }

    fn fail_overdue_browses(&mut self) {
        for username in self.browses.overdue(std::time::Instant::now()) {
            self.fail_browse(username, pending_browses::NO_OUTCOME);
        }
    }

    async fn pump(&mut self, socket: &mut Socket) -> Ended {
        let mut last_heard = tokio::time::Instant::now();
        let mut check = tokio::time::interval(CHECK_INTERVAL);
        loop {
            tokio::select! {
                _ = check.tick() => {
                    if last_heard.elapsed() > SILENCE_LIMIT {
                        return Ended::Lost("seekd stopped answering".into());
                    }
                    self.fail_overdue_browses();
                }
                command = self.command_rx.recv() => {
                    let Some(command) = command else { return Ended::Quit };
                    if command == Command::Shutdown {
                        return Ended::Quit;
                    }
                    self.browses.command_sent(&command, std::time::Instant::now());
                    if let Err(err) = send_command(socket, command).await {
                        return Ended::Lost(err.to_string());
                    }
                }
                message = socket.next() => {
                    last_heard = tokio::time::Instant::now();
                    let message = match message {
                        Some(Ok(message)) => message,
                        Some(Err(err)) => return Ended::Lost(err.to_string()),
                        None => return Ended::Lost("seekd closed the connection".into()),
                    };
                    match message {
                        Message::Text(text) => match serde_json::from_str::<ServerMessage>(&text) {
                            Ok(ServerMessage::Event(event)) => {
                                self.browses.event_received(&event);
                                if self.event_tx.send(event).is_err() {
                                    return Ended::Quit;
                                }
                            }
                            Ok(ServerMessage::Hello { search_range, state, .. }) => {
                                // The daemon starts over when we fell behind.
                                let hello = Hello { search_range, state: *state };
                                start_session(&hello, &mut self.search_ids, &self.event_tx);
                            }
                            // This client never asks for history.
                            Ok(ServerMessage::History { .. }) => {}
                            Err(err) => tracing::warn!("unreadable message from seekd: {err}"),
                        },
                        Message::Close(Some(frame)) if frame.reason.as_str() == STOPPING => {
                            return Ended::Lost(STOPPING.into());
                        }
                        Message::Close(_) => return Ended::Lost("seekd closed the connection".into()),
                        _ => {}
                    }
                }
            }
        }
    }

    fn report_lost(&self, reason: &str) {
        let _ = self
            .event_tx
            .send(Event::Connection(ConnectionState::Disconnected {
                reason: Some(format!("Lost the connection to seekd: {reason}")),
            }));
        let _ = self.event_tx.send(Event::Notice {
            level: NoticeLevel::Warning,
            text: "Lost the connection to seekd. Trying again…".into(),
        });
    }

    /// Drops the commands sent while there was no connection, with a notice
    /// for each. Returns false if the front-end quit meanwhile.
    fn refuse_queued_commands(&mut self) -> bool {
        loop {
            match self.command_rx.try_recv() {
                Ok(Command::Shutdown) | Err(mpsc::error::TryRecvError::Disconnected) => {
                    return false;
                }
                Ok(command) => self.refuse_command(&command),
                Err(mpsc::error::TryRecvError::Empty) => return true,
            }
        }
    }

    /// A refused browse also fails, or its tab would wait for an answer
    /// that was never asked for.
    fn refuse_command(&self, command: &Command) {
        let _ = self.event_tx.send(Event::Notice {
            level: NoticeLevel::Warning,
            text: "Not connected to seekd, so that didn't go through.".into(),
        });
        if let Command::BrowseUser(username) = command {
            self.fail_browse(username.clone(), pending_browses::NOT_CONNECTED);
        }
    }

    /// Commands sent while the daemon is away are dropped with a notice:
    /// replaying them later could repeat a download the user gave up on.
    async fn reconnect(&mut self) -> Option<Socket> {
        let mut attempt = 0;
        loop {
            let delay = RECONNECT_DELAYS[attempt.min(RECONNECT_DELAYS.len() - 1)];
            attempt += 1;
            let wait = tokio::time::sleep(delay);
            tokio::pin!(wait);
            loop {
                tokio::select! {
                    () = &mut wait => break,
                    command = self.command_rx.recv() => match command {
                        None | Some(Command::Shutdown) => return None,
                        Some(command) => self.refuse_command(&command),
                    },
                }
            }
            self.fail_overdue_browses();
            let connected = open_socket(self.request.clone()).await;
            if !self.refuse_queued_commands() {
                return None;
            }
            match connected {
                Ok((socket, hello)) => {
                    start_session(&hello, &mut self.search_ids, &self.event_tx);
                    let _ = self.event_tx.send(Event::Notice {
                        level: NoticeLevel::Info,
                        text: "Connected to seekd again.".into(),
                    });
                    return Some(socket);
                }
                Err(RemoteError::Unauthorized) => {
                    let _ = self.event_tx.send(Event::Notice {
                        level: NoticeLevel::Error,
                        text: "seekd no longer accepts this token. Restart with the new one."
                            .into(),
                    });
                    return None;
                }
                Err(err) => tracing::debug!("seekd still unreachable: {err}"),
            }
        }
    }
}

async fn send_command(socket: &mut Socket, command: Command) -> Result<(), tungstenite::Error> {
    let text = serde_json::to_string(&ClientMessage::Command(command))
        .map_err(|err| tungstenite::Error::Io(std::io::Error::other(err)))?;
    socket.send(Message::Text(text.into())).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_websocket_urls_are_accepted() {
        assert!(matches!(
            build_request("http://localhost:5030", None),
            Err(RemoteError::BadUrl(_))
        ));
        let request = build_request("ws://localhost:5030/api/ws", Some("secret")).unwrap();
        assert_eq!(
            request.headers()[header::AUTHORIZATION],
            HeaderValue::from_static("Bearer secret")
        );
    }

    #[test]
    fn a_range_given_again_continues_its_ids() {
        let next = Arc::new(AtomicU32::new(1));
        let mut ids = SearchIds {
            next: next.clone(),
            range: None,
            stopped_at: HashMap::new(),
        };
        ids.use_range(1);
        assert_eq!(next.load(Ordering::Relaxed), SEARCH_IDS_PER_RANGE + 1);
        next.fetch_add(2, Ordering::Relaxed);
        ids.use_range(1);
        assert_eq!(next.load(Ordering::Relaxed), SEARCH_IDS_PER_RANGE + 3);
        ids.use_range(2);
        assert_eq!(next.load(Ordering::Relaxed), 2 * SEARCH_IDS_PER_RANGE + 1);
        ids.use_range(1);
        assert_eq!(next.load(Ordering::Relaxed), SEARCH_IDS_PER_RANGE + 3);
    }

    async fn say_hello(listener: &tokio::net::TcpListener, version: u32) -> Socket {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(MaybeTlsStream::Plain(stream))
            .await
            .unwrap();
        let hello = ServerMessage::Hello {
            version,
            search_range: 1,
            state: Box::default(),
            capabilities: slsk_model::remote::Capabilities::default(),
        };
        let text = serde_json::to_string(&hello).unwrap();
        socket.send(Message::Text(text.into())).await.unwrap();
        socket
    }

    /// A daemon that sends `hello`, then hands each text message it reads
    /// to `answer` until that returns false.
    async fn serve_once(
        listener: &tokio::net::TcpListener,
        mut answer: impl FnMut(ClientMessage) -> (Vec<ServerMessage>, bool),
    ) -> Socket {
        let mut socket = say_hello(listener, PROTOCOL_VERSION).await;
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else {
                continue;
            };
            let (replies, more) = answer(serde_json::from_str(&text).unwrap());
            for reply in replies {
                let text = serde_json::to_string(&reply).unwrap();
                socket.send(Message::Text(text.into())).await.unwrap();
            }
            if !more {
                break;
            }
        }
        socket
    }

    fn is_browse_of_bob(message: &ClientMessage) -> bool {
        *message == ClientMessage::Command(Command::BrowseUser("bob".into()))
    }

    #[test]
    fn a_browse_under_way_is_asked_for_again_after_a_reconnect() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let daemon = runtime.spawn(async move {
            let first = serve_once(&listener, |message| {
                (Vec::new(), !is_browse_of_bob(&message))
            });
            drop(first.await);
            let answer = ServerMessage::Event(Event::BrowseResult {
                username: "bob".into(),
                folders: Vec::new(),
            });
            serve_once(&listener, move |message| {
                if is_browse_of_bob(&message) {
                    (vec![answer.clone()], true)
                } else {
                    (Vec::new(), true)
                }
            })
            .await
        });

        let (client, mut events) = connect(&format!("ws://127.0.0.1:{port}/api/ws"), None).unwrap();
        client.send(Command::BrowseUser("bob".into()));
        let outcome = runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    match events.recv().await {
                        Some(event @ (Event::BrowseResult { .. } | Event::BrowseFailed { .. })) => {
                            return event;
                        }
                        Some(_) => {}
                        None => panic!("the client stopped"),
                    }
                }
            })
            .await
            .expect("no outcome for the browse")
        });
        assert!(
            matches!(outcome, Event::BrowseResult { ref username, .. } if username == "bob"),
            "{outcome:?}"
        );
        daemon.abort();
    }

    #[test]
    fn a_browse_result_larger_than_a_default_frame_arrives() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let path = "a".repeat(20 << 20);
        let answer = ServerMessage::Event(Event::BrowseResult {
            username: "bob".into(),
            folders: vec![slsk_model::api::SharedFolder {
                path: path.clone(),
                files: Vec::new(),
            }],
        });
        let daemon = runtime.spawn(async move {
            serve_once(&listener, move |message| {
                let replies = if is_browse_of_bob(&message) {
                    vec![answer.clone()]
                } else {
                    Vec::new()
                };
                (replies, true)
            })
            .await
        });

        let (client, mut events) = connect(&format!("ws://127.0.0.1:{port}/api/ws"), None).unwrap();
        client.send(Command::BrowseUser("bob".into()));
        let folders = runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(20), async {
                loop {
                    match events.recv().await {
                        Some(Event::BrowseResult { folders, .. }) => return folders,
                        Some(Event::Connection(ConnectionState::Disconnected {
                            reason: Some(reason),
                        })) => panic!("{reason}"),
                        Some(_) => {}
                        None => panic!("the client stopped"),
                    }
                }
            })
            .await
            .expect("no browse result")
        });
        assert_eq!(folders[0].path.len(), path.len());
        daemon.abort();
    }

    #[test]
    fn an_unreachable_daemon_is_an_error() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let result = connect(&format!("ws://127.0.0.1:{port}/api/ws"), None);
        assert!(matches!(result, Err(RemoteError::Unreachable(_))));
    }

    #[test]
    fn a_seekd_of_another_version_is_refused() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let daemon = runtime.spawn(async move { say_hello(&listener, PROTOCOL_VERSION + 1).await });
        let result = connect(&format!("ws://127.0.0.1:{port}/api/ws"), None);
        assert!(
            matches!(result, Err(RemoteError::Version(version)) if version == PROTOCOL_VERSION + 1),
            "{:?}",
            result.err()
        );
        daemon.abort();
    }
}
