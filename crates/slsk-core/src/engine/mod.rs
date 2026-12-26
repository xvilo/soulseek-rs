//! The engine task. It owns every connection and turns commands into
//! protocol traffic and protocol traffic into events.
//!
//! One loop waits on everything at once: front-end commands, news from the
//! server connection, news from peer connections and other background
//! tasks, the reconnect timer and the keepalive tick. All state lives in
//! [`Engine`], so handlers are plain methods with no locking.

mod browse;
mod chat;
mod config;
mod connect;
mod distributed;
mod files;
mod inbox;
mod listener;
mod peer_connection;
mod peers;
mod port_check;
mod port_mapping;
mod requests;
mod search;
mod server;
mod session;
mod shares;
mod transfers;
mod upload_status;
mod user_info;
mod users;

use std::collections::BTreeSet;
use std::net::SocketAddrV4;
use std::time::SystemTime;

use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_proto::login::{CLIENT_MAJOR_VERSION, CLIENT_MINOR_VERSION, login_hash};
use slsk_proto::server::{FromServer, ToServer};
use slsk_proto::types::UserStatus;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};

use crate::api::{Command, ConnectionState, Event, Gap, GapReason, NoticeLevel, PortStatus};
pub use config::{EngineConfig, PortMappingMode};
use connect::PendingConnects;
use distributed::Distributed;
use inbox::{Background, Timer};
use listener::Listener;
use peers::Peers;
use port_check::PortChecks;
use port_mapping::PortMapping;
use requests::PendingRequests;
use search::Searches;
use server::{LinkEvent, LinkId, ServerLink};
use session::{Credentials, Phase, Session, login_failure_text};
use shares::Shares;
use transfers::{Transfers, download_destination};
use upload_status::UploadStatus;
use users::UserList;

pub(crate) async fn run(
    paths: Paths,
    config: EngineConfig,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<Event>,
) {
    let (link_events, mut link_inbox) = mpsc::unbounded_channel();
    let (inbox, mut background) = mpsc::unbounded_channel();
    let mut engine = Engine::new(paths, config, events, link_events, inbox);
    engine.raise_open_file_limit();
    engine.start_listening();
    engine.load_shares();
    engine.load_download_queue();

    // An app-level ping rather than TCP keepalive: tokio can only switch
    // keepalive on with the OS default idle time, two hours on macOS, which
    // is longer than home routers keep an idle mapping open.
    let interval = engine.config.keepalive_interval;
    let mut keepalive = tokio::time::interval_at(Instant::now() + interval, interval);
    keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let interval = engine.config.download_queue_check_interval;
    let mut queue_check = tokio::time::interval_at(Instant::now() + interval, interval);
    queue_check.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        let reconnect_at = engine.reconnect_at;
        tokio::select! {
            command = commands.recv() => match command {
                Some(Command::Shutdown) | None => break,
                Some(command) => engine.handle_command(command),
            },
            Some(event) = link_inbox.recv() => engine.handle_link_event(event),
            Some(news) = background.recv() => engine.handle_background(news),
            () = sleep_until(reconnect_at) => engine.reconnect(),
            _ = keepalive.tick() => engine.send_keepalive(),
            _ = queue_check.tick() => engine.check_queued_downloads(),
        }
    }

    engine.save_download_queue_now().await;

    // The runtime ends with this function, so the router is told about the
    // port now or never.
    if let Some(mapping) = engine.port_mapping.take() {
        let _ = tokio::time::timeout(engine.config.port_mapping_timeout, mapping.stop()).await;
    }
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

struct Engine {
    paths: Paths,
    config: EngineConfig,
    settings: Settings,
    events: mpsc::UnboundedSender<Event>,
    link_events: mpsc::UnboundedSender<LinkEvent>,
    server: Option<ServerLink>,
    next_link_id: LinkId,
    session: Session,
    /// When the server last sent anything while we were logged in. Chat
    /// may be missing from then until the next login.
    last_heard: Option<SystemTime>,
    reconnect_at: Option<Instant>,
    /// Rooms joined, rejoined after any login until left, and users
    /// watched this session, watched again after an automatic reconnect.
    joined_rooms: BTreeSet<String>,
    watched_users: BTreeSet<String>,
    inbox: mpsc::UnboundedSender<Background>,
    listener: Option<Listener>,
    port_mapping: Option<PortMapping>,
    /// The last mapping being removed from the router.
    port_release: Option<JoinHandle<()>>,
    port_checks: PortChecks,
    /// The last port status the front-ends were told, for failure reasons.
    port_status: PortStatus,
    peers: Peers,
    pending_connects: PendingConnects,
    /// Tokens for our searches and connection requests. The server and
    /// peers echo them back, so they only need to be unique to us.
    last_token: u32,
    searches: Searches,
    shares: Shares,
    browses: PendingRequests,
    browse_reports: browse::BrowseReports,
    user_infos: PendingRequests,
    distributed: Distributed,
    upload_status: UploadStatus,
    transfers: Transfers,
}

