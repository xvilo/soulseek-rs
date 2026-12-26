//! `seekd`: the Seek engine without a window. It serves the engine over a
//! WebSocket to the web UI it embeds, and to the terminal and desktop apps
//! started with `--remote`. See `docs/hosting.md`.

mod http;
mod hub;
mod lidarr;
#[cfg(feature = "postgres")]
mod mcp;
mod metrics;
#[cfg(feature = "postgres")]
pub mod oauth;
pub mod options;
pub mod pairing;
mod private_file;
pub mod push;
mod search;
pub mod store;

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use slsk_config::instance::{InstanceLock, LockError};
use slsk_config::paths::Paths;
use slsk_core::EngineConfig;
use slsk_core::api::Command;
use slsk_core::remote::{LocalDaemon, WEBSOCKET_PATH};
use slsk_model::pairing::{PairingLink, websocket_url};
use thiserror::Error;
use tokio::net::TcpListener;

pub use hub::{Hub, Status};
pub use options::Options;
use store::{Account, Restored, Store, StoreError};

/// The release this seekd was built as: the tag CI builds from, otherwise
/// the crate version.
pub const VERSION: &str = match option_env!("SEEK_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// Long enough for the engine to save the download queue and release the
/// router port mapping. Kubernetes waits 30 s by default before it kills.
const ENGINE_STOP_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the last chat lines may take to reach the database at stop.
const STORE_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// The shortest secret key accepted. HKDF stretches it into the key, but
/// can't add guesses an attacker would need.
const MIN_SECRET_KEY: usize = 16;
const MIN_LIDARR_KEY: usize = 16;

#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("could not find a home folder; set --data-dir or SEEK_HOME")]
    NoHome,
    #[error("could not create the data folders: {0}")]
    Folders(std::io::Error),
    #[error("another Seek already uses {0}")]
    AlreadyRunning(String),
    #[error("could not take the lock file: {0}")]
    Lock(std::io::Error),
    #[error("could not read {0}: {1}")]
    ReadFile(String, std::io::Error),
    #[error(
        "seekd listens on {0}, which other machines can reach, so it needs a token: set SEEK_TOKEN or SEEK_TOKEN_FILE"
    )]
    TokenRequired(SocketAddr),
    #[error("the token is empty")]
    EmptyToken,
    #[error(
        "the token may only hold letters, digits and !#$%&'*+-.^_`|~, since the web UI sends it in a WebSocket header"
    )]
    TokenCharacters,
    #[error("SEEK_USERNAME and a password (SEEK_PASSWORD or SEEK_PASSWORD_FILE) go together")]
    HalfCredentials,
    #[error("could not listen on {0}: {1}")]
    Listen(SocketAddr, std::io::Error),
    #[error(
        "a database needs a secret key to encrypt the saved login with: set SEEK_SECRET_KEY or SEEK_SECRET_KEY_FILE"
    )]
    SecretKeyRequired,
    #[error(
        "the secret key must be at least {MIN_SECRET_KEY} characters; `openssl rand -hex 32` makes a good one"
    )]
    ShortSecretKey,
    #[error("could not open the database: {0}")]
    Database(StoreError),
    #[error("--mcp keeps the apps it lets in in the database, so it needs --database-url")]
    McpNeedsDatabase,
    #[error(
        "--mcp needs --public-url, the https:// address apps reach seekd at, to send them back to"
    )]
    McpNeedsPublicUrl,
    #[error("--mcp needs the web UI, which shows the consent screen; drop --no-web")]
    McpNeedsWeb,
    #[error("--public-url {0}")]
    PublicUrl(String),
    #[error("this seekd was built without MCP support (the `postgres` feature)")]
    McpUnsupported,
    #[error(
        "the key for Lidarr must be at least {MIN_LIDARR_KEY} characters; `openssl rand -hex 32` makes a good one"
    )]
    ShortLidarrKey,
    #[error(
        "the key for Lidarr may only hold letters, digits and -._~, since Lidarr sends it in web addresses"
    )]
    LidarrKeyCharacters,
    #[error("the key for Lidarr must not be seekd's token, which opens everything")]
    LidarrKeyIsToken,
    #[error("the engine stopped on its own")]
    EngineStopped,
    #[error(
        "no seekd runs with {0}, so there's no token to pair with; start seekd, or pass --token and --public-url"
    )]
    NothingToPair(String),
}

