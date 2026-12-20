//! Messages on the connection to the Soulseek server. Field layouts follow
//! <https://nicotine-plus.org/doc/SLSKPROTOCOL.html#server-messages>.

use std::net::Ipv4Addr;

use crate::Message;
use crate::error::DecodeError;
use crate::frame::CodeWidth;
use crate::types::{ConnectionType, UserStats, UserStatus, Wire};
use crate::wire::{Reader, Writer};

mod code {
    pub const LOGIN: u32 = 1;
    pub const SET_WAIT_PORT: u32 = 2;
    pub const GET_PEER_ADDRESS: u32 = 3;
    pub const WATCH_USER: u32 = 5;
    pub const UNWATCH_USER: u32 = 6;
    pub const GET_USER_STATUS: u32 = 7;
    pub const SAY_CHATROOM: u32 = 13;
    pub const JOIN_ROOM: u32 = 14;
    pub const LEAVE_ROOM: u32 = 15;
    pub const USER_JOINED_ROOM: u32 = 16;
    pub const USER_LEFT_ROOM: u32 = 17;
    pub const CONNECT_TO_PEER: u32 = 18;
    pub const MESSAGE_USER: u32 = 22;
    pub const MESSAGE_ACKED: u32 = 23;
    pub const FILE_SEARCH: u32 = 26;
    pub const SET_STATUS: u32 = 28;
    pub const SHARED_FOLDERS_FILES: u32 = 35;
    pub const GET_USER_STATS: u32 = 36;
    pub const RELOGGED: u32 = 41;
    pub const USER_SEARCH: u32 = 42;
    pub const ROOM_LIST: u32 = 64;
    pub const ADMIN_MESSAGE: u32 = 66;
    pub const PRIVILEGED_USERS: u32 = 69;
    pub const HAVE_NO_PARENT: u32 = 71;
    pub const PARENT_MIN_SPEED: u32 = 83;
    pub const PARENT_SPEED_RATIO: u32 = 84;
    pub const CHECK_PRIVILEGES: u32 = 92;
    pub const EMBEDDED_MESSAGE: u32 = 93;
    pub const ACCEPT_CHILDREN: u32 = 100;
    pub const POSSIBLE_PARENTS: u32 = 102;
    pub const WISHLIST_INTERVAL: u32 = 104;
    pub const ROOM_SEARCH: u32 = 120;
    pub const SEND_UPLOAD_SPEED: u32 = 121;
    pub const BRANCH_LEVEL: u32 = 126;
    pub const BRANCH_ROOT: u32 = 127;
    pub const RESET_DISTRIBUTED: u32 = 130;
    pub const EXCLUDED_SEARCH_PHRASES: u32 = 160;
    pub const CANT_CONNECT_TO_PEER: u32 = 1001;
}