impl Engine {
    fn new(
        paths: Paths,
        config: EngineConfig,
        events: mpsc::UnboundedSender<Event>,
        link_events: mpsc::UnboundedSender<LinkEvent>,
        inbox: mpsc::UnboundedSender<Background>,
    ) -> Self {
        if let Err(err) = paths.ensure_dirs() {
            tracing::warn!(%err, "could not create the app folders");
        }
        let loaded = Settings::load(&paths);
        let upload_status = UploadStatus::idle(&loaded.settings);
        let transfers = Transfers::new(&loaded.settings.limits, &config.stats);
        let engine = Self {
            paths,
            config,
            settings: loaded.settings,
            events,
            link_events,
            server: None,
            next_link_id: 0,
            session: Session::new(),
            last_heard: None,
            reconnect_at: None,
            joined_rooms: BTreeSet::new(),
            watched_users: BTreeSet::new(),
            inbox,
            listener: None,
            port_mapping: None,
            port_release: None,
            port_checks: PortChecks::default(),
            port_status: PortStatus::Unknown,
            peers: Peers::default(),
            pending_connects: PendingConnects::default(),
            last_token: 0,
            searches: Searches::default(),
            shares: Shares::default(),
            browses: PendingRequests::default(),
            browse_reports: browse::BrowseReports::default(),
            user_infos: PendingRequests::default(),
            distributed: Distributed::default(),
            upload_status,
            transfers,
        };
        engine.emit(Event::SettingsChanged(Box::new(engine.settings.clone())));
        if let Some(warning) = loaded.warning {
            engine.notice(NoticeLevel::Warning, warning);
        }
        engine
    }

    fn next_token(&mut self) -> u32 {
        self.last_token = self.last_token.wrapping_add(1);
        self.last_token
    }

    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn notice(&self, level: NoticeLevel, text: impl Into<String>) {
        self.emit(Event::Notice {
            level,
            text: text.into(),
        });
    }

    fn emit_connection(&self, state: ConnectionState) {
        self.emit(Event::Connection(state));
    }

    fn set_port_status(&mut self, status: PortStatus) {
        self.port_status = status.clone();
        self.emit(Event::Port(status));
    }

    /// Tells the server the port peers can reach us on. Without a listener
    /// it says 0, so peers don't spend their connect timeout on a port
    /// nobody answers.
    fn advertise_port(&self) {
        let port = self.listener.as_ref().map_or(0, |listener| listener.port);
        if port == 0 {
            tracing::debug!("not listening; told the server we have no port");
        }
        self.send(ToServer::SetWaitPort {
            port: u32::from(port),
        });
    }

    /// Offline, a command for the server can't be carried out, so the user
    /// is told instead.
    fn ensure_logged_in(&self) -> bool {
        let logged_in = self.session.is_logged_in();
        if !logged_in {
            self.notice(NoticeLevel::Warning, "Not connected to the server");
        }
        logged_in
    }

    fn send_for_user(&self, message: ToServer) {
        if self.ensure_logged_in() {
            self.send(message);
        }
    }

    fn send(&self, message: ToServer) {
        if let Some(server) = &self.server {
            server.send(message);
        }
    }

