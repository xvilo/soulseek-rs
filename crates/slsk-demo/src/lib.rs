//! A pretend engine on its own thread that answers commands with made-up but
//! realistic events, so a front-end can be tried without a network: the
//! desktop app's `--demo` and Seek Remote's "Try the demo". Nothing is
//! written to disk and no password is stored.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use slsk_model::api::{
    ChatLine, Command, ConnectionState, Direction, Event, PortCheck, PortStatus, RemoteFile,
    RoomMember, RoomSummary, SearchResult, Transfer, TransferId, TransferState, UserInfo,
};
use slsk_model::client::{Client, EventReceiver};
use slsk_model::settings::{Settings, Users};
use slsk_model::types::{FileAttributes, FileEntry, SharedFolder, UserStats, UserStatus};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

pub const DEMO_USERNAME: &str = "seek-demo";

const PEERS: [&str; 8] = [
    "aurora_borealis",
    "vinyl_junkie",
    "deep.crate",
    "nightowl",
    "lofi larry",
    "bassline",
    "m.ketola",
    "sunday_records",
];

const TICK: Duration = Duration::from_millis(250);

/// # Panics
/// If the OS refuses to start a thread.
#[must_use]
pub fn start() -> (Client, EventReceiver) {
    let detached = Client::detached();
    let events = detached.events;
    let commands = detached.commands;
    std::thread::Builder::new()
        .name("seek-demo".into())
        .spawn(move || DemoEngine::new(events).run(commands))
        .expect("failed to start the demo thread");
    (detached.client, detached.event_receiver)
}

/// A small deterministic number from text, so the same query always gives
/// the same pretend results.
fn pick(seed: &str, modulo: usize) -> usize {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    usize::try_from(hash % modulo as u64).unwrap_or(0)
}