/// A daemon that is listening. Dropping it doesn't stop it; call
/// [`Running::stop`] or let [`Running::wait`] return.
pub struct Running {
    pub addr: SocketAddr,
    /// Where `/metrics` is, when asked for.
    pub metrics_addr: Option<SocketAddr>,
    pub token: String,
    /// Whether `daemon.json` could be written, so a made-up token can be
    /// found there.
    pub daemon_file_written: bool,
    hub: Arc<Hub>,
    server: tokio::task::JoinHandle<()>,
    engine: tokio::task::JoinHandle<()>,
    paths: Paths,
    _lock: InstanceLock,
}

impl Running {
    #[must_use]
    pub fn status(&self) -> Status {
        self.hub.status()
    }

    /// For watching the status after [`Running::wait`] has taken `self`.
    #[must_use]
    pub fn hub(&self) -> Arc<Hub> {
        self.hub.clone()
    }

    /// Where local apps find this seekd's address and token.
    #[must_use]
    pub fn daemon_file(&self) -> std::path::PathBuf {
        LocalDaemon::file(&self.paths)
    }
}

/// Web push is a convenience: a push file seekd can't read leaves it off
/// rather than stopping seekd.
fn open_push(data_dir: &Path, public_url: Option<&str>, hub: &Arc<Hub>) -> Option<Arc<push::Push>> {
    match push::Push::open(data_dir, public_url) {
        Ok(push) => {
            tokio::spawn(push.clone().run(hub.clone()));
            Some(push)
        }
        Err(err) => {
            tracing::warn!("web push is off: {err}");
            None
        }
    }
}

async fn listen(address: SocketAddr) -> Result<(TcpListener, SocketAddr), DaemonError> {
    let failed = |err| DaemonError::Listen(address, err);
    let listener = TcpListener::bind(address).await.map_err(failed)?;
    let bound = listener.local_addr().map_err(failed)?;
    Ok((listener, bound))
}

/// Starts the engine and the HTTP server. Returns once both are up.
pub async fn start(options: &Options, engine_config: EngineConfig) -> Result<Running, DaemonError> {
    let paths = paths_for(options)?;
    paths.ensure_dirs().map_err(DaemonError::Folders)?;
    let lock = InstanceLock::acquire(&paths).map_err(|err| match err {
        LockError::AlreadyRunning => {
            DaemonError::AlreadyRunning(paths.data_dir.display().to_string())
        }
        LockError::Io(err) => DaemonError::Lock(err),
    })?;
    let token = resolve_token(options)?;
    let credentials = resolve_credentials(options)?;
    let database = resolve_database(options)?;
    let mcp = resolve_mcp(options, database.is_some())?;
    let lidarr_key = resolve_lidarr_key(options, &token)?;

    let (listener, addr) = listen(options.listen).await?;
    let metrics_listener = match options.metrics_listen {
        Some(address) => Some(listen(address).await?),
        None => None,
    };
    let engine_stats = engine_config.stats.clone();

    let store = match database {
        Some((url, secret)) => Some(open_store(&url, &secret).await?),
        None => None,
    };

    let (client, events) = slsk_core::start_engine_with(paths.clone(), engine_config);
    let (hub, saved_account) = match store {
        Some((store, mut restored)) => {
            let hub = Hub::with_store(client, store, &restored);
            (hub, restored.account.take())
        }
        None => (Hub::new(client), None),
    };
    let lidarr = lidarr_key.map(|key| {
        let jobs = lidarr::Jobs::open(&paths.data_dir);
        tokio::spawn(jobs.clone().run(hub.clone(), hub.events()));
        let search_wait = Duration::from_secs(options.lidarr_search_seconds);
        lidarr::routes(hub.clone(), &key, jobs, search_wait)
    });
    let metrics_addr = metrics_listener.map(|(listener, addr)| {
        tokio::spawn(metrics::serve(listener, hub.clone(), engine_stats));
        tracing::info!("seekd serves metrics on http://{addr}/metrics");
        addr
    });
    let engine = tokio::spawn(hub.clone().run(events));
    tokio::spawn(prepare_engine(
        hub.clone(),
        options.clone(),
        credentials,
        saved_account,
    ));

    let push = if options.serves_web() {
        open_push(&paths.data_dir, options.public_url.as_deref(), &hub)
    } else {
        None
    };
    let site = http::Site {
        web: options.serves_web(),
        public_url: options.public_url.clone(),
        mcp,
        push,
        lidarr,
    };
    let router = http::router(hub.clone(), &token, paths.themes_dir(), site);
    let mut closing = hub.closing();
    let server = tokio::spawn(async move {
        let shutdown = async move {
            let _ = closing.wait_for(|closing| *closing).await;
        };
        if let Err(err) = axum::serve(listener, router)
            .with_graceful_shutdown(shutdown)
            .await
        {
            tracing::error!("the HTTP server stopped: {err}");
        }
    });

    let local = LocalDaemon {
        url: format!("ws://{}{WEBSOCKET_PATH}", reachable_locally(addr)),
        token: token.clone(),
        pid: std::process::id(),
    };
    let daemon_file_written = match local.write(&paths) {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!(
                "could not write {}: {err}",
                LocalDaemon::file(&paths).display()
            );
            false
        }
    };
    tracing::info!("seekd listens on http://{addr}");

    Ok(Running {
        daemon_file_written,
        addr,
        metrics_addr,
        token,
        hub,
        server,
        engine,
        paths,
        _lock: lock,
    })
}