    fn handle_command(&mut self, command: Command) {
        match command {
            Command::Connect { username, password } => {
                self.watched_users.clear();
                self.session.start_login(Credentials { username, password });
                self.open_connection();
            }
            Command::Disconnect => self.disconnect(),
            Command::Shutdown => {} // The run loop stops before this is reached.
            Command::SetAway(away) => {
                self.session.away = away;
                self.send_for_user(ToServer::SetStatus {
                    status: self.own_status(),
                });
            }
            Command::SendPrivateMessage { username, text } => {
                self.send_private_message(username, text);
            }
            Command::RefreshRoomList => self.send_for_user(ToServer::GetRoomList),
            Command::JoinRoom(room) => self.send_for_user(ToServer::JoinRoom {
                room,
                private: false,
            }),
            Command::LeaveRoom(room) => self.send_for_user(ToServer::LeaveRoom { room }),
            Command::SayInRoom { room, text } => self.send_for_user(ToServer::SayChatroom {
                room,
                message: text,
            }),
            Command::WatchUser(username) => self.watch_user(username),
            Command::Search { id, query } => self.start_search(id, query),
            Command::CancelSearch(id) => self.cancel_search(id),
            Command::BrowseUser(username) => self.browse_user(&username),
            Command::GetUserInfo(username) => self.get_user_info(&username),
            Command::RescanShares => self.rescan_shares(),
            Command::CheckPort => self.check_port(),
            Command::AddBuddy(username) => self.add_to_list(UserList::Buddies, username),
            Command::RemoveBuddy(username) => self.remove_from_list(UserList::Buddies, &username),
            Command::BanUser(username) => self.add_to_list(UserList::Banned, username),
            Command::UnbanUser(username) => self.remove_from_list(UserList::Banned, &username),
            Command::IgnoreUser(username) => self.add_to_list(UserList::Ignored, username),
            Command::UnignoreUser(username) => {
                self.remove_from_list(UserList::Ignored, &username);
            }
            Command::UpdateSettings(settings) => self.update_settings(*settings),
            Command::Download { username, file } => {
                let folder = file
                    .folder()
                    .rsplit('\\')
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let destination = download_destination(
                    &self.settings.downloads,
                    Some(&username),
                    &[&folder],
                    file.file_name(),
                );
                self.download(username, file, destination);
            }
            Command::DownloadFolder { username, folder } => {
                self.download_folder(&username, folder);
            }
            Command::DownloadInto {
                username,
                file,
                folders,
            } => {
                let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
                let destination = download_destination(
                    &self.settings.downloads,
                    None,
                    &folders,
                    file.file_name(),
                );
                self.download(username, file, destination);
            }
            Command::PauseTransfer(id) => self.pause_transfer(id),
            Command::ResumeTransfer(id) | Command::RetryTransfer(id) => self.resume_transfer(id),
            Command::RemoveTransfer(id) => self.remove_transfer(id),
            Command::ClearFinishedTransfers => self.clear_finished_transfers(),
        }
    }

    fn open_connection(&mut self) {
        let Some(credentials) = self.session.credentials.clone() else {
            return;
        };
        self.reconnect_at = None;
        self.next_link_id += 1;
        let network = &self.settings.network;
        let link = ServerLink::open(
            self.next_link_id,
            network.server_host.clone(),
            network.server_port,
            self.config.server_silence_timeout,
            self.link_events.clone(),
        );
        self.start_timer(self.config.login_timeout, Timer::Login(link.id));
        link.send(ToServer::Login {
            hash: login_hash(&credentials.username, &credentials.password),
            username: credentials.username,
            password: credentials.password,
            major: CLIENT_MAJOR_VERSION,
            minor: CLIENT_MINOR_VERSION,
        });
        self.server = Some(link);
        self.emit_connection(ConnectionState::Connecting);
    }

    fn disconnect(&mut self) {
        self.server = None;
        self.reconnect_at = None;
        self.session.end();
        self.server_session_ended();
        self.emit_connection(ConnectionState::Disconnected { reason: None });
    }

    fn reconnect(&mut self) {
        self.reconnect_at = None;
        self.session.phase = Phase::LoggingIn;
        self.open_connection();
    }

    fn login_timed_out(&mut self, link: LinkId) {
        let current = self.server.as_ref().map(|server| server.id);
        if current == Some(link) && self.session.phase == Phase::LoggingIn {
            self.connection_lost("The server did not answer the login".into());
        }
    }

    fn send_keepalive(&self) {
        if self.session.is_logged_in() {
            self.send(ToServer::CheckPrivileges);
        }
    }

    fn own_status(&self) -> UserStatus {
        if self.session.away {
            UserStatus::Away
        } else {
            UserStatus::Online
        }
    }

    fn handle_link_event(&mut self, event: LinkEvent) {
        let current = self.server.as_ref().map(|server| server.id);
        match event {
            LinkEvent::Message { link, message } if Some(link) == current => {
                if self.session.is_logged_in() {
                    self.last_heard = Some(SystemTime::now());
                }
                self.handle_server_message(message);
            }
            LinkEvent::Closed { link, reason } if Some(link) == current => {
                self.connection_lost(reason);
            }
            stale => tracing::debug!(?stale, "ignored news from an old connection"),
        }
    }

    fn connection_lost(&mut self, reason: String) {
        self.server = None;
        self.session.phase = Phase::WaitingToReconnect;
        self.server_session_ended();
        if !self.session.reconnect {
            self.session.end();
            self.emit_connection(ConnectionState::Disconnected {
                reason: Some(reason),
            });
            return;
        }
        let delay = self.session.schedule_retry(&self.config);
        self.reconnect_at = Some(Instant::now() + delay);
        self.emit_connection(ConnectionState::Reconnecting {
            retry_in_secs: delay.as_secs(),
            reason,
        });
    }

