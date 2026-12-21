//! The MCP endpoint at `/mcp`, so AI agents can use Seek. It runs
//! statelessly: every tool call stands alone, takes what it needs from the
//! hub (a search id range, the answer to a browse) and gives it back before
//! it returns, so an agent that disappears holds nothing. Which tools an
//! agent sees and may call follows the scopes of its OAuth grant, checked
//! on every request.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, SecondsFormat, Utc};
use rmcp::handler::server::common::{reject_cursor, schema_for_type};
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
    Implementation, ListToolsResult, PaginatedRequestParams, ProtocolVersion, ResultType,
    ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::{MaybeSendFuture, RequestContext};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use slsk_core::api::{
    ChatLine, Command, ConnectionState, Direction, Event, Gap, GapReason, RemoteFile, SearchId,
    SearchResult, TransferId, TransferState,
};
use slsk_core::remote::{ChatTarget, SEARCH_IDS_PER_RANGE};
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;

use crate::hub::Hub;
use crate::oauth::{Authorized, OAuth, Scope, bearer_challenge};
use crate::store::MAX_HISTORY_PAGE;

const SEARCH_WAIT_DEFAULT: u64 = 8;
const SEARCH_WAIT_MAX: u64 = 30;
/// Results collected per search before it stops listening early.
const SEARCH_COLLECT_MAX: usize = 5000;
const SEARCH_LIMIT_DEFAULT: usize = 25;
const SEARCH_LIMIT_MAX: usize = 100;
const BROWSE_WAIT: Duration = Duration::from_secs(30);
const USER_INFO_WAIT: Duration = Duration::from_secs(20);
const ROOM_LIST_WAIT: Duration = Duration::from_secs(5);
const JOIN_WAIT: Duration = Duration::from_secs(10);
const FOLDERS_LIMIT_DEFAULT: usize = 200;
const FOLDERS_LIMIT_MAX: usize = 1000;
const FILES_LIMIT_MAX: usize = 1000;
const LIST_LIMIT_DEFAULT: usize = 50;
const LIST_LIMIT_MAX: usize = 500;
const HISTORY_LIMIT_DEFAULT: u32 = 50;
const HISTORY_LIMIT_MAX: u32 = 200;
/// Longer texts, such as a user's description, are cut to this many
/// characters, so one answer can't fill an agent's context.
const TEXT_MAX: usize = 2000;
const MESSAGE_MAX: usize = 2000;
/// How large an MCP request may be.
const REQUEST_BODY_LIMIT: usize = 256 * 1024;

/// The `/mcp` route: the MCP service behind a check of the bearer token,
/// which also answers browsers' preflight requests.
pub fn routes(hub: Arc<Hub>, oauth: OAuth) -> Router {
    let cancel = CancellationToken::new();
    let mut closing = hub.closing();
    let stop = cancel.clone();
    tokio::spawn(async move {
        let _ = closing.wait_for(|closing| *closing).await;
        stop.cancel();
    });
    // The Host check stops DNS rebinding against servers without
    // authentication. Every request here needs a bearer token a rebinding
    // page can't have, so the public host and loopback are allowed.
    let mut hosts = oauth.public().hosts();
    hosts.extend(["localhost", "127.0.0.1", "::1"].map(str::to_owned));
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None)
        .with_allowed_hosts(hosts)
        .with_max_request_body_bytes(REQUEST_BODY_LIMIT)
        .with_cancellation_token(cancel.clone());
    let stopping = cancel;
    let service = StreamableHttpService::new(
        move || {
            Ok(SeekMcp {
                hub: hub.clone(),
                stopping: stopping.clone(),
            })
        },
        Arc::new(LocalSessionManager::default()),
        config,
    );
    Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(oauth, require_bearer))
        .layer(middleware::from_fn(crate::oauth::cors))
}

async fn require_bearer(State(oauth): State<OAuth>, mut request: Request, next: Next) -> Response {
    let offered = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .strip_prefix("Bearer ")
                .or_else(|| value.strip_prefix("bearer "))
        })
        .map(str::trim)
        .map(str::to_owned);
    let authorized = match offered {
        Some(token) => match oauth.authenticate(&token).await {
            Ok(authorized) => authorized,
            Err(err) => {
                tracing::warn!("could not check an MCP access token: {err}");
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        },
        None => None,
    };
    let Some(authorized) = authorized else {
        let error = request
            .headers()
            .contains_key(header::AUTHORIZATION)
            .then_some("invalid_token");
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, bearer_challenge(&oauth, error))],
            "an OAuth access token is required",
        )
            .into_response();
    };
    request.extensions_mut().insert(authorized);
    next.run(request).await
}

#[derive(Clone)]
struct SeekMcp {
    hub: Arc<Hub>,
    /// Cancelled when seekd stops, so a tool waiting on an answer doesn't
    /// hold up the stop past the time Kubernetes allows.
    stopping: CancellationToken,
}

fn authorized(context: &RequestContext<RoleServer>) -> Option<&Authorized> {
    context
        .extensions
        .get::<axum::http::request::Parts>()?
        .extensions
        .get::<Authorized>()
}