impl Running {
    /// Runs until `signal` resolves or the engine stops by itself, then
    /// stops cleanly.
    pub async fn wait(mut self, signal: impl Future<Output = ()>) -> Result<(), DaemonError> {
        let engine_stopped = tokio::select! {
            () = signal => false,
            _ = &mut self.engine => true,
        };
        self.stop().await;
        if engine_stopped {
            Err(DaemonError::EngineStopped)
        } else {
            Ok(())
        }
    }

    /// Detaches every front-end, stops the server, and lets the engine save
    /// its state.
    pub async fn stop(self) {
        tracing::info!("seekd is stopping");
        self.hub.close();
        let _ = self.server.await;
        let client = self.hub.client().clone();
        let saved = tokio::task::spawn_blocking(move || client.shutdown(ENGINE_STOP_TIMEOUT))
            .await
            .unwrap_or(false);
        if !saved {
            tracing::warn!("the engine didn't finish saving the download queue in time");
        }
        if let Some(store) = self.hub.store()
            && tokio::time::timeout(STORE_CLOSE_TIMEOUT, store.close())
                .await
                .is_err()
        {
            tracing::warn!("the database didn't take the last changes in time");
        }
        LocalDaemon::remove(&self.paths);
    }
}

/// The data folders these options point at.
pub fn paths_for(options: &Options) -> Result<Paths, DaemonError> {
    match &options.data_dir {
        Some(dir) => Ok(Paths::under(dir)),
        None => Paths::platform().ok_or(DaemonError::NoHome),
    }
}

/// The pairing link for the seekd these options describe: its token and
/// public URL when given, otherwise what the running seekd with the same
/// data folder wrote to `daemon.json`.
pub fn pairing_link(options: &Options, name: Option<String>) -> Result<PairingLink, DaemonError> {
    let paths = paths_for(options)?;
    let running = LocalDaemon::read(&paths);
    let token = match (&options.token, &options.token_file) {
        (None, None) => running.as_ref().map(|daemon| daemon.token.clone()),
        _ => Some(resolve_token(options)?),
    };
    let url = options
        .public_url
        .as_deref()
        .map(websocket_url)
        .or_else(|| running.as_ref().map(|daemon| daemon.url.clone()));
    match (url, token) {
        (Some(url), Some(token)) => Ok(PairingLink { url, token, name }),
        _ => Err(DaemonError::NothingToPair(
            paths.data_dir.display().to_string(),
        )),
    }
}