    fn handle_server_message(&mut self, message: FromServer) {
        match message {
            FromServer::LoginOk { motd, .. } => self.logged_in(motd),
            FromServer::LoginFailed { reason, detail } => {
                self.server = None;
                self.session.end();
                self.emit_connection(ConnectionState::Disconnected {
                    reason: Some(login_failure_text(&reason, detail.as_deref())),
                });
            }
            FromServer::Relogged => {
                self.server = None;
                self.reconnect_at = None;
                self.session.end();
                self.server_session_ended();
                self.emit(Event::LoggedInElsewhere);
                self.emit_connection(ConnectionState::Disconnected {
                    reason: Some("Your account logged in from somewhere else".into()),
                });
            }
            FromServer::WatchUserReply { username, stats } => {
                self.watch_reply_received(username, stats);
            }
            FromServer::UserStatusUpdate {
                username,
                status,
                privileged,
            } => {
                self.uploader_status_changed(&username, status);
                self.emit(Event::UserStatus {
                    username,
                    status,
                    privileged,
                });
            }
            FromServer::UserStatsReply { username, stats } => {
                self.emit(Event::UserStats { username, stats });
            }
            FromServer::AdminMessage { message } => self.notice(NoticeLevel::Info, message),
            FromServer::PrivateMessage {
                id,
                timestamp,
                username,
                message,
                ..
            } => self.private_message_received(id, timestamp, username, message),
            FromServer::RoomList {
                public,
                owned_private,
                private,
                ..
            } => self.emit(Event::RoomList(chat::room_summaries(
                public,
                owned_private,
                private,
            ))),
            FromServer::RoomJoined { room, users, .. } => self.room_joined(room, users),
            FromServer::RoomLeft { room } => self.room_left(room),
            FromServer::UserJoinedRoom { room, user } => self.emit(Event::UserJoinedRoom {
                room,
                member: chat::room_member(user),
            }),
            FromServer::UserLeftRoom { room, username } => {
                self.emit(Event::UserLeftRoom { room, username });
            }
            FromServer::ChatroomMessage {
                room,
                username,
                message,
            } => self.room_message_received(room, username, message),
            FromServer::PeerAddress {
                username, ip, port, ..
            } => {
                self.peer_address_received(&username, ip, port);
            }
            FromServer::ConnectToPeerRequest {
                username,
                kind,
                ip,
                port,
                token,
                ..
            } => match u16::try_from(port) {
                Ok(port) if port != 0 => {
                    self.connect_back(username, kind, SocketAddrV4::new(ip, port), token);
                }
                _ => self.send(ToServer::CantConnectToPeer { token, username }),
            },
            FromServer::CantConnectToPeer { token } => self.indirect_failed(token),
            FromServer::SearchRequest {
                username,
                token,
                query,
            } => self.answer_search(username, token, &query),
            FromServer::PossibleParents { parents } => self.possible_parents_received(parents),
            FromServer::Embedded { code, message } => {
                self.embedded_message_received(code, &message);
            }
            FromServer::ResetDistributed => self.reset_distributed(),
            FromServer::ExcludedSearchPhrases { phrases } => {
                self.shares.excluded_phrases = phrases;
            }
            other => tracing::debug!(?other, "server message not handled"),
        }
    }

    /// Our place in the distributed network and our connection requests
    /// went through the server, so they end with the session.
    fn server_session_ended(&mut self) {
        self.reset_distributed();
        self.fail_all_connects("Lost the connection to the server");
    }

    fn logged_in(&mut self, motd: String) {
        self.session.logged_in();
        self.emit_connection(ConnectionState::LoggedIn {
            username: self.session.username().to_owned(),
            motd,
        });
        let now = SystemTime::now();
        if let Some(from) = self.last_heard.replace(now)
            && from < now
        {
            self.emit(Event::GapRecorded(Gap {
                from,
                to: now,
                reason: GapReason::ServerDisconnected,
            }));
        }
        if self.listener.is_some() {
            self.advertise_port();
            self.port_settled();
        } else {
            self.notice(
                NoticeLevel::Warning,
                "Seek isn't listening for other users, so only those who accept connections can reach you",
            );
        }
        self.send(ToServer::SetStatus {
            status: self.own_status(),
        });
        self.announce_shares();
        self.send(ToServer::HaveNoParent { no_parent: true });
        self.send(ToServer::AcceptChildren { accept: false });
        self.send(ToServer::GetRoomList);

        let mut rooms: BTreeSet<String> =
            self.settings.chat.auto_join_rooms.iter().cloned().collect();
        rooms.extend(self.joined_rooms.iter().cloned());
        for room in rooms {
            self.send(ToServer::JoinRoom {
                room,
                private: false,
            });
        }
        let mut users: BTreeSet<String> = self.settings.users.buddies.iter().cloned().collect();
        users.extend(self.watched_users.iter().cloned());
        for username in users {
            self.send_watch(username);
        }
        self.request_queued_downloads();
        self.start_uploads();
    }
}
