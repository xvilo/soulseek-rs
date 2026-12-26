//! `/metrics`: counts for Prometheus, or an OpenTelemetry collector's
//! Prometheus receiver, to read. It has its own address and no token, as
//! those expect, so it tells nothing about who or what: no usernames, file
//! names or messages. Room names are the exception.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use slsk_core::api::{ChatLine, ConnectionState, Direction, Event, PortCheck, TransferState};
use slsk_core::state::AppState;
use slsk_core::stats::EngineStats;
use tokio::net::TcpListener;

use crate::hub::Hub;

const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Who asked for a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Someone using the web UI or an app.
    App,
    #[cfg_attr(not(feature = "postgres"), allow(dead_code))]
    Mcp,
    Lidarr,
}

impl Source {
    const ALL: [Self; 3] = [Self::App, Self::Mcp, Self::Lidarr];

    fn label(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Mcp => "mcp",
            Self::Lidarr => "lidarr",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FrontEnd {
    Web,
    App,
}

impl FrontEnd {
    const ALL: [Self; 2] = [Self::Web, Self::App];

    fn label(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::App => "app",
        }
    }
}

const DIRECTIONS: [Direction; 2] = [Direction::Download, Direction::Upload];
const STATES: [&str; 6] = [
    "queued",
    "connecting",
    "active",
    "paused",
    "completed",
    "failed",
];

fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Download => "download",
        Direction::Upload => "upload",
    }
}

fn state_label(state: &TransferState) -> &'static str {
    match state {
        TransferState::Queued { .. } => "queued",
        TransferState::Connecting => "connecting",
        TransferState::InProgress { .. } => "active",
        TransferState::Paused => "paused",
        TransferState::Completed => "completed",
        TransferState::Failed { .. } => "failed",
    }
}

fn message_label(incoming: bool) -> &'static str {
    if incoming { "received" } else { "sent" }
}

/// Counts since `seekd` started.
#[derive(Debug, Default)]
struct Counts {
    logins: u64,
    connections_lost: u64,
    /// By direction and whether it completed.
    transfers: BTreeMap<(&'static str, bool), u64>,
    /// By room and whether someone else said it.
    room_messages: BTreeMap<(String, bool), u64>,
    private_messages: BTreeMap<bool, u64>,
    searches: BTreeMap<Source, u64>,
    search_results: u64,
    /// By whether we showed our shares.
    browsed: BTreeMap<bool, u64>,
    /// By tool and whether it worked.
    mcp_calls: BTreeMap<(String, bool), u64>,
    front_ends: BTreeMap<FrontEnd, u64>,
}

#[derive(Debug)]
pub struct Metrics {
    started: SystemTime,
    counts: Mutex<Counts>,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            started: SystemTime::now(),
            counts: Mutex::default(),
        }
    }
}

/// A front-end counted as attached until this is dropped.
pub struct Attached {
    hub: Arc<Hub>,
    kind: FrontEnd,
}

impl Attached {
    pub fn new(hub: &Arc<Hub>, kind: FrontEnd) -> Self {
        hub.metrics()
            .change(|counts| *counts.front_ends.entry(kind).or_default() += 1);
        Self {
            hub: Arc::clone(hub),
            kind,
        }
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        self.hub.metrics().change(|counts| {
            if let Some(attached) = counts.front_ends.get_mut(&self.kind) {
                *attached = attached.saturating_sub(1);
            }
        });
    }
}

impl Metrics {
    fn change(&self, change: impl FnOnce(&mut Counts)) {
        change(&mut self.counts.lock().unwrap_or_else(PoisonError::into_inner));
    }

    pub fn searched(&self, source: Source) {
        self.change(|counts| *counts.searches.entry(source).or_default() += 1);
    }

    #[cfg_attr(not(feature = "postgres"), allow(dead_code))]
    pub fn mcp_called(&self, tool: &str, worked: bool) {
        self.change(|counts| {
            *counts
                .mcp_calls
                .entry((tool.to_owned(), worked))
                .or_default() += 1;
        });
    }