fn title_case(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const TRACK_NAMES: [&str; 10] = [
    "Intro",
    "Night Drive",
    "Polaroid",
    "Low Tide",
    "Signals",
    "Glass Harbour",
    "Afterglow",
    "Paper Moons",
    "Weightless",
    "Outro",
];

fn album_files(folder: &str, lossless: bool, seed: &str) -> Vec<RemoteFile> {
    let count = 4 + pick(seed, 6);
    (0..count)
        .map(|index| {
            let track = TRACK_NAMES[(index + pick(seed, 10)) % TRACK_NAMES.len()];
            let duration = 150 + u32::try_from(pick(&format!("{seed}{index}"), 240)).unwrap_or(0);
            let (extension, attributes, size) = if lossless {
                let attributes = FileAttributes {
                    duration_secs: Some(duration),
                    sample_rate: Some(if pick(seed, 3) == 0 { 96_000 } else { 44_100 }),
                    bit_depth: Some(if pick(seed, 2) == 0 { 24 } else { 16 }),
                    ..FileAttributes::default()
                };
                ("flac", attributes, u64::from(duration) * 110_000)
            } else {
                let bitrate = [192, 256, 320][pick(seed, 3)];
                let attributes = FileAttributes {
                    bitrate: Some(bitrate),
                    duration_secs: Some(duration),
                    vbr: Some(bitrate == 256),
                    ..FileAttributes::default()
                };
                (
                    "mp3",
                    attributes,
                    u64::from(duration) * u64::from(bitrate) * 125,
                )
            };
            RemoteFile {
                path: format!("{folder}\\{:02} - {track}.{extension}", index + 1),
                size,
                attributes,
            }
        })
        .collect()
}

/// Pretend answers to a search: a few users, each with an album or two
/// named after the query.
#[must_use]
pub fn fake_results(query: &str) -> Vec<SearchResult> {
    let artist = title_case(query.trim());
    let mut results = Vec::new();
    for (index, user) in PEERS.iter().enumerate() {
        let seed = format!("{query}{user}");
        if pick(&seed, 4) == 0 {
            continue;
        }
        let albums = 1 + pick(&seed, 2);
        for album in 0..albums {
            let year = 1994 + pick(&format!("{seed}{album}"), 30);
            let lossless = (index + album) % 2 == 0;
            let folder = format!(
                "@@music\\{artist}\\{artist} - Album {} ({year}){}",
                album + 1,
                if lossless { " [FLAC]" } else { "" }
            );
            for file in album_files(&folder, lossless, &format!("{seed}{album}")) {
                results.push(SearchResult {
                    username: (*user).to_owned(),
                    file,
                    slot_free: pick(&seed, 3) != 0,
                    avg_speed: 200_000 + u32::try_from(pick(&seed, 4_000_000)).unwrap_or(0),
                    queue_length: u32::try_from(pick(&seed, 12)).unwrap_or(0),
                });
            }
        }
    }
    results
}

fn fake_shares(username: &str) -> Vec<SharedFolder> {
    let artists = [
        "Boards of Canada",
        "Bonobo",
        "Floating Points",
        "Khruangbin",
        "Nujabes",
    ];
    let mut folders = Vec::new();
    for (index, artist) in artists.iter().enumerate() {
        if pick(&format!("{username}{artist}"), 3) == 0 {
            continue;
        }
        for album in 0..=pick(&format!("{artist}{username}"), 3) {
            let folder = format!(
                "Music\\{artist}\\Album {} ({})",
                album + 1,
                2001 + index * 3 + album
            );
            let lossless = album % 2 == 0;
            let files = album_files(&folder, lossless, &folder)
                .into_iter()
                .map(|file| FileEntry {
                    name: file.file_name().to_owned(),
                    size: file.size,
                    attributes: file.attributes,
                })
                .collect();
            folders.push(SharedFolder {
                path: folder,
                files,
            });
        }
    }
    folders.push(SharedFolder {
        path: "Mixes\\Late Night".into(),
        files: Vec::new(),
    });
    folders
}

fn line(username: &str, text: &str, incoming: bool, minutes_ago: u64) -> ChatLine {
    ChatLine {
        username: username.to_owned(),
        text: text.to_owned(),
        time: SystemTime::now() - Duration::from_secs(minutes_ago * 60),
        incoming,
    }
}

fn member(username: &str) -> RoomMember {
    RoomMember {
        username: username.to_owned(),
        status: if pick(username, 4) == 0 {
            UserStatus::Away
        } else {
            UserStatus::Online
        },
        stats: UserStats {
            avg_speed: 500_000,
            files: 4000 + u32::try_from(pick(username, 30_000)).unwrap_or(0),
            dirs: 300,
            ..UserStats::default()
        },
    }
}

fn profile(username: &str) -> UserInfo {
    UserInfo {
        description: "Mostly ambient, dub and downtempo. Rips are my own, logs included.\nPlease queue whole albums.".into(),
        picture: (pick(username, 3) > 0).then(|| picture(username)),
        upload_slots: 2 + u32::try_from(pick(username, 6)).unwrap_or(0),
        queue_size: u32::try_from(pick(username, 40)).unwrap_or(0),
        slots_free: pick(username, 2) == 0,
    }
}

/// A gradient in a colour of their own, as a bitmap.
fn picture(username: &str) -> Vec<u8> {
    const SIDE: u32 = 64;
    const HEADER: u32 = 54;
    let size = HEADER + SIDE * SIDE * 3;
    let mut bytes = b"BM".to_vec();
    for field in [
        size,
        0,
        HEADER,
        40,
        SIDE,
        SIDE,
        1 | (24 << 16),
        0,
        0,
        0,
        0,
        0,
        0,
    ] {
        bytes.extend(field.to_le_bytes());
    }
    let tint = u8::try_from(pick(username, 200)).unwrap_or(0);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let light = u8::try_from((x + y) * 2).unwrap_or(u8::MAX);
            bytes.extend([255 - tint, light, tint]);
        }
    }
    bytes
}

struct DemoEngine {
    events: UnboundedSender<Event>,
    settings: Settings,
    username: String,
    transfers: BTreeMap<TransferId, Transfer>,
    next_transfer: u64,
    scheduled: Vec<(Instant, Event)>,
    ticks: u64,
}