impl ServerHandler for SeekMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("seekd", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Seek is a Soulseek client. Search for files, browse what other users share, \
                 read and send chat, and download. Paths use backslashes, as other users' \
                 clients send them; pass them back unchanged.",
            )
    }

    fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, ErrorData>> + MaybeSendFuture + '_ {
        if let Err(err) = reject_cursor(request.as_ref()) {
            return std::future::ready(Err(err));
        }
        let scopes = authorized(&context).map(|authorized| authorized.scopes);
        let tools = tools()
            .into_iter()
            .filter(|(scope, _)| scopes.is_some_and(|scopes| scopes.contains(*scope)))
            .map(|(_, tool)| tool)
            .collect();
        let hints = context
            .protocol_version()
            .is_some_and(|version| version >= ProtocolVersion::V_2026_07_28);
        std::future::ready(Ok(ListToolsResult {
            result_type: Some(ResultType::COMPLETE),
            tools,
            meta: None,
            next_cursor: None,
            ttl_ms: hints.then_some(0),
            cache_scope: hints.then_some(CacheScope::Private),
        }))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        tools()
            .into_iter()
            .find(|(_, tool)| tool.name == name)
            .map(|(_, tool)| tool)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(scope) = tools()
            .into_iter()
            .find(|(_, tool)| tool.name == request.name)
            .map(|(scope, _)| scope)
        else {
            return Err(ErrorData::invalid_params("tool not found", None));
        };
        let allowed =
            authorized(&context).is_some_and(|authorized| authorized.scopes.contains(scope));
        if !allowed {
            return Err(ErrorData::invalid_request(
                format!(
                    "this app wasn't allowed the {scope} scope; connect it again and allow it on the consent screen"
                ),
                None,
            ));
        }
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let stop = self.stopping.child_token();
        let _stop_on_return = stop.clone().drop_guard();
        let watch = stop.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = context.ct.cancelled() => watch.cancel(),
                () = watch.cancelled() => {}
            }
        });
        let result = self.call(&request.name, arguments, &stop).await;
        Ok(match result {
            Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
            Err(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
        }
        .into())
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SearchArgs {
    /// Words to search for, as in any Soulseek client.
    query: String,
    /// How long to collect results, 1 to 30 seconds. Defaults to 8.
    wait_seconds: Option<u64>,
    /// How many results to return, at most 100. Defaults to 25.
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ListTransfersArgs {
    /// "download" or "upload"; both when left out.
    direction: Option<String>,
    /// Only unfinished transfers when true.
    active_only: Option<bool>,
    /// At most 500. Defaults to 50.
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowseArgs {
    username: String,
    /// A folder path from an earlier answer, to list its files. Without it
    /// the answer lists folders.
    folder: Option<String>,
    /// Only folders whose path contains this, ignoring case.
    filter: Option<String>,
    /// How many folders or files to return, at most 1000.
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UserArgs {
    username: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ListRoomsArgs {
    /// Only rooms whose name contains this, ignoring case.
    filter: Option<String>,
    /// At most 500. Defaults to 50.
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EmptyArgs {}

#[derive(Debug, Deserialize, JsonSchema)]
struct RoomHistoryArgs {
    room: String,
    /// Lines to return, newest last, at most 200. Defaults to 50.
    limit: Option<u32>,
    /// Only lines at or before this time, in milliseconds since the Unix
    /// epoch. Pass `next_before_ms` and `next_skip` of an earlier answer to
    /// page back.
    before_ms: Option<u64>,
    /// How many of the newest lines at or before `before_ms` to leave out.
    skip: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PrivateHistoryArgs {
    username: String,
    /// Lines to return, newest last, at most 200. Defaults to 50.
    limit: Option<u32>,
    /// Only lines at or before this time, in milliseconds since the Unix
    /// epoch. Pass `next_before_ms` and `next_skip` of an earlier answer to
    /// page back.
    before_ms: Option<u64>,
    /// How many of the newest lines at or before `before_ms` to leave out.
    skip: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RoomArgs {
    room: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RoomMessageArgs {
    room: String,
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PrivateMessageArgs {
    username: String,
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct DownloadFileArgs {
    username: String,
    /// The full path, as a search result or a browse gave it.
    path: String,
    /// The size in bytes, as a search result or a browse gave it.
    size: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct DownloadFolderArgs {
    username: String,
    /// The folder path, as a search result or a browse gave it.
    folder: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct TransferArgs {
    /// The id from `list_transfers`.
    id: u64,
}

fn tool<T: JsonSchema + 'static>(
    name: &'static str,
    description: &'static str,
    read_only: bool,
) -> Tool {
    Tool::new(name, description, schema_for_type::<T>()).annotate(
        ToolAnnotations::new()
            .read_only(read_only)
            .destructive(false),
    )
}

/// Every tool, with the scope it needs.
fn tools() -> Vec<(Scope, Tool)> {
    vec![
        (
            Scope::Read,
            tool::<SearchArgs>(
                "search",
                "Searches the Soulseek network and returns the best results: free upload slots and short queues first.",
                true,
            ),
        ),
        (
            Scope::Read,
            tool::<ListTransfersArgs>(
                "list_transfers",
                "Lists downloads and uploads with their progress.",
                true,
            ),
        ),
        (
            Scope::Read,
            tool::<BrowseArgs>(
                "browse_user",
                "Lists the folders a user shares, or the files in one of them.",
                true,
            ),
        ),
        (
            Scope::Read,
            tool::<UserArgs>(
                "user_info",
                "Shows a user's description, upload slots, queue and status.",
                true,
            ),
        ),
        (
            Scope::Read,
            tool::<ListRoomsArgs>(
                "list_rooms",
                "Lists the chat rooms on the server, the busiest first.",
                true,
            ),
        ),
        (
            Scope::Read,
            tool::<EmptyArgs>(
                "list_joined_rooms",
                "Lists the rooms Seek is in. A room with joined false is one Seek is rejoining, after a restart or while offline: its chat can be read but not written to yet.",
                true,
            ),
        ),
        (
            Scope::Read,
            tool::<RoomHistoryArgs>(
                "read_room_history",
                "Reads a room's chat as Seek saved it, with the times Seek was offline and may have missed lines.",
                true,
            ),
        ),
        (
            Scope::Read,
            tool::<EmptyArgs>(
                "list_private_chats",
                "Lists the private chats Seek has open.",
                true,
            ),
        ),
        (
            Scope::Read,
            tool::<PrivateHistoryArgs>(
                "read_private_history",
                "Reads a private chat as Seek saved it, with the times Seek was offline and may have missed lines.",
                true,
            ),
        ),
        (
            Scope::Chat,
            tool::<RoomArgs>("join_room", "Joins a chat room.", false),
        ),
        (
            Scope::Chat,
            tool::<RoomArgs>("leave_room", "Leaves a chat room.", false),
        ),
        (
            Scope::Chat,
            tool::<RoomMessageArgs>(
                "send_room_message",
                "Says something in a room Seek is in.",
                false,
            ),
        ),
        (
            Scope::Chat,
            tool::<PrivateMessageArgs>(
                "send_private_message",
                "Sends a private message to a user.",
                false,
            ),
        ),
        (
            Scope::Download,
            tool::<DownloadFileArgs>("download_file", "Downloads one file from a user.", false),
        ),
        (
            Scope::Download,
            tool::<DownloadFolderArgs>(
                "download_folder",
                "Downloads a whole folder from a user.",
                false,
            ),
        ),
        (
            Scope::Download,
            tool::<TransferArgs>(
                "cancel_transfer",
                "Cancels a download or upload and removes it from the list.",
                false,
            ),
        ),
    ]
}

fn parse<T: for<'de> Deserialize<'de>>(arguments: Value) -> Result<T, String> {
    serde_json::from_value(arguments).map_err(|err| format!("wrong arguments: {err}"))
}

fn required(text: &str, what: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        Err(format!("{what} is empty"))
    } else {
        Ok(text.to_owned())
    }
}

fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

fn time(time: SystemTime) -> String {
    DateTime::<Utc>::from(time).to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

fn file_json(file: &RemoteFile) -> Value {
    let attributes = &file.attributes;
    let mut value = json!({ "path": file.path, "size": file.size });
    let map = value.as_object_mut().expect("an object");
    if let Some(bitrate) = attributes.bitrate {
        map.insert("bitrate_kbps".into(), bitrate.into());
    }
    if let Some(duration) = attributes.duration_secs {
        map.insert("duration_secs".into(), duration.into());
    }
    if let Some(rate) = attributes.sample_rate {
        map.insert("sample_rate".into(), rate.into());
    }
    if let Some(depth) = attributes.bit_depth {
        map.insert("bit_depth".into(), depth.into());
    }
    value
}

fn search_result_json(result: &SearchResult) -> Value {
    let mut value = file_json(&result.file);
    let map = value.as_object_mut().expect("an object");
    map.insert("username".into(), result.username.clone().into());
    map.insert("slot_free".into(), result.slot_free.into());
    map.insert("queue".into(), result.queue_length.into());
    map.insert("speed_kib_s".into(), (result.avg_speed / 1024).into());
    value
}

/// Free slots first, then short queues, then fast uploaders.
fn rank(results: &mut [SearchResult]) {
    results.sort_by(|a, b| {
        b.slot_free
            .cmp(&a.slot_free)
            .then(a.queue_length.cmp(&b.queue_length))
            .then(b.avg_speed.cmp(&a.avg_speed))
    });
}

fn transfer_state(state: &TransferState) -> Value {
    match state {
        TransferState::Queued { place } => json!({ "state": "queued", "place": place }),
        TransferState::Connecting => json!({ "state": "connecting" }),
        TransferState::InProgress { bytes_per_sec } => {
            json!({ "state": "in_progress", "speed_kib_s": bytes_per_sec / 1024 })
        }
        TransferState::Paused => json!({ "state": "paused" }),
        TransferState::Completed => json!({ "state": "completed" }),
        TransferState::Failed { reason } => {
            json!({ "state": "failed", "reason": cut(reason, 300) })
        }
    }
}

fn line_json(line: &ChatLine) -> Value {
    json!({
        "time": time(line.time),
        "username": line.username,
        "text": cut(&line.text, MESSAGE_MAX),
        "incoming": line.incoming,
    })
}

/// The offline times between the line older than a page, or the start
/// when there is none, and the line newer than it, or now on the newest
/// page, so every gap shows on some page.
fn gaps_within(gaps: &[Gap], older: Option<SystemTime>, newer: Option<SystemTime>) -> Vec<Value> {
    let newer = newer.unwrap_or_else(SystemTime::now);
    gaps.iter()
        .filter(|gap| older.is_none_or(|older| gap.to >= older) && gap.from <= newer)
        .map(|gap| {
            json!({
                "from": time(gap.from),
                "to": time(gap.to),
                "reason": match gap.reason {
                    GapReason::DaemonDown => "seekd was not running",
                    GapReason::ServerDisconnected => "not logged in to the server",
                },
            })
        })
        .collect()
}

/// A search and its id range, cancelled and given back when the tool call
/// ends in any way, including the agent dropping the request.
struct Searching<'a> {
    hub: &'a Hub,
    range: u32,
    search: SearchId,
}

impl Drop for Searching<'_> {
    fn drop(&mut self) {
        // Cancelled before the range is given back, so late results can't
        // reach whoever takes the range next.
        self.hub.send(Command::CancelSearch(self.search));
        self.hub.release_range(self.range);
    }
}

/// Spreads the ids handed out within a range, so a range reused right after
/// a search is cancelled doesn't start a search with the same id.
static NEXT_SEARCH: AtomicU32 = AtomicU32::new(0);

impl SeekMcp {
    /// Runs a tool. Waits end early once `stop` is cancelled: the agent
    /// cancelled the request or seekd is stopping.
    async fn call(
        &self,
        name: &str,
        arguments: Value,
        stop: &CancellationToken,
    ) -> Result<Value, String> {
        match name {
            "search" => self.search(parse(arguments)?, stop).await,
            "list_transfers" => self.list_transfers(&parse(arguments)?),
            "browse_user" => self.browse_user(parse(arguments)?, stop).await,
            "user_info" => self.user_info(parse(arguments)?, stop).await,
            "list_rooms" => self.list_rooms(parse(arguments)?, stop).await,
            "list_joined_rooms" => Ok(self.list_joined_rooms()),
            "read_room_history" => {
                let args: RoomHistoryArgs = parse(arguments)?;
                let room = required(&args.room, "room")?;
                self.history(
                    ChatTarget::Room(room),
                    args.limit,
                    args.before_ms,
                    args.skip,
                )
                .await
            }
            "list_private_chats" => Ok(self.list_private_chats()),
            "read_private_history" => {
                let args: PrivateHistoryArgs = parse(arguments)?;
                let username = required(&args.username, "username")?;
                self.history(
                    ChatTarget::Private(username),
                    args.limit,
                    args.before_ms,
                    args.skip,
                )
                .await
            }
            "join_room" => self.join_room(parse(arguments)?, stop).await,
            "leave_room" => {
                let args: RoomArgs = parse(arguments)?;
                let room = required(&args.room, "room")?;
                self.logged_in()?;
                self.hub.send(Command::LeaveRoom(room.clone()));
                Ok(json!({ "left": room }))
            }
            "send_room_message" => self.send_room_message(&parse(arguments)?),
            "send_private_message" => {
                let args: PrivateMessageArgs = parse(arguments)?;
                let username = required(&args.username, "username")?;
                let text = message_text(&args.text)?;
                self.logged_in()?;
                self.hub.send(Command::SendPrivateMessage {
                    username: username.clone(),
                    text,
                });
                Ok(json!({ "sent_to": username }))
            }
            "download_file" => {
                let args: DownloadFileArgs = parse(arguments)?;
                let username = required(&args.username, "username")?;
                let path = required(&args.path, "path")?;
                self.logged_in()?;
                self.hub.send(Command::Download {
                    username: username.clone(),
                    file: RemoteFile {
                        path: path.clone(),
                        size: args.size,
                        attributes: slsk_core::api::FileAttributes::default(),
                    },
                });
                Ok(json!({ "queued": path, "from": username }))
            }
            "download_folder" => {
                let args: DownloadFolderArgs = parse(arguments)?;
                let username = required(&args.username, "username")?;
                let folder = required(&args.folder, "folder")?;
                self.logged_in()?;
                self.hub.send(Command::DownloadFolder {
                    username: username.clone(),
                    folder: folder.clone(),
                });
                Ok(json!({
                    "queued_folder": folder,
                    "from": username,
                    "note": "Seek asks the user for the folder's files first; they appear in list_transfers once it answers.",
                }))
            }
            "cancel_transfer" => {
                let args: TransferArgs = parse(arguments)?;
                let id = TransferId(args.id);
                if !self
                    .hub
                    .read_state(|state| state.transfers.contains_key(&id))
                {
                    return Err(format!("there's no transfer {}", args.id));
                }
                self.hub.send(Command::RemoveTransfer(id));
                Ok(json!({ "cancelled": args.id }))
            }
            _ => Err(format!("there's no tool {name}")),
        }
    }

    fn logged_in(&self) -> Result<(), String> {
        let connected = self
            .hub
            .read_state(|state| matches!(state.connection, ConnectionState::LoggedIn { .. }));
        if connected {
            Ok(())
        } else {
            Err("Seek isn't logged in to the Soulseek server right now; log in from the web UI first.".into())
        }
    }

    /// Waits up to `limit` for an event `pick` accepts.
    async fn wait_for<T>(
        &self,
        events: &mut tokio::sync::broadcast::Receiver<Arc<Event>>,
        stop: &CancellationToken,
        limit: Duration,
        mut pick: impl FnMut(&Event) -> Option<T>,
    ) -> Option<T> {
        let deadline = tokio::time::Instant::now() + limit;
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => return None,
                () = stop.cancelled() => return None,
                event = events.recv() => match event {
                    Ok(event) => {
                        if let Some(found) = pick(&event) {
                            return Some(found);
                        }
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return None,
                },
            }
        }
    }

    async fn search(&self, args: SearchArgs, stop: &CancellationToken) -> Result<Value, String> {
        let query = required(&args.query, "query")?;
        self.logged_in()?;
        let wait = Duration::from_secs(
            args.wait_seconds
                .unwrap_or(SEARCH_WAIT_DEFAULT)
                .clamp(1, SEARCH_WAIT_MAX),
        );
        let limit = args
            .limit
            .unwrap_or(SEARCH_LIMIT_DEFAULT)
            .clamp(1, SEARCH_LIMIT_MAX);
        let range = self
            .hub
            .take_range()
            .ok_or("too many front-ends are attached to seekd")?;
        let offset = NEXT_SEARCH.fetch_add(1, Ordering::Relaxed) % SEARCH_IDS_PER_RANGE;
        let id = SearchId(range * SEARCH_IDS_PER_RANGE + offset);
        let searching = Searching {
            hub: &self.hub,
            range,
            search: id,
        };
        let mut events = self.hub.events();
        self.hub.send(Command::Search {
            id,
            query: query.clone(),
        });
        let mut results = Vec::new();
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => break,
                () = stop.cancelled() => break,
                event = events.recv() => match event {
                    Ok(event) => {
                        if let Event::SearchResults { id: got, results: found } = &*event
                            && *got == id
                        {
                            results.extend(found.iter().cloned());
                            if results.len() >= SEARCH_COLLECT_MAX {
                                break;
                            }
                        }
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                },
            }
        }
        drop(searching);
        let total = results.len();
        let users = results
            .iter()
            .map(|result| result.username.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len();
        rank(&mut results);
        Ok(json!({
            "query": query,
            "total_results": total,
            "users": users,
            "results": results.iter().take(limit).map(search_result_json).collect::<Vec<_>>(),
        }))
    }

    fn list_transfers(&self, args: &ListTransfersArgs) -> Result<Value, String> {
        let direction = match args.direction.as_deref() {
            None | Some("") => None,
            Some("download") => Some(Direction::Download),
            Some("upload") => Some(Direction::Upload),
            Some(other) => return Err(format!("direction {other:?} isn't download or upload")),
        };
        let active_only = args.active_only.unwrap_or(false);
        let limit = args
            .limit
            .unwrap_or(LIST_LIMIT_DEFAULT)
            .clamp(1, LIST_LIMIT_MAX);
        Ok(self.hub.read_state(|state| {
            let matching: Vec<_> = state
                .transfers
                .values()
                .rev()
                .filter(|transfer| {
                    direction.is_none_or(|direction| transfer.direction == direction)
                })
                .filter(|transfer| !active_only || !transfer.state.is_finished())
                .collect();
            json!({
                "total": matching.len(),
                "transfers": matching.iter().take(limit).map(|transfer| {
                    let mut value = transfer_state(&transfer.state);
                    let map = value.as_object_mut().expect("an object");
                    map.insert("id".into(), transfer.id.0.into());
                    map.insert("direction".into(), match transfer.direction {
                        Direction::Download => "download",
                        Direction::Upload => "upload",
                    }.into());
                    map.insert("username".into(), transfer.username.clone().into());
                    map.insert("path".into(), transfer.file.path.clone().into());
                    map.insert("size".into(), transfer.file.size.into());
                    map.insert("bytes_done".into(), transfer.bytes_done.into());
                    value
                }).collect::<Vec<_>>(),
            })
        }))
    }

    async fn browse_user(
        &self,
        args: BrowseArgs,
        stop: &CancellationToken,
    ) -> Result<Value, String> {
        let username = required(&args.username, "username")?;
        self.logged_in()?;
        let mut events = self.hub.events();
        self.hub.send(Command::BrowseUser(username.clone()));
        let answer = self
            .wait_for(&mut events, stop, BROWSE_WAIT, |event| match event {
                Event::BrowseResult {
                    username: who,
                    folders,
                } if *who == username => Some(Ok(folders.clone())),
                Event::BrowseFailed {
                    username: who,
                    reason,
                } if *who == username => Some(Err(reason.clone())),
                _ => None,
            })
            .await
            .ok_or_else(|| {
                format!(
                    "{username} didn't answer within {} seconds",
                    BROWSE_WAIT.as_secs()
                )
            })?;
        let folders = answer.map_err(|reason| format!("couldn't browse {username}: {reason}"))?;
        if let Some(folder) = args
            .folder
            .as_deref()
            .map(str::trim)
            .filter(|folder| !folder.is_empty())
        {
            let folder = folder.trim_end_matches('\\');
            let found = folders
                .iter()
                .find(|shared| shared.path == folder)
                .or_else(|| {
                    folders
                        .iter()
                        .find(|shared| shared.path.eq_ignore_ascii_case(folder))
                })
                .ok_or_else(|| format!("{username} shares no folder {folder:?}"))?;
            let limit = args
                .limit
                .unwrap_or(FILES_LIMIT_MAX)
                .clamp(1, FILES_LIMIT_MAX);
            return Ok(json!({
                "username": username,
                "folder": found.path,
                "total_files": found.files.len(),
                "files": found.files.iter().take(limit).map(|file| file_json(&RemoteFile {
                    path: format!("{}\\{}", found.path, file.name),
                    size: file.size,
                    attributes: file.attributes.clone(),
                })).collect::<Vec<_>>(),
            }));
        }
        let filter = args.filter.as_deref().map(str::to_lowercase);
        let limit = args
            .limit
            .unwrap_or(FOLDERS_LIMIT_DEFAULT)
            .clamp(1, FOLDERS_LIMIT_MAX);
        let matching: Vec<_> = folders
            .iter()
            .filter(|shared| !shared.files.is_empty())
            .filter(|shared| {
                filter
                    .as_deref()
                    .is_none_or(|filter| shared.path.to_lowercase().contains(filter))
            })
            .collect();
        Ok(json!({
            "username": username,
            "total_folders": matching.len(),
            "total_files": folders.iter().map(|shared| shared.files.len()).sum::<usize>(),
            "folders": matching.iter().take(limit).map(|shared| json!({
                "path": shared.path,
                "files": shared.files.len(),
                "size": shared.files.iter().map(|file| file.size).sum::<u64>(),
            })).collect::<Vec<_>>(),
        }))
    }

    async fn user_info(&self, args: UserArgs, stop: &CancellationToken) -> Result<Value, String> {
        let username = required(&args.username, "username")?;
        self.logged_in()?;
        let mut events = self.hub.events();
        self.hub.send(Command::GetUserInfo(username.clone()));
        let info = self
            .wait_for(&mut events, stop, USER_INFO_WAIT, |event| match event {
                Event::UserInfo {
                    username: who,
                    info,
                } if *who == username => Some(info.clone()),
                _ => None,
            })
            .await
            .ok_or_else(|| {
                format!(
                    "{username} didn't answer within {} seconds",
                    USER_INFO_WAIT.as_secs()
                )
            })?;
        let presence = self
            .hub
            .read_state(|state| state.users.get(&username).cloned());
        Ok(json!({
            "username": username,
            "description": cut(&info.description, TEXT_MAX),
            "upload_slots": info.upload_slots,
            "slots_free": info.slots_free,
            "queue": info.queue_size,
            "has_picture": info.picture.is_some(),
            "status": presence.as_ref().map(|presence| format!("{:?}", presence.status).to_lowercase()),
            "privileged": presence.as_ref().map(|presence| presence.privileged),
            "shared_files": presence.as_ref().and_then(|presence| presence.stats).map(|stats| stats.files),
            "shared_folders": presence.as_ref().and_then(|presence| presence.stats).map(|stats| stats.dirs),
        }))
    }

    async fn list_rooms(
        &self,
        args: ListRoomsArgs,
        stop: &CancellationToken,
    ) -> Result<Value, String> {
        self.logged_in()?;
        let mut rooms = self.hub.read_state(|state| state.room_list.clone());
        if rooms.is_empty() {
            let mut events = self.hub.events();
            self.hub.send(Command::RefreshRoomList);
            if let Some(list) = self
                .wait_for(&mut events, stop, ROOM_LIST_WAIT, |event| match event {
                    Event::RoomList(list) => Some(list.clone()),
                    _ => None,
                })
                .await
            {
                rooms = list;
            }
        }
        let filter = args.filter.as_deref().map(str::to_lowercase);
        rooms.retain(|room| {
            filter
                .as_deref()
                .is_none_or(|filter| room.name.to_lowercase().contains(filter))
        });
        rooms.sort_by(|a, b| b.user_count.cmp(&a.user_count).then(a.name.cmp(&b.name)));
        let limit = args
            .limit
            .unwrap_or(LIST_LIMIT_DEFAULT)
            .clamp(1, LIST_LIMIT_MAX);
        Ok(json!({
            "total": rooms.len(),
            "rooms": rooms.iter().take(limit).map(|room| json!({
                "name": room.name,
                "users": room.user_count,
                "private": room.private,
            })).collect::<Vec<_>>(),
        }))
    }

    fn list_joined_rooms(&self) -> Value {
        self.hub.read_state(|state| {
            json!({
                "rooms": state.rooms.iter().map(|(name, room)| json!({
                    "name": name,
                    "joined": room.joined,
                    "members": room.members.len(),
                    "unread": room.unread,
                    "last_message": room.messages.back().map(|line| time(line.time)),
                })).collect::<Vec<_>>(),
            })
        })
    }

    fn list_private_chats(&self) -> Value {
        self.hub.read_state(|state| {
            let mut chats: Vec<_> = state.private_chats.iter().collect();
            chats.sort_by_key(|(_, chat)| {
                std::cmp::Reverse(chat.messages.back().map(|line| line.time))
            });
            json!({
                "chats": chats.iter().take(LIST_LIMIT_MAX).map(|(username, chat)| json!({
                    "username": username,
                    "unread": chat.unread,
                    "last_message": chat.messages.back().map(|line| time(line.time)),
                })).collect::<Vec<_>>(),
            })
        })
    }

    async fn history(
        &self,
        target: ChatTarget,
        limit: Option<u32>,
        before_ms: Option<u64>,
        skip: Option<u32>,
    ) -> Result<Value, String> {
        let Some(store) = self.hub.store() else {
            return Err("this seekd keeps no chat history".into());
        };
        let limit = limit
            .unwrap_or(HISTORY_LIMIT_DEFAULT)
            .clamp(1, HISTORY_LIMIT_MAX.min(MAX_HISTORY_PAGE));
        let before = before_ms.map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms));
        let history = store
            .history(&target, before, skip.unwrap_or(0), limit)
            .await
            .map_err(|err| {
                tracing::warn!("could not read chat history for MCP: {err}");
                "couldn't read the chat history from the database".to_owned()
            })?;
        let gaps = self
            .hub
            .read_state(|state| state.gaps.iter().copied().collect::<Vec<_>>());
        let (kind, name) = match &target {
            ChatTarget::Room(room) => ("room", room),
            ChatTarget::Private(username) => ("username", username),
        };
        let (next_before, next_skip) = match history.lines.first() {
            Some(oldest) if history.more => {
                let at = millis(oldest.time);
                // Lines can share a time, so the next page starts at that
                // time and skips the ones this page already has.
                let same = history
                    .lines
                    .iter()
                    .take_while(|line| millis(line.time) == at)
                    .count();
                let carried = if before_ms == Some(at) {
                    skip.unwrap_or(0)
                } else {
                    0
                };
                (
                    Some(at),
                    Some(u32::try_from(same).unwrap_or(u32::MAX) + carried),
                )
            }
            _ => (None, None),
        };
        Ok(json!({
            kind: name,
            "lines": history.lines.iter().map(line_json).collect::<Vec<_>>(),
            "more": history.more,
            "next_before_ms": next_before,
            "next_skip": next_skip,
            "offline": gaps_within(&gaps, history.next_older, before),
        }))
    }

    async fn join_room(&self, args: RoomArgs, stop: &CancellationToken) -> Result<Value, String> {
        let room = required(&args.room, "room")?;
        self.logged_in()?;
        if self.joined(&room) {
            return Ok(json!({ "joined": room, "already": true }));
        }
        let mut events = self.hub.events();
        self.hub.send(Command::JoinRoom(room.clone()));
        let members = self
            .wait_for(&mut events, stop, JOIN_WAIT, |event| match event {
                Event::RoomJoined {
                    room: joined,
                    members,
                } if *joined == room => Some(members.len()),
                _ => None,
            })
            .await;
        Ok(match members {
            Some(members) => json!({ "joined": room, "members": members }),
            None => json!({ "asked_to_join": room, "note": "the server hasn't confirmed yet" }),
        })
    }

    fn joined(&self, room: &str) -> bool {
        self.hub
            .read_state(|state| state.rooms.get(room).is_some_and(|room| room.joined))
    }

    fn send_room_message(&self, args: &RoomMessageArgs) -> Result<Value, String> {
        let room = required(&args.room, "room")?;
        let text = message_text(&args.text)?;
        self.logged_in()?;
        if !self.joined(&room) {
            return Err(format!("Seek isn't in {room}; join it first"));
        }
        self.hub.send(Command::SayInRoom {
            room: room.clone(),
            text,
        });
        Ok(json!({ "sent_to": room }))
    }
}

fn message_text(text: &str) -> Result<String, String> {
    let text = required(text, "text")?;
    if text.chars().count() > MESSAGE_MAX {
        return Err(format!("messages may be at most {MESSAGE_MAX} characters"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use slsk_core::api::FileAttributes;

    use super::*;

    fn result(username: &str, slot_free: bool, queue: u32, speed: u32) -> SearchResult {
        SearchResult {
            username: username.into(),
            file: RemoteFile {
                path: "Music\\a.flac".into(),
                size: 1,
                attributes: FileAttributes::default(),
            },
            slot_free,
            avg_speed: speed,
            queue_length: queue,
        }
    }

    fn logged_in() -> (SeekMcp, tokio::sync::mpsc::UnboundedReceiver<Command>) {
        let detached = slsk_core::Client::detached();
        let hub = Hub::new(detached.client);
        hub.publish(Event::Connection(ConnectionState::LoggedIn {
            username: "me".into(),
            motd: String::new(),
        }));
        let mcp = SeekMcp {
            hub,
            stopping: CancellationToken::new(),
        };
        (mcp, detached.commands)
    }

    async fn next_command(commands: &mut tokio::sync::mpsc::UnboundedReceiver<Command>) -> Command {
        tokio::time::timeout(Duration::from_secs(5), commands.recv())
            .await
            .expect("a command in time")
            .expect("the channel is open")
    }

    #[tokio::test]
    async fn a_search_collects_its_own_results_then_cancels_and_gives_its_range_back() {
        let (mcp, mut commands) = logged_in();
        let stop = CancellationToken::new();
        let call = {
            let mcp = mcp.clone();
            let stop = stop.clone();
            tokio::spawn(async move {
                mcp.call(
                    "search",
                    json!({ "query": "coltrane", "wait_seconds": 1 }),
                    &stop,
                )
                .await
            })
        };
        let Command::Search { id, query } = next_command(&mut commands).await else {
            panic!("not a search");
        };
        assert_eq!(query, "coltrane");
        for (id, username) in [(id, "erin"), (SearchId(id.0 + 1), "someone else's")] {
            mcp.hub.publish(Event::SearchResults {
                id,
                results: vec![result(username, true, 0, 100)],
            });
        }
        let answer = call.await.unwrap().unwrap();
        assert_eq!(answer["total_results"], 1);
        assert_eq!(answer["results"][0]["username"], "erin");
        assert_eq!(answer["results"][0]["path"], "Music\\a.flac");
        assert_eq!(next_command(&mut commands).await, Command::CancelSearch(id));
        assert_eq!(
            mcp.hub.take_range(),
            Some(slsk_core::remote::search_range(id)),
            "the range is free again"
        );
    }

    #[tokio::test]
    async fn a_search_dropped_mid_wait_still_cancels_and_gives_its_range_back() {
        let (mcp, mut commands) = logged_in();
        let call = {
            let mcp = mcp.clone();
            tokio::spawn(async move {
                mcp.call(
                    "search",
                    json!({ "query": "coltrane", "wait_seconds": 30 }),
                    &CancellationToken::new(),
                )
                .await
            })
        };
        let Command::Search { id, .. } = next_command(&mut commands).await else {
            panic!("not a search");
        };
        call.abort();
        assert!(call.await.unwrap_err().is_cancelled());
        assert_eq!(next_command(&mut commands).await, Command::CancelSearch(id));
        assert_eq!(
            mcp.hub.take_range(),
            Some(slsk_core::remote::search_range(id)),
            "the range is free again"
        );
    }

    #[tokio::test]
    async fn a_room_restored_from_the_database_is_joined_again_before_it_takes_messages() {
        let (mcp, mut commands) = logged_in();
        mcp.hub.publish(Event::HistoryRestored {
            rooms: [("jazz".to_owned(), Vec::new())].into(),
            private_chats: std::collections::BTreeMap::new(),
            gaps: Vec::new(),
        });
        let refused = mcp
            .call(
                "send_room_message",
                json!({ "room": "jazz", "text": "hi" }),
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(refused.contains("join it first"), "{refused}");
        let call = {
            let mcp = mcp.clone();
            tokio::spawn(async move {
                mcp.call(
                    "join_room",
                    json!({ "room": "jazz" }),
                    &CancellationToken::new(),
                )
                .await
            })
        };
        assert_eq!(
            next_command(&mut commands).await,
            Command::JoinRoom("jazz".into())
        );
        mcp.hub.publish(Event::RoomJoined {
            room: "jazz".into(),
            members: Vec::new(),
        });
        let answer = call.await.unwrap().unwrap();
        assert_eq!(answer["joined"], "jazz");
        assert!(answer.get("already").is_none(), "{answer}");
        mcp.call(
            "send_room_message",
            json!({ "room": "jazz", "text": "hi" }),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn a_browse_lists_folders_or_one_folders_files() {
        let (mcp, mut commands) = logged_in();
        let stop = CancellationToken::new();
        let folders = vec![slsk_core::api::SharedFolder {
            path: "Music\\Album".into(),
            files: vec![slsk_core::api::FileEntry {
                name: "01.flac".into(),
                size: 10,
                attributes: FileAttributes::default(),
            }],
        }];
        for folder in [None, Some("music\\album")] {
            let call = {
                let mcp = mcp.clone();
                let stop = stop.clone();
                tokio::spawn(async move {
                    mcp.call(
                        "browse_user",
                        json!({ "username": "bob", "folder": folder }),
                        &stop,
                    )
                    .await
                })
            };
            assert_eq!(
                next_command(&mut commands).await,
                Command::BrowseUser("bob".into())
            );
            mcp.hub.publish(Event::BrowseResult {
                username: "bob".into(),
                folders: folders.clone(),
            });
            let answer = call.await.unwrap().unwrap();
            if folder.is_none() {
                assert_eq!(
                    answer["folders"][0],
                    json!({ "path": "Music\\Album", "files": 1, "size": 10 })
                );
            } else {
                assert_eq!(answer["files"][0]["path"], "Music\\Album\\01.flac");
                assert_eq!(answer["files"][0]["size"], 10);
            }
        }
    }

    #[tokio::test]
    async fn tools_that_need_the_server_refuse_at_once_when_logged_out() {
        let detached = slsk_core::Client::detached();
        let mcp = SeekMcp {
            hub: Hub::new(detached.client),
            stopping: CancellationToken::new(),
        };
        let stop = CancellationToken::new();
        let refused = mcp
            .call("search", json!({ "query": "coltrane" }), &stop)
            .await
            .unwrap_err();
        assert!(refused.contains("isn't logged in"), "{refused}");
        let wrong = mcp
            .call("search", json!({ "q": 1 }), &stop)
            .await
            .unwrap_err();
        assert!(wrong.starts_with("wrong arguments"), "{wrong}");
    }

    #[tokio::test]
    async fn a_wait_ends_as_soon_as_seekd_stops() {
        let (mcp, mut commands) = logged_in();
        let stop = CancellationToken::new();
        let call = {
            let mcp = mcp.clone();
            let stop = stop.clone();
            tokio::spawn(async move {
                mcp.call("browse_user", json!({ "username": "bob" }), &stop)
                    .await
            })
        };
        next_command(&mut commands).await;
        stop.cancel();
        let answer = tokio::time::timeout(Duration::from_secs(2), call)
            .await
            .expect("the wait ended")
            .unwrap();
        assert!(answer.is_err());
    }

    #[test]
    fn results_with_free_slots_and_short_queues_come_first() {
        let mut results = vec![
            result("busy", false, 0, 900),
            result("slow", true, 3, 10),
            result("fast", true, 3, 500),
            result("idle", true, 0, 1),
        ];
        rank(&mut results);
        let order: Vec<_> = results
            .iter()
            .map(|result| result.username.as_str())
            .collect();
        assert_eq!(order, ["idle", "fast", "slow", "busy"]);
    }

    #[test]
    fn every_tool_needs_exactly_one_scope_and_read_tools_say_so() {
        let tools = tools();
        let names: std::collections::HashSet<_> =
            tools.iter().map(|(_, tool)| tool.name.clone()).collect();
        assert_eq!(names.len(), tools.len(), "tool names are unique");
        for (scope, tool) in &tools {
            let read_only = tool
                .annotations
                .as_ref()
                .and_then(|annotations| annotations.read_only_hint)
                .unwrap_or(false);
            assert_eq!(read_only, *scope == Scope::Read, "{}", tool.name);
            assert_eq!(
                tool.input_schema.get("type"),
                Some(&json!("object")),
                "{}",
                tool.name
            );
        }
    }

    #[test]
    fn long_texts_are_cut() {
        assert_eq!(cut("abc", 5), "abc");
        assert_eq!(cut("abcdef", 3), "abc…");
        assert_eq!(cut("ééé", 2), "éé…");
    }

    #[test]
    fn every_offline_time_shows_on_the_page_whose_lines_surround_it() {
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let gap = |from, to| Gap {
            from: at(from),
            to: at(to),
            reason: GapReason::ServerDisconnected,
        };
        let froms = |noted: Vec<Value>| -> Vec<String> {
            noted
                .iter()
                .map(|gap| gap["from"].as_str().unwrap().to_owned())
                .collect()
        };
        // Lines at 50, 100, 200 and 300 in pages of two: [200, 300], then
        // [50, 100]. One gap after the newest line, one between the pages,
        // one inside the older page and one before every line.
        let gaps = [gap(10, 20), gap(60, 70), gap(150, 160), gap(400, 410)];
        let newest = froms(gaps_within(&gaps, Some(at(100)), None));
        assert_eq!(newest, [time(at(150)), time(at(400))]);
        let oldest = froms(gaps_within(&gaps, None, Some(at(200))));
        assert_eq!(oldest, [time(at(10)), time(at(60)), time(at(150))]);
    }
}