/// The address a front-end on this machine connects to.
fn reachable_locally(addr: SocketAddr) -> SocketAddr {
    if addr.ip().is_unspecified() {
        SocketAddr::from((Ipv4Addr::LOCALHOST, addr.port()))
    } else {
        addr
    }
}

fn read_secret(path: &Path) -> Result<String, DaemonError> {
    std::fs::read_to_string(path)
        .map(|text| text.trim_end_matches(['\r', '\n']).to_owned())
        .map_err(|err| DaemonError::ReadFile(path.display().to_string(), err))
}

fn resolve_token(options: &Options) -> Result<String, DaemonError> {
    let token = match (&options.token, &options.token_file) {
        (Some(token), _) => Some(token.trim().to_owned()),
        (None, Some(path)) => Some(read_secret(path)?.trim().to_owned()),
        (None, None) => None,
    };
    match token {
        Some(token) if token.is_empty() => Err(DaemonError::EmptyToken),
        Some(token) if !token.chars().all(is_header_token_char) => {
            Err(DaemonError::TokenCharacters)
        }
        Some(token) => Ok(token),
        None if options.listen.ip().is_loopback() => Ok(random_token()),
        None => Err(DaemonError::TokenRequired(options.listen)),
    }
}

/// The characters RFC 9110 allows in a header token, which is what a
/// WebSocket subprotocol must be.
fn is_header_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
}

fn random_token() -> String {
    use std::fmt::Write;
    let bytes: [u8; 24] = rand::random();
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

fn resolve_credentials(options: &Options) -> Result<Option<(String, String)>, DaemonError> {
    let password = match (&options.password, &options.password_file) {
        (Some(password), _) => Some(password.clone()),
        (None, Some(path)) => Some(read_secret(path)?),
        (None, None) => None,
    };
    // An empty variable, as compose files and charts tend to leave, means
    // "not set".
    let password = password.filter(|password| !password.is_empty());
    let username = options.username.as_ref().filter(|name| !name.is_empty());
    match (username, password) {
        (Some(username), Some(password)) => Ok(Some((username.clone(), password))),
        (None, None) => Ok(None),
        _ => Err(DaemonError::HalfCredentials),
    }
}

/// The database URL and the secret key, or `None` without a database.
fn resolve_database(options: &Options) -> Result<Option<(String, String)>, DaemonError> {
    let url = match (&options.database_url, &options.database_url_file) {
        (Some(url), _) => Some(url.trim().to_owned()),
        (None, Some(path)) => Some(read_secret(path)?.trim().to_owned()),
        (None, None) => None,
    };
    let Some(url) = url.filter(|url| !url.is_empty()) else {
        return Ok(None);
    };
    let secret = match (&options.secret_key, &options.secret_key_file) {
        (Some(secret), _) => Some(secret.trim().to_owned()),
        (None, Some(path)) => Some(read_secret(path)?.trim().to_owned()),
        (None, None) => None,
    };
    match secret.filter(|secret| !secret.is_empty()) {
        None => Err(DaemonError::SecretKeyRequired),
        Some(secret) if secret.chars().count() < MIN_SECRET_KEY => Err(DaemonError::ShortSecretKey),
        Some(secret) => Ok(Some((url, secret))),
    }
}

/// The key Lidarr sends, or `None` when it isn't let in.
fn resolve_lidarr_key(options: &Options, token: &str) -> Result<Option<String>, DaemonError> {
    let key = match (&options.lidarr_api_key, &options.lidarr_api_key_file) {
        (Some(key), _) => Some(key.trim().to_owned()),
        (None, Some(path)) => Some(read_secret(path)?.trim().to_owned()),
        (None, None) => None,
    };
    let Some(key) = key.filter(|key| !key.is_empty()) else {
        return Ok(None);
    };
    if key == token {
        return Err(DaemonError::LidarrKeyIsToken);
    }
    if !key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c))
    {
        return Err(DaemonError::LidarrKeyCharacters);
    }
    if key.len() < MIN_LIDARR_KEY {
        return Err(DaemonError::ShortLidarrKey);
    }
    Ok(Some(key))
}

