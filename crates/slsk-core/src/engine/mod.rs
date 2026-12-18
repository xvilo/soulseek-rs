//! The engine task. It owns every connection and turns commands into
//! protocol traffic and protocol traffic into events.
//!
//! One loop waits on everything at once: front-end commands, news from the
//! server connection, the reconnect timer and the keepalive tick. All state
//! lives in [`Engine`], so handlers are plain methods with no locking.

mod chat;
mod config;
mod server;
mod session;
mod users;

use std::collections::BTreeSet;

use slsk_config::paths::Paths;
use slsk_config::settings::Settings;
use slsk_proto::login::{CLIENT_MAJOR_VERSION, CLIENT_MINOR_VERSION, login_hash};
use slsk_proto::server::{FromServer, ToServer};
use slsk_proto::types::UserStatus;
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior};

use crate::api::{Command, ConnectionState, Event, NoticeLevel};
pub use config::EngineConfig;
use server::{LinkEvent, LinkId, ServerLink};
use session::{Credentials, Phase, Session, login_failure_text};
use users::UserList;

pub(crate) async fn run(
    paths: Paths,
    config: EngineConfig,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<Event>,
) {
    let (link_events, mut link_inbox) = mpsc::unbounded_channel();
    let mut engine = Engine::new(&paths, config, events, link_events);

    // An app-level ping rather than TCP keepalive: tokio can only switch
    // keepalive on with the OS default idle time, two hours on macOS, which
    // is longer than home routers keep an idle mapping open.
    let interval = engine.config.keepalive_interval;
    let mut keepalive = tokio::time::interval_at(Instant::now() + interval, interval);
    keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        let reconnect_at = engine.reconnect_at;
        tokio::select! {
            command = commands.recv() => match command {
                Some(command) => engine.handle_command(command),
                None => break,
            },
            Some(event) = link_inbox.recv() => engine.handle_link_event(event),
            () = sleep_until(reconnect_at) => engine.reconnect(),
            _ = keepalive.tick() => engine.send_keepalive(),
        }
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
    reconnect_at: Option<Instant>,
    /// Rooms and users from this session, joined and watched again after
    /// an automatic reconnect.
    joined_rooms: BTreeSet<String>,
    watched_users: BTreeSet<String>,
}

impl Engine {
    fn new(
        paths: &Paths,
        config: EngineConfig,
        events: mpsc::UnboundedSender<Event>,
        link_events: mpsc::UnboundedSender<LinkEvent>,
    ) -> Self {
        if let Err(err) = paths.ensure_dirs() {
            tracing::warn!(%err, "could not create the app folders");
        }
        let loaded = Settings::load(paths);
        let engine = Self {
            paths: paths.clone(),
            config,
            settings: loaded.settings,
            events,
            link_events,
            server: None,
            next_link_id: 0,
            session: Session::new(),
            reconnect_at: None,
            joined_rooms: BTreeSet::new(),
            watched_users: BTreeSet::new(),
        };
        engine.emit(Event::SettingsChanged(Box::new(engine.settings.clone())));
        if let Some(warning) = loaded.warning {
            engine.notice(NoticeLevel::Warning, warning);
        }
        engine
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
                self.joined_rooms.clear();
                self.watched_users.clear();
                self.session.start_login(Credentials { username, password });
                self.open_connection();
            }
            Command::Disconnect => self.disconnect(),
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
            // User info comes from the peer, which the peer connections will
            // handle.
            Command::GetUserInfo(_) => {}
            Command::AddBuddy(username) => self.add_to_list(UserList::Buddies, username),
            Command::RemoveBuddy(username) => self.remove_from_list(UserList::Buddies, &username),
            Command::BanUser(username) => self.add_to_list(UserList::Banned, username),
            Command::UnbanUser(username) => self.remove_from_list(UserList::Banned, &username),
            Command::IgnoreUser(username) => self.add_to_list(UserList::Ignored, username),
            Command::UnignoreUser(username) => {
                self.remove_from_list(UserList::Ignored, &username);
            }
            Command::UpdateSettings(settings) => self.update_settings(*settings),
            other => tracing::debug!(?other, "command not handled yet"),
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
            self.link_events.clone(),
        );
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
        self.emit_connection(ConnectionState::Disconnected { reason: None });
    }

    fn reconnect(&mut self) {
        self.reconnect_at = None;
        self.session.phase = Phase::LoggingIn;
        self.open_connection();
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
        if !self.session.reconnect {
            self.session.end();
            self.emit_connection(ConnectionState::Disconnected {
                reason: Some(reason),
            });
            return;
        }
        let delay = self.config.reconnect_delay(self.session.failed_attempts);
        self.session.failed_attempts += 1;
        self.session.phase = Phase::WaitingToReconnect;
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
            } => self.emit(Event::UserStatus {
                username,
                status,
                privileged,
            }),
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
            other => tracing::debug!(?other, "server message not handled"),
        }
    }

    fn logged_in(&mut self, motd: String) {
        self.session.logged_in();
        self.emit_connection(ConnectionState::LoggedIn {
            username: self.session.username().to_owned(),
            motd,
        });
        self.send(ToServer::SetWaitPort {
            port: u32::from(self.settings.network.listen_port),
        });
        self.send(ToServer::SetStatus {
            status: self.own_status(),
        });
        self.send(ToServer::SharedFoldersFiles {
            folders: 0,
            files: 0,
        });
        self.send(ToServer::HaveNoParent { no_parent: true });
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
    }
}
