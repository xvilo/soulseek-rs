//! The HTTP side of `seekd`: the WebSocket front-ends attach through, the
//! health checks and the embedded web UI.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use futures_util::{SinkExt, StreamExt};
use slsk_config::resolved::ResolvedTheme;
use slsk_config::settings::Font;
use slsk_config::theme::ThemeLibrary;
use slsk_core::api::{Command, Event, NoticeLevel, SearchId};
use slsk_core::remote::{
    Capabilities, ClientMessage, PROTOCOL_VERSION, STOPPING, ServerMessage, WEBSOCKET_PATH,
    search_range,
};
use slsk_model::pairing::{PairingLink, websocket_url};
use subtle::ConstantTimeEq;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::hub::{Hub, Subscription};
use crate::metrics::{Attached, FrontEnd, Source};
use crate::push::{Push, SubscribeError};
use crate::store::Account;

/// How often an idle WebSocket is pinged. Proxies such as an ingress close
/// connections that are quiet for a minute or so.
const PING_INTERVAL: Duration = Duration::from_secs(30);
/// How long an app may take to hang up once it has been told seekd stops.
const CLOSE_WAIT: Duration = Duration::from_secs(1);
/// A front-end that sends nothing, not even a pong, for this long is gone.
const SILENCE_LIMIT: Duration = Duration::from_secs(90);

/// The subprotocol the web UI asks for. Browsers can't set headers on a
/// WebSocket, so it sends the token as a second subprotocol,
/// `seek.token.<token>`.
const SUBPROTOCOL: &str = "seek.v1";
const TOKEN_SUBPROTOCOL_PREFIX: &str = "seek.token.";

#[derive(rust_embed::Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct WebUi;

#[derive(Clone)]
struct AppContext {
    hub: Arc<Hub>,
    token: Arc<str>,
    themes_dir: Arc<std::path::Path>,
    public_url: Option<Arc<str>>,
    mcp: bool,
    push: Option<Arc<Push>>,
}

/// Where MCP and OAuth say this seekd is.
#[cfg(feature = "postgres")]
pub type Mcp = crate::oauth::PublicUrl;
#[cfg(not(feature = "postgres"))]
pub type Mcp = std::convert::Infallible;

/// What the HTTP side serves besides the API.
#[derive(Debug, Clone, Default)]
pub struct Site {
    /// Serves the embedded web UI; without it only the API answers.
    pub web: bool,
    /// Where other machines reach this seekd, for pairing links.
    pub public_url: Option<String>,
    /// Serves MCP at `/mcp` with OAuth, which needs the store.
    pub mcp: Option<Mcp>,
    /// Sends web push, and serves `/api/push/*` for the web UI to subscribe.
    pub push: Option<Arc<Push>>,
    /// Answers Lidarr, when it was given a key.
    pub lidarr: Option<Router>,
}

pub fn router(hub: Arc<Hub>, token: &str, themes_dir: std::path::PathBuf, site: Site) -> Router {
    let token: Arc<str> = token.into();
    let context = AppContext {
        hub: hub.clone(),
        token: token.clone(),
        themes_dir: themes_dir.into(),
        public_url: site.public_url.map(Into::into),
        mcp: site.mcp.is_some(),
        push: site.push,
    };
    let router = Router::new()
        .route(WEBSOCKET_PATH, get(websocket))
        .route("/api/auth", get(check_token))
        .route("/api/appearance", get(appearance))
        .route("/api/pair", get(pair))
        .route("/api/push/key", get(push_key))
        .route("/api/push/subscribe", post(push_subscribe))
        .route("/api/push/unsubscribe", post(push_unsubscribe))
        .route("/healthz", get(|| async { "ok" }))
        .route("/readyz", get(readyz));
    let router = if site.web {
        router.fallback(web_ui)
    } else {
        router
    };
    let router = router.with_state(context);
    let router = match site.lidarr {
        Some(lidarr) => router.merge(lidarr),
        None => router.route("/lidarr/{*rest}", any(not_found)),
    };
    match mcp_routes(hub, token, site.mcp) {
        Some(mcp) => router.merge(mcp),
        // Without MCP these paths are nobody's, not the web UI's.
        None => router
            .route("/mcp", any(not_found))
            .route("/oauth", any(not_found))
            .route("/oauth/{*rest}", any(not_found))
            .route("/.well-known/{*rest}", any(not_found)),
    }
}