/// The public URL MCP and OAuth answer for, or `None` without `--mcp`.
fn resolve_mcp(options: &Options, database: bool) -> Result<Option<http::Mcp>, DaemonError> {
    if !options.mcp {
        return Ok(None);
    }
    if !database {
        return Err(DaemonError::McpNeedsDatabase);
    }
    if !options.serves_web() {
        return Err(DaemonError::McpNeedsWeb);
    }
    let Some(public_url) = options
        .public_url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
    else {
        return Err(DaemonError::McpNeedsPublicUrl);
    };
    #[cfg(feature = "postgres")]
    {
        oauth::PublicUrl::parse(public_url)
            .map(Some)
            .map_err(DaemonError::PublicUrl)
    }
    #[cfg(not(feature = "postgres"))]
    {
        let _ = public_url;
        Err(DaemonError::McpUnsupported)
    }
}

async fn open_store(url: &str, secret: &str) -> Result<(Store, Restored), DaemonError> {
    let store = Store::open(url, secret)
        .await
        .map_err(DaemonError::Database)?;
    tracing::info!("keeping chat and rooms in the database");
    let restored = store.restore().await.unwrap_or_else(|err| {
        tracing::warn!("could not read the chat and rooms kept in the database: {err}");
        Restored::default()
    });
    Ok((store, restored))
}