    /// Counts what `event` changes about `before`, the state without it.
    pub fn observe(&self, before: &AppState, event: &Event) {
        match event {
            Event::Connection(state) => {
                let was_logged_in = matches!(before.connection, ConnectionState::LoggedIn { .. });
                match state {
                    ConnectionState::LoggedIn { .. } if !was_logged_in => {
                        self.change(|counts| counts.logins += 1);
                    }
                    ConnectionState::Reconnecting { .. } if was_logged_in => {
                        self.change(|counts| counts.connections_lost += 1);
                    }
                    _ => {}
                }
            }
            // The list seekd loads at start holds finished ones too, which
            // aren't new.
            Event::TransferUpdated(transfer)
                if transfer.state.is_finished()
                    && before
                        .transfers
                        .get(&transfer.id)
                        .is_some_and(|known| !known.state.is_finished()) =>
            {
                let completed = matches!(transfer.state, TransferState::Completed);
                let key = (direction_label(transfer.direction), completed);
                self.change(|counts| *counts.transfers.entry(key).or_default() += 1);
            }
            Event::RoomMessage { room, line } if ChatLine::is_shown(line) => {
                let key = (room.clone(), line.incoming);
                self.change(|counts| *counts.room_messages.entry(key).or_default() += 1);
            }
            Event::PrivateMessage { line, .. } if ChatLine::is_shown(line) => {
                self.change(|counts| {
                    *counts.private_messages.entry(line.incoming).or_default() += 1;
                });
            }
            Event::SearchResults { results, .. } => {
                self.change(|counts| counts.search_results += results.len() as u64);
            }
            Event::SharesBrowsed { allowed, .. } => {
                self.change(|counts| *counts.browsed.entry(*allowed).or_default() += 1);
            }
            _ => {}
        }
    }

    /// Series that can be known beforehand are there from the start, at 0:
    /// one that shows up at 1 looks as if nothing had been counted.
    fn write(&self, page: &mut Page, state: &AppState) {
        let counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        let of = |count: Option<&u64>| count.copied().unwrap_or_default();

        page.gauge(
            "process_start_time_seconds",
            "When seekd started, in seconds since 1970.",
        );
        let started = self.started.duration_since(UNIX_EPOCH).unwrap_or_default();
        page.value(&[], started.as_secs());

        page.counter("seek_logins_total", "Logins to the Soulseek server.");
        page.value(&[], counts.logins);
        page.counter(
            "seek_connections_lost_total",
            "Times the connection to the Soulseek server was lost.",
        );
        page.value(&[], counts.connections_lost);

        page.counter(
            "seek_transfers_finished_total",
            "Transfers that completed or failed.",
        );
        for direction in DIRECTIONS.map(direction_label) {
            for (completed, result) in [(true, "completed"), (false, "failed")] {
                page.value(
                    &[("direction", direction), ("result", result)],
                    of(counts.transfers.get(&(direction, completed))),
                );
            }
        }

        page.counter("seek_room_messages_total", "Messages in chat rooms.");
        let mut rooms: Vec<&String> = state.rooms.keys().collect();
        rooms.extend(counts.room_messages.keys().map(|(room, _)| room));
        rooms.sort_unstable();
        rooms.dedup();
        for room in rooms {
            for incoming in [true, false] {
                page.value(
                    &[("room", room), ("direction", message_label(incoming))],
                    of(counts.room_messages.get(&(room.clone(), incoming))),
                );
            }
        }
        page.counter("seek_private_messages_total", "Private messages.");
        for incoming in [true, false] {
            page.value(
                &[("direction", message_label(incoming))],
                of(counts.private_messages.get(&incoming)),
            );
        }

        page.counter("seek_searches_total", "Searches seekd sent, by who asked.");
        for source in Source::ALL {
            page.value(
                &[("source", source.label())],
                of(counts.searches.get(&source)),
            );
        }
        page.counter(
            "seek_search_results_total",
            "Files other users answered seekd's searches with.",
        );
        page.value(&[], counts.search_results);

        page.counter(
            "seek_shares_browsed_total",
            "Times someone browsed the shares, at most once a minute for each user.",
        );
        for (allowed, label) in [(true, "true"), (false, "false")] {
            page.value(&[("allowed", label)], of(counts.browsed.get(&allowed)));
        }

        page.gauge("seek_front_ends", "Web UI tabs and apps attached now.");
        for kind in FrontEnd::ALL {
            page.value(&[("kind", kind.label())], of(counts.front_ends.get(&kind)));
        }

        page.counter("seek_mcp_calls_total", "Tools AI agents used over MCP.");
        for ((tool, worked), count) in &counts.mcp_calls {
            let result = if *worked { "ok" } else { "error" };
            page.value(&[("tool", tool), ("result", result)], *count);
        }
    }
}