impl DemoEngine {
    fn new(events: UnboundedSender<Event>) -> Self {
        let mut settings = Settings::default();
        settings.account.username = DEMO_USERNAME.into();
        settings.downloads.folder = PathBuf::from("/tmp/seek-demo/downloads");
        settings.users.buddies = vec!["vinyl_junkie".into(), "nightowl".into(), "m.ketola".into()];
        settings.users.ignored = vec!["spam_bot_3000".into()];
        settings.shares.folders = vec![PathBuf::from("/Users/demo/Music")];
        Self {
            events,
            settings,
            username: DEMO_USERNAME.into(),
            transfers: BTreeMap::new(),
            next_transfer: 1,
            scheduled: Vec::new(),
            ticks: 0,
        }
    }

    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn later(&mut self, delay: Duration, event: Event) {
        self.scheduled.push((Instant::now() + delay, event));
    }

    fn run(mut self, mut commands: UnboundedReceiver<Command>) {
        self.send(Event::SettingsChanged(Box::new(self.settings.clone())));
        self.send(Event::Port(PortStatus::Mapped {
            external_port: 2234,
        }));
        self.send(port_open());
        self.send(Event::SharesScanned {
            folders: 214,
            files: 3187,
        });
        // The demo logs in by itself so the main layout shows straight away.
        self.handle(Command::Connect {
            username: DEMO_USERNAME.into(),
            password: String::new(),
        });
        loop {
            loop {
                match commands.try_recv() {
                    Ok(Command::Shutdown)
                    | Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return,
                    Ok(command) => self.handle(command),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                }
            }
            self.deliver_due();
            self.tick();
            std::thread::sleep(TICK);
        }
    }

    fn deliver_due(&mut self) {
        let now = Instant::now();
        let (due, waiting): (Vec<_>, Vec<_>) =
            self.scheduled.drain(..).partition(|(at, _)| *at <= now);
        self.scheduled = waiting;
        for (_, event) in due {
            self.send(event);
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Connect { username, .. } => self.connect(username),
            Command::Disconnect => self.send(Event::Connection(ConnectionState::Disconnected {
                reason: None,
            })),
            Command::Search { id, query } => {
                let results = fake_results(&query);
                let mut delay = Duration::from_millis(300);
                for batch in results.chunks(12) {
                    self.later(
                        delay,
                        Event::SearchResults {
                            id,
                            results: batch.to_vec(),
                        },
                    );
                    delay += Duration::from_millis(400);
                }
            }
            Command::Download { username, file } | Command::DownloadInto { username, file, .. } => {
                self.add_transfer(&username, file, Direction::Download);
            }
            Command::DownloadFolder { username, folder } => {
                for file in album_files(&folder, folder.contains("FLAC"), &folder) {
                    self.add_transfer(&username, file, Direction::Download);
                }
            }
            Command::PauseTransfer(id) => self.set_state(id, TransferState::Paused),
            Command::ResumeTransfer(id) | Command::RetryTransfer(id) => {
                self.set_state(id, TransferState::Queued { place: Some(1) });
            }
            Command::RemoveTransfer(id) => {
                self.transfers.remove(&id);
                self.send(Event::TransferRemoved(id));
            }
            Command::ClearFinishedTransfers => {
                let finished: Vec<TransferId> = self
                    .transfers
                    .values()
                    .filter(|t| t.state.is_finished())
                    .map(|t| t.id)
                    .collect();
                for id in finished {
                    self.transfers.remove(&id);
                    self.send(Event::TransferRemoved(id));
                }
            }
            Command::BrowseUser(username) => {
                let folders = fake_shares(&username);
                self.later(
                    Duration::from_millis(600),
                    Event::BrowseResult { username, folders },
                );
            }
            Command::GetUserInfo(username) => {
                let event = if username == "deep.crate" {
                    Event::UserInfoFailed {
                        username,
                        reason: "They didn't answer in time.".into(),
                    }
                } else {
                    Event::UserInfo {
                        info: profile(&username),
                        username,
                    }
                };
                self.later(Duration::from_millis(1200), event);
            }
            Command::SendPrivateMessage { username, text } => {
                let own = self.username.clone();
                self.send(Event::PrivateMessage {
                    username: username.clone(),
                    line: line(&own, &text, false, 0),
                });
                self.later(
                    Duration::from_secs(2),
                    Event::PrivateMessage {
                        username: username.clone(),
                        line: line(&username, "haha nice, I'll check it out", true, 0),
                    },
                );
            }
            Command::RefreshRoomList => self.send(Event::RoomList(room_list())),
            Command::JoinRoom(room) => self.join_room(&room),
            Command::LeaveRoom(room) => self.send(Event::RoomLeft(room)),
            Command::SayInRoom { room, text } => {
                let own = self.username.clone();
                self.send(Event::RoomMessage {
                    room,
                    line: line(&own, &text, false, 0),
                });
            }
            Command::AddBuddy(user) => {
                self.edit_users(|users| push_unique(&mut users.buddies, user));
            }
            Command::RemoveBuddy(user) => {
                self.edit_users(|users| users.buddies.retain(|u| *u != user));
            }
            Command::BanUser(user) => self.edit_users(|users| push_unique(&mut users.banned, user)),
            Command::UnbanUser(user) => {
                self.edit_users(|users| users.banned.retain(|u| *u != user));
            }
            Command::IgnoreUser(user) => {
                self.edit_users(|users| push_unique(&mut users.ignored, user));
            }
            Command::UnignoreUser(user) => {
                self.edit_users(|users| users.ignored.retain(|u| *u != user));
            }
            Command::RescanShares => self.later(
                Duration::from_secs(1),
                Event::SharesScanned {
                    folders: 215,
                    files: 3201,
                },
            ),
            Command::CheckPort => {
                self.send(Event::PortCheck(Some(PortCheck::Checking)));
                self.later(Duration::from_secs(1), port_open());
            }
            Command::UpdateSettings(settings) => {
                self.settings = *settings;
                self.send(Event::SettingsChanged(Box::new(self.settings.clone())));
            }
            Command::SetAway(_)
            | Command::CancelSearch(_)
            | Command::WatchUser(_)
            | Command::Shutdown => {}
        }
    }