/// Applies the settings overrides once the engine has loaded its settings,
/// then logs in: with the account seekd was given, else with the one saved
/// in the database, else not until a front-end does.
async fn prepare_engine(
    hub: Arc<Hub>,
    options: Options,
    credentials: Option<(String, String)>,
    saved_account: Option<Account>,
) {
    let mut ready = hub.ready();
    if ready.wait_for(|ready| *ready).await.is_err() {
        return;
    }
    let settings = hub.subscribe().state.settings.unwrap_or_default();
    if let Some(changed) = options.override_settings(&settings) {
        tracing::info!("applying settings from the command line and environment");
        hub.send(Command::UpdateSettings(Box::new(changed)));
    }
    if let Some((username, password)) = credentials {
        tracing::info!(username, "logging in");
        hub.send(Command::Connect { username, password });
    } else if let Some(Account { username, password }) = saved_account {
        // A front-end may have logged out, or in as someone else, while the
        // engine was starting.
        if hub.saved_username().as_deref() != Some(username.as_str()) {
            return;
        }
        tracing::info!(username, "logging in with the login saved in the database");
        hub.send(Command::Connect { username, password });
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    fn parse(args: &[&str]) -> Options {
        Options::try_parse_from(std::iter::once("seekd").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn a_token_is_made_up_only_on_loopback() {
        assert_eq!(resolve_token(&parse(&[])).unwrap().len(), 48);
        assert!(matches!(
            resolve_token(&parse(&["--listen", "0.0.0.0:2280"])),
            Err(DaemonError::TokenRequired(_))
        ));
        assert_eq!(
            resolve_token(&parse(&["--listen", "0.0.0.0:2280", "--token", "abc"])).unwrap(),
            "abc"
        );
        assert!(matches!(
            resolve_token(&parse(&["--token", " "])),
            Err(DaemonError::EmptyToken)
        ));
        assert!(matches!(
            resolve_token(&parse(&["--token", "base64/with=="])),
            Err(DaemonError::TokenCharacters)
        ));
    }

    #[test]
    fn secrets_come_from_files_without_the_newline() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("password");
        std::fs::write(&file, "hunter2\n").unwrap();
        let options = parse(&[
            "--username",
            "me",
            "--password-file",
            file.to_str().unwrap(),
        ]);
        assert_eq!(
            resolve_credentials(&options).unwrap(),
            Some(("me".into(), "hunter2".into()))
        );
        assert!(matches!(
            resolve_credentials(&parse(&["--username", "me"])),
            Err(DaemonError::HalfCredentials)
        ));
        assert_eq!(
            resolve_credentials(&parse(&["--username", "", "--password", ""])).unwrap(),
            None
        );
    }

    #[test]
    fn a_database_needs_a_long_enough_secret_key() {
        assert_eq!(resolve_database(&parse(&[])).unwrap(), None);
        assert_eq!(
            resolve_database(&parse(&["--database-url", " ", "--secret-key", "x"])).unwrap(),
            None,
            "an empty URL means no database"
        );
        assert!(matches!(
            resolve_database(&parse(&["--database-url", "postgres://db/seek"])),
            Err(DaemonError::SecretKeyRequired)
        ));
        assert!(matches!(
            resolve_database(&parse(&[
                "--database-url",
                "postgres://db/seek",
                "--secret-key",
                "short"
            ])),
            Err(DaemonError::ShortSecretKey)
        ));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key");
        std::fs::write(&file, "0123456789abcdef0123\n").unwrap();
        assert_eq!(
            resolve_database(&parse(&[
                "--database-url",
                "postgres://db/seek",
                "--secret-key-file",
                file.to_str().unwrap()
            ]))
            .unwrap(),
            Some(("postgres://db/seek".into(), "0123456789abcdef0123".into()))
        );
    }

    #[cfg(feature = "postgres")]
    #[test]
    fn mcp_needs_a_database_a_public_url_and_the_web_ui() {
        assert!(resolve_mcp(&parse(&[]), false).unwrap().is_none());
        assert!(matches!(
            resolve_mcp(
                &parse(&["--mcp", "--public-url", "https://seek.example.com"]),
                false
            ),
            Err(DaemonError::McpNeedsDatabase)
        ));
        assert!(matches!(
            resolve_mcp(&parse(&["--mcp"]), true),
            Err(DaemonError::McpNeedsPublicUrl)
        ));
        assert!(matches!(
            resolve_mcp(
                &parse(&[
                    "--mcp",
                    "--no-web",
                    "--public-url",
                    "https://seek.example.com"
                ]),
                true
            ),
            Err(DaemonError::McpNeedsWeb)
        ));
        assert!(matches!(
            resolve_mcp(
                &parse(&["--mcp", "--public-url", "http://seek.example.com"]),
                true
            ),
            Err(DaemonError::PublicUrl(_))
        ));
        let public = resolve_mcp(
            &parse(&["--mcp", "--public-url", "https://seek.example.com/"]),
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(public.issuer(), "https://seek.example.com");
    }

    #[test]
    fn local_front_ends_use_loopback() {
        assert_eq!(
            reachable_locally("0.0.0.0:80".parse().unwrap()),
            "127.0.0.1:80".parse().unwrap()
        );
    }

    #[test]
    fn the_key_for_lidarr_comes_from_the_flag_or_a_file_and_must_be_usable() {
        let resolve = |args: &[&str]| {
            let options =
                Options::try_parse_from(std::iter::once("seekd").chain(args.iter().copied()))
                    .unwrap();
            resolve_lidarr_key(&options, "the-token-of-seekd")
        };
        assert!(matches!(resolve(&[]), Ok(None)));
        assert!(matches!(resolve(&["--lidarr-api-key", " "]), Ok(None)));
        let key = resolve(&["--lidarr-api-key", "0123456789abcdef"]);
        assert_eq!(key.unwrap().as_deref(), Some("0123456789abcdef"));

        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "fedcba9876543210\n").unwrap();
        let key = resolve(&["--lidarr-api-key-file", file.path().to_str().unwrap()]);
        assert_eq!(key.unwrap().as_deref(), Some("fedcba9876543210"));

        assert!(matches!(
            resolve(&["--lidarr-api-key", "short"]),
            Err(DaemonError::ShortLidarrKey)
        ));
        assert!(matches!(
            resolve(&["--lidarr-api-key", "0123456789abcdef&t=x"]),
            Err(DaemonError::LidarrKeyCharacters)
        ));
        assert!(matches!(
            resolve(&["--lidarr-api-key", "the-token-of-seekd"]),
            Err(DaemonError::LidarrKeyIsToken)
        ));
    }
}