const INVALID_USERNAME: &str = "INVALIDUSERNAME";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToServer {
    Login {
        username: String,
        password: String,
        major: u32,
        hash: String,
        minor: u32,
    },
    SetWaitPort {
        port: u32,
    },
    GetPeerAddress {
        username: String,
    },
    WatchUser {
        username: String,
    },
    UnwatchUser {
        username: String,
    },
    GetUserStatus {
        username: String,
    },
    SayChatroom {
        room: String,
        message: String,
    },
    JoinRoom {
        room: String,
        private: bool,
    },
    LeaveRoom {
        room: String,
    },
    ConnectToPeer {
        token: u32,
        username: String,
        kind: ConnectionType,
    },
    MessageUser {
        username: String,
        message: String,
    },
    MessageAcked {
        id: u32,
    },
    FileSearch {
        token: u32,
        query: String,
    },
    SetStatus {
        status: UserStatus,
    },
    SharedFoldersFiles {
        folders: u32,
        files: u32,
    },
    GetUserStats {
        username: String,
    },
    UserSearch {
        username: String,
        token: u32,
        query: String,
    },
    GetRoomList,
    HaveNoParent {
        no_parent: bool,
    },
    CheckPrivileges,
    AcceptChildren {
        accept: bool,
    },
    RoomSearch {
        room: String,
        token: u32,
        query: String,
    },
    SendUploadSpeed {
        speed: u32,
    },
    BranchLevel {
        level: u32,
    },
    BranchRoot {
        username: String,
    },
    CantConnectToPeer {
        token: u32,
        username: String,
    },
    Unknown {
        code: u32,
        payload: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomUser {
    pub username: String,
    pub status: UserStatus,
    pub stats: UserStats,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FromServer {
    LoginOk {
        motd: String,
        own_ip: Ipv4Addr,
        password_hash: String,
        supporter: bool,
    },
    LoginFailed {
        reason: String,
        detail: Option<String>,
    },
    PeerAddress {
        username: String,
        ip: Ipv4Addr,
        port: u32,
        obfuscation_type: u32,
        obfuscated_port: u16,
    },
    WatchUserReply {
        username: String,
        stats: Option<(UserStatus, UserStats)>,
    },
    UserStatusUpdate {
        username: String,
        status: UserStatus,
        privileged: bool,
    },
    ChatroomMessage {
        room: String,
        username: String,
        message: String,
    },
    RoomJoined {
        room: String,
        users: Vec<RoomUser>,
        owner: Option<String>,
        operators: Vec<String>,
    },
    RoomLeft {
        room: String,
    },
    UserJoinedRoom {
        room: String,
        user: RoomUser,
    },
    UserLeftRoom {
        room: String,
        username: String,
    },
    ConnectToPeerRequest {
        username: String,
        kind: ConnectionType,
        ip: Ipv4Addr,
        port: u32,
        token: u32,
        privileged: bool,
        obfuscation_type: u32,
        obfuscated_port: u32,
    },
    PrivateMessage {
        id: u32,
        timestamp: u32,
        username: String,
        message: String,
        is_new: bool,
    },
    SearchRequest {
        username: String,
        token: u32,
        query: String,
    },
    UserStatsReply {
        username: String,
        stats: UserStats,
    },
    Relogged,
    RoomList {
        public: Vec<(String, u32)>,
        owned_private: Vec<(String, u32)>,
        private: Vec<(String, u32)>,
        operated_private: Vec<String>,
    },
    AdminMessage {
        message: String,
    },
    PrivilegedUsers {
        usernames: Vec<String>,
    },
    ParentMinSpeed {
        speed: u32,
    },
    ParentSpeedRatio {
        ratio: u32,
    },
    PrivilegesLeft {
        seconds: u32,
    },
    /// A distributed-network message relayed by the server. Decode `message`
    /// with `distributed::decode_embedded`.
    Embedded {
        code: u8,
        message: Vec<u8>,
    },
    PossibleParents {
        parents: Vec<(String, Ipv4Addr, u32)>,
    },
    WishlistInterval {
        seconds: u32,
    },
    ResetDistributed,
    ExcludedSearchPhrases {
        phrases: Vec<String>,
    },
    CantConnectToPeer {
        token: u32,
    },
    Unknown {
        code: u32,
        payload: Vec<u8>,
    },
}

/// The server sends IPv4 addresses as a little-endian `u32` whose numeric
/// value is the address, so `[1, 0, 0, 127]` is 127.0.0.1.
fn put_ip(w: &mut Writer, ip: Ipv4Addr) {
    w.put_u32(u32::from(ip));
}

fn get_ip(r: &mut Reader) -> Result<Ipv4Addr, DecodeError> {
    Ok(Ipv4Addr::from(r.get_u32()?))
}

fn put_status(w: &mut Writer, status: UserStatus) {
    status.encode(w);
}

impl Message for ToServer {
    const WIDTH: CodeWidth = CodeWidth::U32;

    fn code(&self) -> u32 {
        match self {
            Self::Login { .. } => code::LOGIN,
            Self::SetWaitPort { .. } => code::SET_WAIT_PORT,
            Self::GetPeerAddress { .. } => code::GET_PEER_ADDRESS,
            Self::WatchUser { .. } => code::WATCH_USER,
            Self::UnwatchUser { .. } => code::UNWATCH_USER,
            Self::GetUserStatus { .. } => code::GET_USER_STATUS,
            Self::SayChatroom { .. } => code::SAY_CHATROOM,
            Self::JoinRoom { .. } => code::JOIN_ROOM,
            Self::LeaveRoom { .. } => code::LEAVE_ROOM,
            Self::ConnectToPeer { .. } => code::CONNECT_TO_PEER,
            Self::MessageUser { .. } => code::MESSAGE_USER,
            Self::MessageAcked { .. } => code::MESSAGE_ACKED,
            Self::FileSearch { .. } => code::FILE_SEARCH,
            Self::SetStatus { .. } => code::SET_STATUS,
            Self::SharedFoldersFiles { .. } => code::SHARED_FOLDERS_FILES,
            Self::GetUserStats { .. } => code::GET_USER_STATS,
            Self::UserSearch { .. } => code::USER_SEARCH,
            Self::GetRoomList => code::ROOM_LIST,
            Self::HaveNoParent { .. } => code::HAVE_NO_PARENT,
            Self::CheckPrivileges => code::CHECK_PRIVILEGES,
            Self::AcceptChildren { .. } => code::ACCEPT_CHILDREN,
            Self::RoomSearch { .. } => code::ROOM_SEARCH,
            Self::SendUploadSpeed { .. } => code::SEND_UPLOAD_SPEED,
            Self::BranchLevel { .. } => code::BRANCH_LEVEL,
            Self::BranchRoot { .. } => code::BRANCH_ROOT,
            Self::CantConnectToPeer { .. } => code::CANT_CONNECT_TO_PEER,
            Self::Unknown { code, .. } => *code,
        }
    }

    fn encode_payload(&self, w: &mut Writer) {
        match self {
            Self::Login {
                username,
                password,
                major,
                hash,
                minor,
            } => {
                w.put_str(username);
                w.put_str(password);
                w.put_u32(*major);
                w.put_str(hash);
                w.put_u32(*minor);
            }
            Self::SetWaitPort { port } => w.put_u32(*port),
            Self::GetPeerAddress { username }
            | Self::WatchUser { username }
            | Self::UnwatchUser { username }
            | Self::GetUserStatus { username }
            | Self::GetUserStats { username }
            | Self::BranchRoot { username } => w.put_str(username),
            Self::SayChatroom { room, message } => {
                w.put_str(room);
                w.put_str(message);
            }
            Self::JoinRoom { room, private } => {
                w.put_str(room);
                w.put_u32(u32::from(*private));
            }
            Self::LeaveRoom { room } => w.put_str(room),
            Self::ConnectToPeer {
                token,
                username,
                kind,
            } => {
                w.put_u32(*token);
                w.put_str(username);
                kind.encode(w);
            }
            Self::MessageUser { username, message } => {
                w.put_str(username);
                w.put_str(message);
            }
            Self::MessageAcked { id } => w.put_u32(*id),
            Self::FileSearch { token, query } => {
                w.put_u32(*token);
                w.put_str(query);
            }
            Self::SetStatus { status } => w.put_i32(*status as i32),
            Self::SharedFoldersFiles { folders, files } => {
                w.put_u32(*folders);
                w.put_u32(*files);
            }
            Self::UserSearch {
                username,
                token,
                query,
            } => {
                w.put_str(username);
                w.put_u32(*token);
                w.put_str(query);
            }
            Self::GetRoomList | Self::CheckPrivileges => {}
            Self::HaveNoParent { no_parent } => w.put_bool(*no_parent),
            Self::AcceptChildren { accept } => w.put_bool(*accept),
            Self::RoomSearch { room, token, query } => {
                w.put_str(room);
                w.put_u32(*token);
                w.put_str(query);
            }
            Self::SendUploadSpeed { speed } => w.put_u32(*speed),
            Self::BranchLevel { level } => w.put_u32(*level),
            Self::CantConnectToPeer { token, username } => {
                w.put_u32(*token);
                w.put_str(username);
            }
            Self::Unknown { payload, .. } => w.put_raw(payload),
        }
    }

    fn decode(code: u32, payload: &[u8]) -> Result<Self, DecodeError> {
        let r = &mut Reader::new(payload);
        Ok(match code {
            code::LOGIN => Self::Login {
                username: r.get_string()?,
                password: r.get_string()?,
                major: r.get_u32()?,
                hash: r.get_string()?,
                minor: r.get_u32()?,
            },
            code::SET_WAIT_PORT => Self::SetWaitPort { port: r.get_u32()? },
            code::GET_PEER_ADDRESS => Self::GetPeerAddress {
                username: r.get_string()?,
            },
            code::WATCH_USER => Self::WatchUser {
                username: r.get_string()?,
            },
            code::UNWATCH_USER => Self::UnwatchUser {
                username: r.get_string()?,
            },
            code::GET_USER_STATUS => Self::GetUserStatus {
                username: r.get_string()?,
            },
            code::SAY_CHATROOM => Self::SayChatroom {
                room: r.get_string()?,
                message: r.get_string()?,
            },
            code::JOIN_ROOM => Self::JoinRoom {
                room: r.get_string()?,
                private: !r.is_empty() && r.get_u32()? == 1,
            },
            code::LEAVE_ROOM => Self::LeaveRoom {
                room: r.get_string()?,
            },
            code::CONNECT_TO_PEER => Self::ConnectToPeer {
                token: r.get_u32()?,
                username: r.get_string()?,
                kind: ConnectionType::decode(r)?,
            },
            code::MESSAGE_USER => Self::MessageUser {
                username: r.get_string()?,
                message: r.get_string()?,
            },
            code::MESSAGE_ACKED => Self::MessageAcked { id: r.get_u32()? },
            code::FILE_SEARCH => Self::FileSearch {
                token: r.get_u32()?,
                query: r.get_string()?,
            },
            code::SET_STATUS => Self::SetStatus {
                status: crate::types::user_status_from_u32(r.get_i32()?.cast_unsigned())?,
            },
            code::SHARED_FOLDERS_FILES => Self::SharedFoldersFiles {
                folders: r.get_u32()?,
                files: r.get_u32()?,
            },
            code::GET_USER_STATS => Self::GetUserStats {
                username: r.get_string()?,
            },
            code::USER_SEARCH => Self::UserSearch {
                username: r.get_string()?,
                token: r.get_u32()?,
                query: r.get_string()?,
            },
            code::ROOM_LIST => Self::GetRoomList,
            code::HAVE_NO_PARENT => Self::HaveNoParent {
                no_parent: r.get_bool()?,
            },
            code::CHECK_PRIVILEGES => Self::CheckPrivileges,
            code::ACCEPT_CHILDREN => Self::AcceptChildren {
                accept: r.get_bool()?,
            },
            code::ROOM_SEARCH => Self::RoomSearch {
                room: r.get_string()?,
                token: r.get_u32()?,
                query: r.get_string()?,
            },
            code::SEND_UPLOAD_SPEED => Self::SendUploadSpeed {
                speed: r.get_u32()?,
            },
            code::BRANCH_LEVEL => Self::BranchLevel {
                level: r.get_u32()?,
            },
            code::BRANCH_ROOT => Self::BranchRoot {
                username: r.get_string()?,
            },
            code::CANT_CONNECT_TO_PEER => Self::CantConnectToPeer {
                token: r.get_u32()?,
                username: r.get_string()?,
            },
            other => Self::Unknown {
                code: other,
                payload: payload.to_vec(),
            },
        })
    }
}

impl Message for FromServer {
    const WIDTH: CodeWidth = CodeWidth::U32;

    fn code(&self) -> u32 {
        match self {
            Self::LoginOk { .. } | Self::LoginFailed { .. } => code::LOGIN,
            Self::PeerAddress { .. } => code::GET_PEER_ADDRESS,
            Self::WatchUserReply { .. } => code::WATCH_USER,
            Self::UserStatusUpdate { .. } => code::GET_USER_STATUS,
            Self::ChatroomMessage { .. } => code::SAY_CHATROOM,
            Self::RoomJoined { .. } => code::JOIN_ROOM,
            Self::RoomLeft { .. } => code::LEAVE_ROOM,
            Self::UserJoinedRoom { .. } => code::USER_JOINED_ROOM,
            Self::UserLeftRoom { .. } => code::USER_LEFT_ROOM,
            Self::ConnectToPeerRequest { .. } => code::CONNECT_TO_PEER,
            Self::PrivateMessage { .. } => code::MESSAGE_USER,
            Self::SearchRequest { .. } => code::FILE_SEARCH,
            Self::UserStatsReply { .. } => code::GET_USER_STATS,
            Self::Relogged => code::RELOGGED,
            Self::RoomList { .. } => code::ROOM_LIST,
            Self::AdminMessage { .. } => code::ADMIN_MESSAGE,
            Self::PrivilegedUsers { .. } => code::PRIVILEGED_USERS,
            Self::ParentMinSpeed { .. } => code::PARENT_MIN_SPEED,
            Self::ParentSpeedRatio { .. } => code::PARENT_SPEED_RATIO,
            Self::PrivilegesLeft { .. } => code::CHECK_PRIVILEGES,
            Self::Embedded { .. } => code::EMBEDDED_MESSAGE,
            Self::PossibleParents { .. } => code::POSSIBLE_PARENTS,
            Self::WishlistInterval { .. } => code::WISHLIST_INTERVAL,
            Self::ResetDistributed => code::RESET_DISTRIBUTED,
            Self::ExcludedSearchPhrases { .. } => code::EXCLUDED_SEARCH_PHRASES,
            Self::CantConnectToPeer { .. } => code::CANT_CONNECT_TO_PEER,
            Self::Unknown { code, .. } => *code,
        }
    }

    fn encode_payload(&self, w: &mut Writer) {
        match self {
            Self::LoginOk {
                motd,
                own_ip,
                password_hash,
                supporter,
            } => {
                w.put_bool(true);
                w.put_str(motd);
                put_ip(w, *own_ip);
                w.put_str(password_hash);
                w.put_bool(*supporter);
            }
            Self::LoginFailed { reason, detail } => {
                w.put_bool(false);
                w.put_str(reason);
                if let Some(detail) = detail {
                    w.put_str(detail);
                }
            }
            Self::PeerAddress {
                username,
                ip,
                port,
                obfuscation_type,
                obfuscated_port,
            } => {
                w.put_str(username);
                put_ip(w, *ip);
                w.put_u32(*port);
                w.put_u32(*obfuscation_type);
                w.put_u16(*obfuscated_port);
            }
            Self::WatchUserReply { username, stats } => {
                w.put_str(username);
                w.put_bool(stats.is_some());
                if let Some((status, stats)) = stats {
                    put_status(w, *status);
                    stats.encode(w);
                    if *status != UserStatus::Offline {
                        w.put_str("");
                    }
                }
            }
            Self::UserStatusUpdate {
                username,
                status,
                privileged,
            } => {
                w.put_str(username);
                put_status(w, *status);
                w.put_bool(*privileged);
            }
            Self::ChatroomMessage {
                room,
                username,
                message,
            } => {
                w.put_str(room);
                w.put_str(username);
                w.put_str(message);
            }
            Self::RoomJoined {
                room,
                users,
                owner,
                operators,
            } => encode_room_joined(w, room, users, owner.as_deref(), operators),
            Self::RoomLeft { room } => w.put_str(room),
            Self::UserJoinedRoom { room, user } => {
                w.put_str(room);
                w.put_str(&user.username);
                put_status(w, user.status);
                user.stats.encode(w);
                w.put_u32(0);
                w.put_str("");
            }
            Self::UserLeftRoom { room, username } => {
                w.put_str(room);
                w.put_str(username);
            }
            Self::ConnectToPeerRequest {
                username,
                kind,
                ip,
                port,
                token,
                privileged,
                obfuscation_type,
                obfuscated_port,
            } => {
                w.put_str(username);
                kind.encode(w);
                put_ip(w, *ip);
                w.put_u32(*port);
                w.put_u32(*token);
                w.put_bool(*privileged);
                w.put_u32(*obfuscation_type);
                w.put_u32(*obfuscated_port);
            }
            Self::PrivateMessage {
                id,
                timestamp,
                username,
                message,
                is_new,
            } => {
                w.put_u32(*id);
                w.put_u32(*timestamp);
                w.put_str(username);
                w.put_str(message);
                w.put_bool(*is_new);
            }
            Self::SearchRequest {
                username,
                token,
                query,
            } => {
                w.put_str(username);
                w.put_u32(*token);
                w.put_str(query);
            }
            Self::UserStatsReply { username, stats } => {
                w.put_str(username);
                stats.encode(w);
            }
            Self::Relogged | Self::ResetDistributed => {}
            Self::RoomList {
                public,
                owned_private,
                private,
                operated_private,
            } => {
                put_rooms_with_counts(w, public);
                put_rooms_with_counts(w, owned_private);
                put_rooms_with_counts(w, private);
                w.put_list(operated_private, |w, room| w.put_str(room));
            }
            Self::AdminMessage { message } => w.put_str(message),
            Self::PrivilegedUsers { usernames } => {
                w.put_list(usernames, |w, name| w.put_str(name));
            }
            Self::ParentMinSpeed { speed } => w.put_u32(*speed),
            Self::ParentSpeedRatio { ratio } => w.put_u32(*ratio),
            Self::PrivilegesLeft { seconds } | Self::WishlistInterval { seconds } => {
                w.put_u32(*seconds);
            }
            Self::Embedded { code, message } => {
                w.put_u8(*code);
                w.put_raw(message);
            }
            Self::PossibleParents { parents } => {
                w.put_list(parents, |w, (username, ip, port)| {
                    w.put_str(username);
                    put_ip(w, *ip);
                    w.put_u32(*port);
                });
            }
            Self::ExcludedSearchPhrases { phrases } => {
                w.put_list(phrases, |w, phrase| w.put_str(phrase));
            }
            Self::CantConnectToPeer { token } => w.put_u32(*token),
            Self::Unknown { payload, .. } => w.put_raw(payload),
        }
    }

    fn decode(code: u32, payload: &[u8]) -> Result<Self, DecodeError> {
        let r = &mut Reader::new(payload);
        Ok(match code {
            code::LOGIN => decode_login(r)?,
            code::GET_PEER_ADDRESS => Self::PeerAddress {
                username: r.get_string()?,
                ip: get_ip(r)?,
                port: r.get_u32()?,
                obfuscation_type: r.get_u32()?,
                obfuscated_port: r.get_u16()?,
            },
            code::WATCH_USER => {
                let username = r.get_string()?;
                let stats = if r.get_bool()? {
                    let status = UserStatus::decode(r)?;
                    let user_stats = UserStats::decode(r)?;
                    if status != UserStatus::Offline && !r.is_empty() {
                        let _country = r.get_string()?;
                    }
                    Some((status, user_stats))
                } else {
                    None
                };
                Self::WatchUserReply { username, stats }
            }
            code::GET_USER_STATUS => Self::UserStatusUpdate {
                username: r.get_string()?,
                status: UserStatus::decode(r)?,
                privileged: r.get_bool()?,
            },
            code::SAY_CHATROOM => Self::ChatroomMessage {
                room: r.get_string()?,
                username: r.get_string()?,
                message: r.get_string()?,
            },
            code::JOIN_ROOM => decode_room_joined(r)?,
            code::LEAVE_ROOM => Self::RoomLeft {
                room: r.get_string()?,
            },
            code::USER_JOINED_ROOM => {
                let room = r.get_string()?;
                let user = RoomUser {
                    username: r.get_string()?,
                    status: UserStatus::decode(r)?,
                    stats: UserStats::decode(r)?,
                };
                Self::UserJoinedRoom { room, user }
            }
            code::USER_LEFT_ROOM => Self::UserLeftRoom {
                room: r.get_string()?,
                username: r.get_string()?,
            },
            code::CONNECT_TO_PEER => Self::ConnectToPeerRequest {
                username: r.get_string()?,
                kind: ConnectionType::decode(r)?,
                ip: get_ip(r)?,
                port: r.get_u32()?,
                token: r.get_u32()?,
                privileged: r.get_bool()?,
                obfuscation_type: optional_u32(r)?,
                obfuscated_port: optional_u32(r)?,
            },
            code::MESSAGE_USER => Self::PrivateMessage {
                id: r.get_u32()?,
                timestamp: r.get_u32()?,
                username: r.get_string()?,
                message: r.get_string()?,
                is_new: r.get_bool()?,
            },
            code::FILE_SEARCH => Self::SearchRequest {
                username: r.get_string()?,
                token: r.get_u32()?,
                query: r.get_string()?,
            },
            code::GET_USER_STATS => Self::UserStatsReply {
                username: r.get_string()?,
                stats: UserStats::decode(r)?,
            },
            code::RELOGGED => Self::Relogged,
            code::ROOM_LIST => decode_room_list(r)?,
            code::ADMIN_MESSAGE => Self::AdminMessage {
                message: r.get_string()?,
            },
            code::PRIVILEGED_USERS => Self::PrivilegedUsers {
                usernames: r.get_list(Reader::get_string)?,
            },
            code::PARENT_MIN_SPEED => Self::ParentMinSpeed {
                speed: r.get_u32()?,
            },
            code::PARENT_SPEED_RATIO => Self::ParentSpeedRatio {
                ratio: r.get_u32()?,
            },
            code::CHECK_PRIVILEGES => Self::PrivilegesLeft {
                seconds: r.get_u32()?,
            },
            code::EMBEDDED_MESSAGE => Self::Embedded {
                code: r.get_u8()?,
                message: r.rest().to_vec(),
            },
            code::POSSIBLE_PARENTS => Self::PossibleParents {
                parents: r.get_list(|r| Ok((r.get_string()?, get_ip(r)?, r.get_u32()?)))?,
            },
            code::WISHLIST_INTERVAL => Self::WishlistInterval {
                seconds: r.get_u32()?,
            },
            code::RESET_DISTRIBUTED => Self::ResetDistributed,
            code::EXCLUDED_SEARCH_PHRASES => Self::ExcludedSearchPhrases {
                phrases: r.get_list(Reader::get_string)?,
            },
            code::CANT_CONNECT_TO_PEER => Self::CantConnectToPeer {
                token: r.get_u32()?,
            },
            other => Self::Unknown {
                code: other,
                payload: payload.to_vec(),
            },
        })
    }
}

fn optional_u32(r: &mut Reader) -> Result<u32, DecodeError> {
    if r.is_empty() { Ok(0) } else { r.get_u32() }
}

fn decode_login(r: &mut Reader) -> Result<FromServer, DecodeError> {
    if r.get_bool()? {
        Ok(FromServer::LoginOk {
            motd: r.get_string()?,
            own_ip: get_ip(r)?,
            password_hash: r.get_string()?,
            supporter: !r.is_empty() && r.get_bool()?,
        })
    } else {
        let reason = r.get_string()?;
        let detail = if reason == INVALID_USERNAME && !r.is_empty() {
            Some(r.get_string()?)
        } else {
            None
        };
        Ok(FromServer::LoginFailed { reason, detail })
    }
}

/// The server sends room members as parallel lists (names, statuses, stats,
/// slot flags, countries) rather than one list of records.
fn encode_room_joined(
    w: &mut Writer,
    room: &str,
    users: &[RoomUser],
    owner: Option<&str>,
    operators: &[String],
) {
    w.put_str(room);
    w.put_list(users, |w, user| w.put_str(&user.username));
    w.put_list(users, |w, user| put_status(w, user.status));
    w.put_list(users, |w, user| user.stats.encode(w));
    w.put_list(users, |w, _| w.put_u32(0));
    w.put_list(users, |w, _| w.put_str(""));
    if let Some(owner) = owner {
        w.put_str(owner);
        w.put_list(operators, |w, operator| w.put_str(operator));
    }
}

fn decode_room_joined(r: &mut Reader) -> Result<FromServer, DecodeError> {
    let room = r.get_string()?;
    let names = r.get_list(Reader::get_string)?;
    let statuses = r.get_list(UserStatus::decode)?;
    let stats = r.get_list(UserStats::decode)?;
    let _slots_full = r.get_list(Reader::get_u32)?;
    let _countries = r.get_list(Reader::get_string)?;
    if statuses.len() != names.len() || stats.len() != names.len() {
        return Err(DecodeError::InvalidValue {
            field: "room member list lengths",
            value: u32::try_from(names.len()).unwrap_or(u32::MAX),
        });
    }
    let users = names
        .into_iter()
        .zip(statuses)
        .zip(stats)
        .map(|((username, status), stats)| RoomUser {
            username,
            status,
            stats,
        })
        .collect();
    let (owner, operators) = if r.is_empty() {
        (None, Vec::new())
    } else {
        (Some(r.get_string()?), r.get_list(Reader::get_string)?)
    };
    Ok(FromServer::RoomJoined {
        room,
        users,
        owner,
        operators,
    })
}

fn put_rooms_with_counts(w: &mut Writer, rooms: &[(String, u32)]) {
    w.put_list(rooms, |w, (name, _)| w.put_str(name));
    w.put_list(rooms, |w, (_, count)| w.put_u32(*count));
}

fn get_rooms_with_counts(r: &mut Reader) -> Result<Vec<(String, u32)>, DecodeError> {
    let names = r.get_list(Reader::get_string)?;
    let counts = r.get_list(Reader::get_u32)?;
    Ok(names.into_iter().zip(counts).collect())
}

/// Older servers stop after the public rooms, so the private sections are
/// read only when bytes remain.
fn decode_room_list(r: &mut Reader) -> Result<FromServer, DecodeError> {
    let public = get_rooms_with_counts(r)?;
    let mut sections = [Vec::new(), Vec::new()];
    for section in &mut sections {
        if !r.is_empty() {
            *section = get_rooms_with_counts(r)?;
        }
    }
    let [owned_private, private] = sections;
    let operated_private = if r.is_empty() {
        Vec::new()
    } else {
        r.get_list(Reader::get_string)?
    };
    Ok(FromServer::RoomList {
        public,
        owned_private,
        private,
        operated_private,
    })
}