    fn connect(&mut self, username: String) {
        self.username.clone_from(&username);
        self.send(Event::Connection(ConnectionState::Connecting));
        let motd = "Welcome to the demo. Nothing here touches the real network.".to_owned();
        self.later(
            Duration::from_millis(900),
            Event::Connection(ConnectionState::LoggedIn { username, motd }),
        );
        self.later(Duration::from_millis(1000), Event::RoomList(room_list()));
        self.join_room("indieheads");
        self.join_room("electronic");
        for buddy in self.settings.users.buddies.clone() {
            let status = if buddy == "nightowl" {
                UserStatus::Away
            } else {
                UserStatus::Online
            };
            self.later(
                Duration::from_millis(1100),
                Event::UserStatus {
                    username: buddy,
                    status,
                    privileged: false,
                },
            );
        }
        let chats = [
            (
                "vinyl_junkie",
                "hey! saw you have the full Boards of Canada discography?",
                42,
            ),
            ("vinyl_junkie", "mind if I queue a few albums?", 41),
            (
                "m.ketola",
                "thanks for the upload, the FLACs are perfect",
                7,
            ),
        ];
        for (user, text, minutes) in chats {
            self.later(
                Duration::from_millis(1200),
                Event::PrivateMessage {
                    username: user.into(),
                    line: line(user, text, true, minutes),
                },
            );
        }
        self.seed_transfers();
    }