fn write_state(page: &mut Page, state: &AppState) {
    page.gauge(
        "seek_logged_in",
        "1 while logged in to the Soulseek server.",
    );
    page.value(
        &[],
        u64::from(matches!(state.connection, ConnectionState::LoggedIn { .. })),
    );

    page.gauge(
        "seek_port_open",
        "1 when the last check from the internet reached the listening port, 0 when it didn't.",
    );
    match state.port_check {
        Some(PortCheck::Open { .. }) => page.value(&[], 1),
        Some(PortCheck::Closed { .. }) => page.value(&[], 0),
        _ => {}
    }

    page.gauge("seek_transfers", "Transfers in the list, by state.");
    let mut transfers: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    let mut remaining: BTreeMap<&str, u64> = BTreeMap::new();
    for transfer in state.transfers.values() {
        let direction = direction_label(transfer.direction);
        *transfers
            .entry((direction, state_label(&transfer.state)))
            .or_default() += 1;
        if !transfer.state.is_finished() {
            *remaining.entry(direction).or_default() +=
                transfer.file.size.saturating_sub(transfer.bytes_done);
        }
    }
    for direction in DIRECTIONS.map(direction_label) {
        for label in STATES {
            page.value(
                &[("direction", direction), ("state", label)],
                transfers.get(&(direction, label)).copied().unwrap_or(0),
            );
        }
    }
    page.gauge(
        "seek_transfer_remaining_bytes",
        "What unfinished transfers have left to move.",
    );
    for direction in DIRECTIONS.map(direction_label) {
        page.value(
            &[("direction", direction)],
            remaining.get(direction).copied().unwrap_or(0),
        );
    }

    page.gauge("seek_room_members", "Users in each room seekd is in.");
    for (name, room) in &state.rooms {
        page.value(&[("room", name)], room.members.len() as u64);
    }

    if let Some((folders, files)) = state.shared {
        page.gauge("seek_shared_folders", "Folders shared.");
        page.value(&[], folders.into());
        page.gauge("seek_shared_files", "Files shared.");
        page.value(&[], files.into());
    }
}

fn write_engine(page: &mut Page, stats: &EngineStats) {
    page.counter(
        "seek_transferred_bytes_total",
        "Bytes of files moved, without the part a resumed transfer already had.",
    );
    page.value(&[("direction", "download")], stats.downloaded.get());
    page.value(&[("direction", "upload")], stats.uploaded.get());

    page.gauge(
        "seek_peer_connections",
        "Connections open to other users, without file transfers. A parent passes on searches.",
    );
    page.value(&[("kind", "peer")], stats.open_peers.get());
    page.value(&[("kind", "parent")], stats.open_parents.get());

    page.counter(
        "seek_peer_connections_opened_total",
        "Connections made with other users, by how: they came to us, we went straight to them, or either side asked the other through the server.",
    );
    page.value(&[("how", "incoming")], stats.peers_incoming.get());
    page.value(&[("how", "direct")], stats.peers_direct.get());
    page.value(&[("how", "indirect")], stats.peers_indirect.get());
    page.value(
        &[("how", "connected_back")],
        stats.peers_connected_back.get(),
    );
    page.counter(
        "seek_peers_unreachable_total",
        "Times neither seekd nor the other user could connect to the other.",
    );
    page.value(&[], stats.peers_unreachable.get());

    page.counter(
        "seek_searches_received_total",
        "Other users' searches that reached seekd.",
    );
    page.value(&[], stats.searches_received.get());
    page.counter(
        "seek_searches_answered_total",
        "Other users' searches the shares had matches for.",
    );
    page.value(&[], stats.searches_answered.get());
}

/// The Prometheus text format, version 0.0.4.
#[derive(Default)]
struct Page {
    text: String,
    name: &'static str,
}

impl Page {
    fn gauge(&mut self, name: &'static str, help: &str) {
        self.family(name, "gauge", help);
    }

    fn counter(&mut self, name: &'static str, help: &str) {
        self.family(name, "counter", help);
    }

    fn family(&mut self, name: &'static str, kind: &str, help: &str) {
        self.name = name;
        let _ = writeln!(self.text, "# HELP {name} {help}\n# TYPE {name} {kind}");
    }

    /// One series of the family begun last.
    fn value(&mut self, labels: &[(&str, &str)], value: u64) {
        self.text.push_str(self.name);
        for (index, (label, text)) in labels.iter().enumerate() {
            let before = if index == 0 { '{' } else { ',' };
            let _ = write!(self.text, "{before}{label}=\"{}\"", escape(text));
        }
        if !labels.is_empty() {
            self.text.push('}');
        }
        let _ = writeln!(self.text, " {value}");
    }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn render(hub: &Hub, stats: &EngineStats) -> String {
    let mut page = Page::default();
    page.gauge("seek_build_info", "The running version.");
    page.value(&[("version", crate::VERSION)], 1);
    hub.read_state(|state| {
        write_state(&mut page, state);
        hub.metrics().write(&mut page, state);
    });
    write_engine(&mut page, stats);
    page.text
}

/// Serves `/metrics` until the hub closes.
pub async fn serve(listener: TcpListener, hub: Arc<Hub>, stats: Arc<EngineStats>) {
    let mut closing = hub.closing();
    let page = get(move || {
        let text = render(&hub, &stats);
        async move { ([(header::CONTENT_TYPE, CONTENT_TYPE)], text).into_response() }
    });
    let shutdown = async move {
        let _ = closing.wait_for(|closing| *closing).await;
    };
    if let Err(err) = axum::serve(listener, Router::new().route("/metrics", page))
        .with_graceful_shutdown(shutdown)
        .await
    {
        tracing::error!("the metrics server stopped: {err}");
    }
}