#[cfg(feature = "postgres")]
fn mcp_routes(hub: Arc<Hub>, token: Arc<str>, mcp: Option<Mcp>) -> Option<Router> {
    let store = hub.store()?.clone();
    let oauth = crate::oauth::OAuth::new(&store, mcp?);
    Some(crate::oauth::routes(oauth.clone(), token, web_ui).merge(crate::mcp::routes(hub, oauth)))
}

#[cfg(not(feature = "postgres"))]
fn mcp_routes(_hub: Arc<Hub>, _token: Arc<str>, mcp: Option<Mcp>) -> Option<Router> {
    mcp.map(|never| match never {})
}

async fn not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

/// The VAPID public key the browser subscribes with; 404 when this seekd
/// sends no web push.
async fn push_key(State(context): State<AppContext>, headers: HeaderMap) -> Response {
    if !token_matches(offered_token(&headers).as_deref(), &context.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match &context.push {
        Some(push) => axum::Json(serde_json::json!({ "key": push.public_key() })).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn push_subscribe(
    State(context): State<AppContext>,
    headers: HeaderMap,
    axum::Json(subscription): axum::Json<crate::push::Subscription>,
) -> Response {
    if !token_matches(offered_token(&headers).as_deref(), &context.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(push) = &context.push else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match push.subscribe(subscription) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err @ (SubscribeError::NotHttps | SubscribeError::BadKeys)) => {
            (StatusCode::BAD_REQUEST, err.to_string()).into_response()
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct Unsubscribe {
    endpoint: String,
}

async fn push_unsubscribe(
    State(context): State<AppContext>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<Unsubscribe>,
) -> StatusCode {
    if !token_matches(offered_token(&headers).as_deref(), &context.token) {
        return StatusCode::UNAUTHORIZED;
    }
    match &context.push {
        Some(push) => {
            push.unsubscribe(&body.endpoint);
            StatusCode::NO_CONTENT
        }
        None => StatusCode::NOT_FOUND,
    }
}

#[derive(Debug, serde::Deserialize)]
struct PairQuery {
    /// The WebSocket URL the asking browser reached, used when no public
    /// URL is configured.
    url: Option<String>,
    name: Option<String>,
}

/// A pairing link and its QR code as SVG, for the web UI to show a phone.
async fn pair(
    State(context): State<AppContext>,
    headers: HeaderMap,
    axum::extract::Query(query): axum::extract::Query<PairQuery>,
) -> Response {
    if !token_matches(offered_token(&headers).as_deref(), &context.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(address) = context
        .public_url
        .as_deref()
        .map(str::to_owned)
        .or(query.url)
    else {
        return (StatusCode::BAD_REQUEST, "no address to pair with").into_response();
    };
    let link = PairingLink {
        url: websocket_url(&address),
        token: context.token.to_string(),
        name: query.name.filter(|name| !name.trim().is_empty()),
    }
    .to_link();
    match crate::pairing::qr_svg(&link) {
        Some(svg) => axum::Json(serde_json::json!({ "link": link, "svg": svg })).into_response(),
        None => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "the link is too long for a QR code",
        )
            .into_response(),
    }
}

/// The theme the web UI draws with, resolved by the same code as the apps,
/// so contrast, a custom accent and theme files on this machine all apply.
async fn appearance(State(context): State<AppContext>, headers: HeaderMap) -> Response {
    if !token_matches(offered_token(&headers).as_deref(), &context.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let (library, _errors) = ThemeLibrary::load(&context.themes_dir);
    let resolved = ResolvedTheme::resolve(&library, &context.hub.appearance());
    axum::Json(appearance_json(&library, &resolved)).into_response()
}

fn appearance_json(library: &ThemeLibrary, resolved: &ResolvedTheme) -> serde_json::Value {
    let p = &resolved.palette;
    let colors = [
        ("background", p.background),
        ("chrome", p.chrome),
        ("surface", p.surface),
        ("surface_hover", p.surface_hover),
        ("border", p.border),
        ("text", p.text),
        ("text_muted", p.text_muted),
        ("accent", p.accent),
        ("accent_text", p.accent_text),
        ("upload", p.upload),
        ("success", p.success),
        ("warning", p.warning),
        ("danger", p.danger),
        ("selection", p.selection),
    ]
    .into_iter()
    .map(|(name, color)| (name.to_owned(), color.to_hex().into()))
    .collect::<serde_json::Map<_, _>>();
    let font = match &resolved.font {
        Font::Bundled => serde_json::json!("bundled"),
        Font::System => serde_json::json!("system"),
        Font::Custom(name) => serde_json::json!({ "custom": name }),
    };
    serde_json::json!({
        "themes": library
            .themes()
            .iter()
            .map(|theme| serde_json::json!({ "id": theme.id, "name": theme.name }))
            .collect::<Vec<_>>(),
        "theme": resolved.id,
        "colors": colors,
        "radius": resolved.radius,
        "unit": resolved.spacing.unit,
        "row_height": resolved.spacing.row_height,
        "gap": resolved.spacing.gap,
        "font_scale": resolved.font_scale,
        "reduce_motion": resolved.reduce_motion,
        "font": font,
    })
}

async fn readyz(State(context): State<AppContext>) -> Response {
    if context.hub.is_ready() {
        "ready".into_response()
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "starting").into_response()
    }
}

pub(crate) fn offered_token(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers.get(header::AUTHORIZATION)
        && let Ok(value) = value.to_str()
        && let Some(token) = value.strip_prefix("Bearer ")
    {
        return Some(token.trim().to_owned());
    }
    headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .find_map(|protocol| protocol.trim().strip_prefix(TOKEN_SUBPROTOCOL_PREFIX))
        .map(str::to_owned)
}

pub(crate) fn token_matches(offered: Option<&str>, expected: &str) -> bool {
    offered.is_some_and(|offered| bool::from(offered.as_bytes().ct_eq(expected.as_bytes())))
}

/// Lets the web UI tell a wrong token from a daemon that's down, which a
/// failed WebSocket can't show a browser.
async fn check_token(State(context): State<AppContext>, headers: HeaderMap) -> StatusCode {
    if token_matches(offered_token(&headers).as_deref(), &context.token) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::UNAUTHORIZED
    }
}

async fn websocket(
    State(context): State<AppContext>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !token_matches(offered_token(&headers).as_deref(), &context.token) {
        return (StatusCode::UNAUTHORIZED, "wrong or missing token").into_response();
    }
    // Browsers can't set headers on a WebSocket, so only the web UI sends
    // its token as a subprotocol; the apps send a header.
    let from_browser = headers.get(header::AUTHORIZATION).is_none();
    let Some(range) = context.hub.take_range() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "too many front-ends attached",
        )
            .into_response();
    };
    // Released when the session ends, or when the upgrade never happens and
    // the closure is dropped unused.
    let range = RangeGuard {
        hub: context.hub.clone(),
        range,
    };
    upgrade
        .protocols([SUBPROTOCOL])
        .on_upgrade(move |socket| async move {
            let _web = from_browser.then(|| range.hub.attach_web());
            let kind = if from_browser {
                FrontEnd::Web
            } else {
                FrontEnd::App
            };
            let _attached = Attached::new(&range.hub, kind);
            let mut session = Session::new(range.hub.clone(), range.range);
            session.mcp = context.mcp;
            session.run(socket).await;
            drop(range);
        })
}

struct RangeGuard {
    hub: Arc<Hub>,
    range: u32,
}

impl Drop for RangeGuard {
    fn drop(&mut self) {
        self.hub.release_range(self.range);
    }
}

/// One attached front-end.
struct Session {
    hub: Arc<Hub>,
    range: u32,
    /// Users this front-end asked to browse or to see the info of. Their
    /// answers go to it alone, so other front-ends don't get tabs they
    /// never opened.
    browses: HashSet<String>,
    user_infos: HashSet<String>,
    /// Searches this front-end started and hasn't cancelled. They are
    /// cancelled when it leaves, so their late results can't reach the next
    /// front-end given the same range.
    searches: HashSet<SearchId>,
    /// Whether seekd serves MCP, which the hello tells the web UI.
    mcp: bool,
}

impl Session {
    fn new(hub: Arc<Hub>, range: u32) -> Self {
        Self {
            hub,
            range,
            browses: HashSet::new(),
            user_infos: HashSet::new(),
            searches: HashSet::new(),
            mcp: false,
        }
    }

    async fn run(mut self, socket: WebSocket) {
        // Subscribed before anything else, and checked once: a receiver made
        // after `close` counts the change as seen and would never wake.
        let mut closing = self.hub.closing();
        if *closing.borrow_and_update() {
            return;
        }
        tracing::info!(range = self.range, "a front-end attached");
        let (mut sink, mut stream) = socket.split();
        let Subscription { state, mut events } = self.hub.subscribe();
        if send(&mut sink, &self.hello(state)).await.is_err() {
            return;
        }
        let mut ping = tokio::time::interval(PING_INTERVAL);
        let mut last_heard = Instant::now();
        // Answers that take a database query arrive here, so the query
        // doesn't hold up events meanwhile.
        let (replies_tx, mut replies) = mpsc::unbounded_channel();
        loop {
            tokio::select! {
                _ = closing.changed() => {
                    let frame = axum::extract::ws::CloseFrame {
                        code: axum::extract::ws::close_code::AWAY,
                        reason: STOPPING.into(),
                    };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                    // Closing with something from the app still unread resets
                    // the connection, and on Windows the app then never sees
                    // the frame.
                    let _ = tokio::time::timeout(CLOSE_WAIT, async {
                        while let Some(Ok(_)) = stream.next().await {}
                    })
                    .await;
                    break;
                }
                message = stream.next() => {
                    let Some(Ok(message)) = message else { break };
                    last_heard = Instant::now();
                    match message {
                        Message::Text(text) => {
                            let reply = match serde_json::from_str::<ClientMessage>(&text) {
                                Ok(message) => self.client_message(message, &replies_tx),
                                Err(err) => Some(format!("seekd couldn't read that message: {err}")),
                            };
                            if let Some(text) = reply {
                                let notice = ServerMessage::Event(Event::Notice { level: NoticeLevel::Warning, text });
                                if send(&mut sink, &notice).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                event = events.recv() => {
                    let message = match event {
                        Ok(event) => {
                            if !self.wants(&event) {
                                continue;
                            }
                            ServerMessage::Event((*event).clone())
                        }
                        Err(RecvError::Lagged(missed)) => {
                            tracing::warn!(range = self.range, missed, "a front-end fell behind; sending the whole state again");
                            let subscription = self.hub.subscribe();
                            events = subscription.events;
                            self.ask_again();
                            self.hello(subscription.state)
                        }
                        Err(RecvError::Closed) => break,
                    };
                    if send(&mut sink, &message).await.is_err() {
                        break;
                    }
                }
                Some(reply) = replies.recv() => {
                    if send(&mut sink, &reply).await.is_err() {
                        break;
                    }
                }
                _ = ping.tick() => {
                    if last_heard.elapsed() > SILENCE_LIMIT {
                        tracing::info!(range = self.range, "a front-end went quiet");
                        break;
                    }
                    if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
        self.cancel_searches();
        tracing::info!(range = self.range, "a front-end detached");
    }

    fn cancel_searches(&mut self) {
        for id in self.searches.drain() {
            self.hub.send(Command::CancelSearch(id));
        }
    }

    /// A browse or user info that arrived while this front-end lagged was
    /// skipped, and the new hello doesn't carry it, so it is asked for again.
    fn ask_again(&self) {
        for username in &self.browses {
            self.hub.send(Command::BrowseUser(username.clone()));
        }
        for username in &self.user_infos {
            self.hub.send(Command::GetUserInfo(username.clone()));
        }
    }

    fn hello(&self, state: slsk_core::state::AppState) -> ServerMessage {
        ServerMessage::Hello {
            version: PROTOCOL_VERSION,
            search_range: self.range,
            state: Box::new(state),
            capabilities: Capabilities {
                store: self.hub.store().is_some(),
                mcp: self.mcp,
            },
        }
    }

    /// Handles one message from the front-end, or returns why it was
    /// refused. Answers that need the database go to `replies` later.
    fn client_message(
        &mut self,
        message: ClientMessage,
        replies: &mpsc::UnboundedSender<ServerMessage>,
    ) -> Option<String> {
        match message {
            ClientMessage::Command(command) => self.command(command),
            ClientMessage::Login {
                username,
                password,
                remember,
            } => {
                if remember {
                    self.hub.remember_account(Account {
                        username: username.clone(),
                        password: password.clone(),
                    });
                } else {
                    self.hub.forget_account();
                }
                self.command(Command::Connect { username, password })
            }
            ClientMessage::ForgetAccount => {
                self.hub.forget_account();
                None
            }
            ClientMessage::LoadHistory {
                target,
                before,
                skip,
                limit,
            } => {
                let Some(store) = self.hub.store().cloned() else {
                    return Some("This seekd keeps no chat history.".into());
                };
                let replies = replies.clone();
                tokio::spawn(async move {
                    let before = before.map(|millis| UNIX_EPOCH + Duration::from_millis(millis));
                    let (lines, more) = match store.history(&target, before, skip, limit).await {
                        Ok(history) => (history.lines, history.more),
                        Err(err) => {
                            tracing::warn!("could not read older chat: {err}");
                            let _ = replies.send(ServerMessage::Event(Event::Notice {
                                level: NoticeLevel::Warning,
                                text: "Could not load older messages from the database.".into(),
                            }));
                            // An answer still, so the front-end stops waiting
                            // and can ask again.
                            (Vec::new(), true)
                        }
                    };
                    let _ = replies.send(ServerMessage::History {
                        target,
                        lines,
                        more,
                    });
                });
                None
            }
        }
    }

    /// Passes a command to the engine, or returns why it was refused.
    fn command(&mut self, command: Command) -> Option<String> {
        match &command {
            Command::Shutdown => {
                return Some(
                    "seekd keeps running for other front-ends; stop its process to stop it.".into(),
                );
            }
            Command::Search { id, .. } if search_range(*id) != self.range => {
                return Some("That search id belongs to another front-end.".into());
            }
            Command::Search { id, .. } => {
                self.searches.insert(*id);
                self.hub.metrics().searched(Source::App);
            }
            Command::CancelSearch(id) => {
                // A search this session didn't start is someone else's, or
                // one from before a reconnect that the old session cancelled
                // when it ended. Either way it isn't passed on, and closing
                // an old tab shouldn't warn.
                if !self.searches.remove(id) {
                    return None;
                }
            }
            Command::BrowseUser(username) => {
                self.browses.insert(username.clone());
            }
            Command::GetUserInfo(username) => {
                self.user_infos.insert(username.clone());
            }
            // Logging out means not logging in again after a restart either.
            Command::Disconnect => self.hub.forget_account(),
            Command::Connect { username, .. } => self.hub.connecting_as(username),
            _ => {}
        }
        self.hub.send(command);
        None
    }

    fn wants(&mut self, event: &Event) -> bool {
        match event {
            Event::SearchResults { id, .. } => search_range(*id) == self.range,
            Event::BrowseResult { username, .. } | Event::BrowseFailed { username, .. } => {
                self.browses.remove(username)
            }
            Event::UserInfo { username, .. } | Event::UserInfoFailed { username, .. } => {
                self.user_infos.remove(username)
            }
            _ => true,
        }
    }
}

async fn send<S>(sink: &mut S, message: &ServerMessage) -> Result<(), ()>
where
    S: SinkExt<Message> + Unpin,
{
    let text = serde_json::to_string(message).map_err(|err| {
        tracing::error!("could not encode a message: {err}");
    })?;
    sink.send(Message::Text(text.into())).await.map_err(|_| ())
}

pub(crate) async fn web_ui(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if let Some(file) = WebUi::get(path).filter(|_| !path.is_empty()) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        // Vite puts a content hash in every file name under assets/.
        let cache = if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        return (
            [
                (header::CONTENT_TYPE, mime.as_ref().to_owned()),
                (header::CACHE_CONTROL, cache.to_owned()),
            ],
            file.data,
        )
            .into_response();
    }
    match WebUi::get("index.html") {
        Some(index) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned()),
                (header::CACHE_CONTROL, "no-cache".to_owned()),
            ],
            index.data,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "This seekd was built without the web UI. Build it with `npm run build` in web/ and build seekd again.",
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn the_token_comes_from_the_header_or_a_subprotocol() {
        let mut headers = HeaderMap::new();
        assert_eq!(offered_token(&headers), None);
        headers.insert(
            header::SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_static("seek.v1, seek.token.abc"),
        );
        assert_eq!(offered_token(&headers).as_deref(), Some("abc"));
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer xyz"),
        );
        assert_eq!(offered_token(&headers).as_deref(), Some("xyz"));
    }

    async fn serve(site: Site) -> std::net::SocketAddr {
        let hub = Hub::new(slsk_core::Client::detached().client);
        let router = router(hub, "secret", std::env::temp_dir(), site);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        addr
    }

    /// The status code and body of a plain HTTP/1.1 GET.
    async fn get(addr: std::net::SocketAddr, path: &str, token: Option<&str>) -> (u16, String) {
        send_request(addr, "GET", path, token, None).await
    }

    async fn post_json(
        addr: std::net::SocketAddr,
        path: &str,
        token: Option<&str>,
        body: &serde_json::Value,
    ) -> (u16, String) {
        send_request(addr, "POST", path, token, Some(body.to_string())).await
    }

    async fn send_request(
        addr: std::net::SocketAddr,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<String>,
    ) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let auth = token.map_or(String::new(), |token| {
            format!("Authorization: Bearer {token}\r\n")
        });
        let body = body.map_or(String::new(), |body| {
            format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        });
        let ending = if body.is_empty() { "\r\n" } else { "" };
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: seek\r\n{auth}Connection: close\r\n{ending}{body}"
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        let status = response[9..12].parse().unwrap();
        let body = response
            .split_once("\r\n\r\n")
            .map_or_else(String::new, |(_, body)| body.to_owned());
        (status, body)
    }

    #[tokio::test]
    async fn without_the_web_ui_only_the_api_answers() {
        let addr = serve(Site::default()).await;
        assert_eq!(get(addr, "/", None).await.0, 404);
        assert_eq!(get(addr, "/index.html", None).await.0, 404);
        assert_eq!(get(addr, "/healthz", None).await.0, 200);
        assert_eq!(get(addr, "/api/auth", Some("secret")).await.0, 204);
    }

    #[tokio::test]
    async fn push_subscriptions_need_the_token_and_an_https_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        let push = Push::open(dir.path(), None).unwrap();
        let addr = serve(Site {
            web: true,
            push: Some(push.clone()),
            ..Site::default()
        })
        .await;
        let (status, body) = get(addr, "/api/push/key", Some("secret")).await;
        assert_eq!(status, 200);
        assert!(body.contains(push.public_key()), "{body}");
        assert_eq!(get(addr, "/api/push/key", None).await.0, 401);

        let subscription = |endpoint: &str| {
            serde_json::json!({
                "endpoint": endpoint,
                "expirationTime": null,
                "keys": {
                    "p256dh": "BLn9b-VR0ca83knDNZ32dCHGyjJp-1riX9ZTN40MqV8K_LpQmLqxC_DoHvqvFXO_nGdAB4W9dogZb_sM-uV4JbY",
                    "auth": "_ordMnz7uTCmrpBTeUV4Bw",
                },
            })
        };
        let good = subscription("https://push.example.com/x");
        assert_eq!(
            post_json(addr, "/api/push/subscribe", None, &good).await.0,
            401
        );
        let plain = subscription("http://10.0.0.1/x");
        let (status, body) = post_json(addr, "/api/push/subscribe", Some("secret"), &plain).await;
        assert_eq!(status, 400, "{body}");
        let (status, body) = post_json(addr, "/api/push/subscribe", Some("secret"), &good).await;
        assert_eq!(status, 204, "{body}");
        assert_eq!(push.subscription_count(), 1);
        let forget = serde_json::json!({ "endpoint": "https://push.example.com/x" });
        let (status, _) = post_json(addr, "/api/push/unsubscribe", Some("secret"), &forget).await;
        assert_eq!(status, 204);
        assert_eq!(push.subscription_count(), 0);

        let without = serve(Site::default()).await;
        assert_eq!(get(without, "/api/push/key", Some("secret")).await.0, 404);
    }

    #[tokio::test]
    async fn the_service_worker_is_served_as_javascript_and_never_cached() {
        if WebUi::get("sw.js").is_none() {
            return;
        }
        let response = web_ui("/sw.js".parse().unwrap()).await;
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert!(
            headers[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .contains("javascript"),
            "{headers:?}"
        );
        assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
    }

    #[tokio::test]
    async fn without_mcp_its_paths_are_not_the_web_uis() {
        let addr = serve(Site {
            web: true,
            ..Site::default()
        })
        .await;
        for path in [
            "/mcp",
            "/oauth/authorize?client_id=x",
            "/oauth/consent?request=x",
            "/.well-known/oauth-authorization-server",
            "/.well-known/oauth-protected-resource/mcp",
        ] {
            assert_eq!(get(addr, path, None).await.0, 404, "{path}");
        }
    }

    #[tokio::test]
    async fn pairing_needs_the_token_and_prefers_the_public_url() {
        let addr = serve(Site {
            web: false,
            public_url: Some("https://seek.example.com".into()),
            ..Site::default()
        })
        .await;
        let path = "/api/pair?url=ws%3A%2F%2F10.0.0.2%3A2280%2Fapi%2Fws&name=NAS";
        assert_eq!(get(addr, path, None).await.0, 401);
        let (status, body) = get(addr, path, Some("secret")).await;
        assert_eq!(status, 200);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        let link = PairingLink::parse(body["link"].as_str().unwrap()).unwrap();
        assert_eq!(link.url, "wss://seek.example.com/api/ws");
        assert_eq!(link.token, "secret");
        assert_eq!(link.name.as_deref(), Some("NAS"));
        assert!(body["svg"].as_str().unwrap().contains("<svg"));

        let addr = serve(Site::default()).await;
        let (_, body) = get(addr, path, Some("secret")).await;
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        let link = PairingLink::parse(body["link"].as_str().unwrap()).unwrap();
        assert_eq!(link.url, "ws://10.0.0.2:2280/api/ws");
    }

    #[test]
    fn answers_go_to_the_front_end_that_asked() {
        use slsk_core::api::SharedFolder;
        use slsk_core::remote::SEARCH_IDS_PER_RANGE;

        let hub = Hub::new(slsk_core::Client::detached().client);
        let mut session = Session::new(hub, 2);
        let results = |id| Event::SearchResults {
            id: SearchId(id),
            results: Vec::new(),
        };
        assert!(session.wants(&results(2 * SEARCH_IDS_PER_RANGE + 5)));
        assert!(!session.wants(&results(3 * SEARCH_IDS_PER_RANGE + 5)));

        let browse = Event::BrowseResult {
            username: "bob".into(),
            folders: Vec::<SharedFolder>::new(),
        };
        assert!(!session.wants(&browse));
        assert_eq!(session.command(Command::BrowseUser("bob".into())), None);
        assert!(session.wants(&browse));
        assert!(!session.wants(&browse), "only the answer to one request");
        assert!(session.command(Command::Shutdown).is_some());
    }

    #[test]
    fn without_a_store_a_login_is_a_plain_connect_and_history_is_refused() {
        let detached = slsk_core::Client::detached();
        let mut commands = detached.commands;
        let mut session = Session::new(Hub::new(detached.client), 1);
        let (replies, _) = mpsc::unbounded_channel();
        let login = ClientMessage::Login {
            username: "me".into(),
            password: "pw".into(),
            remember: true,
        };
        assert_eq!(session.client_message(login, &replies), None);
        assert_eq!(
            commands.try_recv().ok(),
            Some(Command::Connect {
                username: "me".into(),
                password: "pw".into()
            })
        );
        let history = ClientMessage::LoadHistory {
            target: slsk_core::remote::ChatTarget::Room("jazz".into()),
            before: None,
            skip: 0,
            limit: 50,
        };
        assert!(session.client_message(history, &replies).is_some());
        let ServerMessage::Hello { capabilities, .. } =
            session.hello(slsk_core::state::AppState::default())
        else {
            panic!("not a hello");
        };
        assert!(!capabilities.store);
    }

    #[test]
    fn a_front_end_that_leaves_has_its_searches_cancelled() {
        use slsk_core::remote::SEARCH_IDS_PER_RANGE;

        let detached = slsk_core::Client::detached();
        let mut commands = detached.commands;
        let mut session = Session::new(Hub::new(detached.client), 1);
        let kept = SearchId(SEARCH_IDS_PER_RANGE + 1);
        let cancelled = SearchId(SEARCH_IDS_PER_RANGE + 2);
        for id in [kept, cancelled] {
            assert_eq!(
                session.command(Command::Search {
                    id,
                    query: "air".into()
                }),
                None
            );
        }
        assert_eq!(session.command(Command::CancelSearch(cancelled)), None);
        assert_eq!(session.command(Command::CancelSearch(SearchId(1))), None);
        session.cancel_searches();
        let mut sent = Vec::new();
        while let Ok(command) = commands.try_recv() {
            sent.push(command);
        }
        assert_eq!(sent.last(), Some(&Command::CancelSearch(kept)));
        assert_eq!(
            sent.iter()
                .filter(|command| matches!(command, Command::CancelSearch(_)))
                .count(),
            2
        );
    }

    #[test]
    fn closing_a_search_from_before_a_reconnect_is_quiet() {
        use slsk_core::remote::SEARCH_IDS_PER_RANGE;

        let detached = slsk_core::Client::detached();
        let mut commands = detached.commands;
        let mut session = Session::new(Hub::new(detached.client), 1);
        let old = SearchId(SEARCH_IDS_PER_RANGE + 7);
        assert_eq!(session.command(Command::CancelSearch(old)), None);
        assert!(commands.try_recv().is_err(), "the old session cancelled it");
    }

    #[test]
    fn unanswered_user_info_reaches_only_the_front_end_that_asked() {
        let detached = slsk_core::Client::detached();
        let mut session = Session::new(Hub::new(detached.client), 1);
        let failed = Event::UserInfoFailed {
            username: "eve".into(),
            reason: "offline".into(),
        };
        assert!(!session.wants(&failed));
        session.command(Command::GetUserInfo("eve".into()));
        assert!(session.wants(&failed));
        assert!(!session.wants(&failed));
    }

    #[test]
    fn a_front_end_that_lagged_asks_again_for_what_it_waits_on() {
        let detached = slsk_core::Client::detached();
        let mut commands = detached.commands;
        let mut session = Session::new(Hub::new(detached.client), 1);
        session.command(Command::BrowseUser("bob".into()));
        session.command(Command::GetUserInfo("eve".into()));
        while commands.try_recv().is_ok() {}
        session.ask_again();
        assert_eq!(
            commands.try_recv().ok(),
            Some(Command::BrowseUser("bob".into()))
        );
        assert_eq!(
            commands.try_recv().ok(),
            Some(Command::GetUserInfo("eve".into()))
        );
    }

    #[test]
    fn the_appearance_carries_the_resolved_palette() {
        use slsk_config::settings::{Appearance, Contrast};

        let library = ThemeLibrary::load(std::path::Path::new("/nonexistent")).0;
        let appearance = Appearance {
            accent: Some(slsk_config::theme::Color::parse("#ff0000").unwrap()),
            contrast: Contrast::High,
            ..Appearance::default()
        };
        let resolved = ResolvedTheme::resolve(&library, &appearance);
        let json = appearance_json(&library, &resolved);
        assert_eq!(json["colors"]["accent"], "#ff0000");
        assert_eq!(json["theme"], "dark");
        assert_eq!(json["font"], "bundled");
        assert!(json["themes"].as_array().unwrap().len() >= 5);
    }

    #[test]
    fn tokens_must_match_exactly() {
        assert!(token_matches(Some("abc"), "abc"));
        assert!(!token_matches(Some("abd"), "abc"));
        assert!(!token_matches(Some("ab"), "abc"));
        assert!(!token_matches(None, "abc"));
    }
}