    fn join_room(&mut self, room: &str) {
        let members: Vec<RoomMember> = PEERS.iter().map(|user| member(user)).collect();
        self.later(
            Duration::from_millis(1000),
            Event::RoomJoined {
                room: room.to_owned(),
                members,
            },
        );
        let backlog = [
            (
                "aurora_borealis",
                "anyone got the new Floating Points in 24 bit?",
                30,
            ),
            (
                "aurora_borealis",
                "the vinyl rip floating around is clipped",
                29,
            ),
            (
                "deep.crate",
                "check vinyl_junkie, they usually have hi-res stuff",
                27,
            ),
            ("lofi larry", "good morning room ☕", 12),
            (
                "bassline",
                "morning! anyone up for a listening session later?",
                11,
            ),
            ("bassline", "thinking ambient / downtempo", 11),
            ("lofi larry", "/me puts the kettle on", 10),
            // As SoulSync packs them: a reply, a reaction and a poll.
            (
                "nightowl",
                "!SS1!eNoNy0EKgCAQRuGrDP9aiLbeRmuooRwjtQLx7s3yffA6HvjZocJjyU0rJSZRONzwHc04hlJOUTb7LOsueohuFFIUtmGiNb9aOV0ZY/zuFRo8",
                9,
            ),
            (
                "aurora_borealis",
                "!SS1!eNqrVipTsjLUUSpRslJS0lEqSlWyqlbKBnKSEouLczLzUmsMDI2ME5OSU4CyQEmlD/P7livV1gIAuvkRWg==",
                8,
            ),
            (
                "nightowl",
                "!SS1!eNqrVipTsjLUUSpRslJS0lEqULKqVsoGsgvyc3L08lLLgWKFQG54RmZyhkJiTlJprkJaZlFxib1SbS0A8kwR+A==",
                8,
            ),
        ];
        for (user, text, minutes) in backlog {
            self.later(
                Duration::from_millis(1050),
                Event::RoomMessage {
                    room: room.to_owned(),
                    line: line(user, text, true, minutes),
                },
            );
        }
    }

    fn seed_transfers(&mut self) {
        let flac = |bit_depth, sample_rate| FileAttributes {
            bit_depth: Some(bit_depth),
            sample_rate: Some(sample_rate),
            ..FileAttributes::default()
        };
        let mp3 = |bitrate, vbr| FileAttributes {
            bitrate: Some(bitrate),
            vbr: Some(vbr),
            ..FileAttributes::default()
        };
        let examples = [
            (
                "vinyl_junkie",
                "Music\\Bonobo\\Migration (2017)\\01 - Migration.flac",
                flac(16, 44_100),
                TransferState::InProgress {
                    bytes_per_sec: 1_400_000,
                },
            ),
            (
                "vinyl_junkie",
                "Music\\Bonobo\\Migration (2017)\\02 - Break Apart.flac",
                flac(16, 44_100),
                TransferState::Queued { place: Some(2) },
            ),
            (
                "deep.crate",
                "Shared\\Nujabes\\Modal Soul\\03 - Feather.mp3",
                mp3(320, false),
                TransferState::Completed,
            ),
            (
                "bassline",
                "Music\\Khruangbin\\Mordechai\\05 - Time.mp3",
                mp3(245, true),
                TransferState::Failed {
                    reason: "User went offline".into(),
                },
            ),
            (
                "nightowl",
                "Music\\Floating Points\\Crush\\04 - Bias.flac",
                flac(24, 96_000),
                TransferState::Paused,
            ),
        ];
        for (user, path, attributes, state) in examples {
            let id = self.add_transfer(
                user,
                RemoteFile {
                    path: path.into(),
                    size: 38_000_000,
                    attributes,
                },
                Direction::Download,
            );
            if let Some(transfer) = self.transfers.get_mut(&id) {
                transfer.bytes_done = match state {
                    TransferState::Completed => 38_000_000,
                    TransferState::Queued { .. } => 0,
                    _ => 12_500_000,
                };
                transfer.state = state;
                let update = Event::TransferUpdated(transfer.clone());
                self.send(update);
            }
        }
        let upload = self.add_transfer(
            "lofi larry",
            RemoteFile {
                path: "Music\\Boards of Canada\\Geogaddi\\07 - Julie and Candy.flac".into(),
                size: 41_000_000,
                attributes: flac(16, 44_100),
            },
            Direction::Upload,
        );
        self.set_state(
            upload,
            TransferState::InProgress {
                bytes_per_sec: 650_000,
            },
        );
    }

    fn add_transfer(
        &mut self,
        username: &str,
        file: RemoteFile,
        direction: Direction,
    ) -> TransferId {
        let id = TransferId(self.next_transfer);
        self.next_transfer += 1;
        let local_path = self.settings.downloads.folder.join(file.file_name());
        let transfer = Transfer {
            id,
            direction,
            username: username.to_owned(),
            file,
            local_path,
            bytes_done: 0,
            state: TransferState::Queued { place: Some(3) },
        };
        self.send(Event::TransferUpdated(transfer.clone()));
        self.transfers.insert(id, transfer);
        id
    }

    fn set_state(&mut self, id: TransferId, state: TransferState) {
        if let Some(transfer) = self.transfers.get_mut(&id) {
            transfer.state = state;
            let update = Event::TransferUpdated(transfer.clone());
            self.send(update);
        }
    }

    /// Moves every transfer along: queued ones start after a while, running
    /// ones gain bytes until they finish.
    fn tick(&mut self) {
        self.ticks += 1;
        let ticks_per_sec = 4;
        let mut updates = Vec::new();
        for transfer in self.transfers.values_mut() {
            match transfer.state {
                TransferState::Queued { .. } if self.ticks % 8 == transfer.id.0 % 8 => {
                    transfer.state = TransferState::InProgress {
                        bytes_per_sec: 400_000 + transfer.id.0 * 150_000,
                    };
                }
                TransferState::InProgress { bytes_per_sec } => {
                    transfer.bytes_done = (transfer.bytes_done + bytes_per_sec / ticks_per_sec)
                        .min(transfer.file.size);
                    if transfer.bytes_done == transfer.file.size {
                        transfer.state = TransferState::Completed;
                    }
                }
                _ => continue,
            }
            updates.push(Event::TransferUpdated(transfer.clone()));
        }
        for update in updates {
            self.send(update);
        }
        if self.ticks.is_multiple_of(40) {
            let user = PEERS[pick(&self.ticks.to_string(), PEERS.len())];
            let chatter = [
                "nice",
                "anyone tried the new Seek client?",
                "brb",
                "that track is a classic",
                "queueing now, thanks!",
            ];
            let text = chatter[pick(&format!("{}x", self.ticks), chatter.len())];
            self.send(Event::RoomMessage {
                room: "indieheads".into(),
                line: line(user, text, true, 0),
            });
        }
    }

    fn edit_users(&mut self, edit: impl FnOnce(&mut Users)) {
        edit(&mut self.settings.users);
        self.send(Event::SettingsChanged(Box::new(self.settings.clone())));
    }
}

fn push_unique(list: &mut Vec<String>, user: String) {
    if !list.contains(&user) {
        list.push(user);
    }
}

fn room_list() -> Vec<RoomSummary> {
    [
        ("indieheads", 412),
        ("electronic", 388),
        ("jazz", 157),
        ("hip-hop", 642),
        ("ambient", 96),
        ("classical", 74),
        ("metal", 233),
        ("nicotine", 51),
        ("vinyl rips", 129),
    ]
    .into_iter()
    .map(|(name, user_count)| RoomSummary {
        name: name.into(),
        user_count,
        private: false,
    })
    .collect()
}

fn port_open() -> Event {
    Event::PortCheck(Some(PortCheck::Open {
        port: 2234,
        checked_at: SystemTime::now(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_results_are_stable_and_named_after_the_query() {
        let results = fake_results("boards of canada");
        assert!(results.len() > 10, "{}", results.len());
        assert!(
            results
                .iter()
                .all(|r| r.file.path.contains("Boards Of Canada"))
        );
        assert_eq!(results, fake_results("boards of canada"));
    }

    #[test]
    fn fake_shares_give_every_user_a_tree() {
        for user in PEERS {
            assert!(fake_shares(user).len() > 1, "{user}");
        }
    }
}
