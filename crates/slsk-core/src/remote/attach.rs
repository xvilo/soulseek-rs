//! How a front-end decides whether to run its own engine or attach to a
//! daemon: `--remote` names one; otherwise it runs its own, unless a local
//! `seekd` already holds the data folder, in which case it attaches to that.

use slsk_config::instance::{InstanceLock, LockError};
use slsk_config::paths::Paths;
use thiserror::Error;

use super::{LocalDaemon, RemoteError};
use crate::client::{Client, EventReceiver};

/// A daemon named on the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTarget {
    pub url: String,
    pub token: Option<String>,
}

impl RemoteTarget {
    /// Reads `--remote <url>` and `--token <token>` from `args` (without the
    /// program name). The token can also come from `SEEK_TOKEN`.
    pub fn from_args(
        args: impl IntoIterator<Item = String>,
        env_token: Option<String>,
    ) -> Result<Option<Self>, String> {
        let mut url = None;
        let mut token = None;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
                None => (arg, None),
            };
            let slot = match name.as_str() {
                "--remote" => &mut url,
                "--token" => &mut token,
                _ => continue,
            };
            let value = inline
                .or_else(|| args.next())
                .ok_or_else(|| format!("{name} needs a value"))?;
            *slot = Some(value);
        }
        // SEEK_TOKEN alone is fine: seekd reads it too, and the app then
        // finds a local seekd through daemon.json.
        match (url, token) {
            (Some(url), token) => Ok(Some(Self {
                url,
                token: token.or(env_token),
            })),
            (None, Some(_)) => Err("--token only makes sense with --remote".into()),
            (None, None) => Ok(None),
        }
    }
}

/// What a front-end runs against.
pub struct Session {
    pub client: Client,
    pub events: EventReceiver,
    /// Held while the front-end runs its own engine.
    pub lock: Option<InstanceLock>,
    /// The daemon's URL when attached to one.
    pub remote: Option<String>,
}

impl Session {
    /// True when attached to a daemon on another machine, whose download
    /// and share folders this machine can't open or pick.
    #[must_use]
    pub fn paths_are_elsewhere(&self) -> bool {
        self.remote
            .as_deref()
            .is_some_and(|url| !is_loopback_url(url))
    }
}

fn is_loopback_url(url: &str) -> bool {
    let Ok(uri) = url.parse::<tokio_tungstenite::tungstenite::http::Uri>() else {
        return false;
    };
    let Some(host) = uri.host() else { return false };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[derive(Debug, Error)]
pub enum AttachError {
    #[error("Seek is already running")]
    AlreadyRunning,
    #[error("could not create the lock file: {0}")]
    Lock(std::io::Error),
    #[error("could not attach to {url}: {error}")]
    Remote { url: String, error: RemoteError },
}

/// Attaches to `target` if given. Otherwise takes the data folder and
/// starts an engine, or attaches to the local daemon that already has it.
pub fn start_or_attach(
    paths: &Paths,
    target: Option<RemoteTarget>,
) -> Result<Session, AttachError> {
    if let Some(target) = target {
        return attach(target.url, target.token.as_deref());
    }
    match InstanceLock::acquire(paths) {
        Ok(lock) => {
            let (client, events) = Client::start(paths.clone());
            Ok(Session {
                client,
                events,
                lock: Some(lock),
                remote: None,
            })
        }
        Err(LockError::AlreadyRunning) => {
            let daemon = LocalDaemon::read(paths).ok_or(AttachError::AlreadyRunning)?;
            // daemon.json can outlive a daemon that crashed while another
            // app took the folder; then the attempt fails and the app is
            // simply already running.
            attach(daemon.url, Some(&daemon.token)).map_err(|_| AttachError::AlreadyRunning)
        }
        Err(LockError::Io(err)) => Err(AttachError::Lock(err)),
    }
}

fn attach(url: String, token: Option<&str>) -> Result<Session, AttachError> {
    match Client::connect_remote(&url, token) {
        Ok((client, events)) => Ok(Session {
            client,
            events,
            lock: None,
            remote: Some(url),
        }),
        Err(error) => Err(AttachError::Remote { url, error }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_on_loopback_shares_this_machines_folders() {
        for url in [
            "ws://127.0.0.1:2280/api/ws",
            "ws://localhost:2280/api/ws",
            "ws://[::1]:2280/api/ws",
        ] {
            assert!(is_loopback_url(url), "{url}");
        }
        for url in [
            "wss://seek.example.com/api/ws",
            "ws://192.168.1.20:8080/api/ws",
            "nonsense",
        ] {
            assert!(!is_loopback_url(url), "{url}");
        }
    }

    fn parse(args: &[&str], env: Option<&str>) -> Result<Option<RemoteTarget>, String> {
        RemoteTarget::from_args(
            args.iter().map(|arg| (*arg).to_owned()),
            env.map(str::to_owned),
        )
    }

    #[test]
    fn remote_flags_are_read() {
        assert_eq!(parse(&["--demo"], None), Ok(None));
        assert_eq!(
            parse(&["--remote", "ws://h/api/ws", "--token=t"], None),
            Ok(Some(RemoteTarget {
                url: "ws://h/api/ws".into(),
                token: Some("t".into())
            }))
        );
        assert_eq!(
            parse(&["--remote=ws://h/api/ws"], Some("env")),
            Ok(Some(RemoteTarget {
                url: "ws://h/api/ws".into(),
                token: Some("env".into())
            }))
        );
        assert!(parse(&["--remote"], None).is_err());
        assert_eq!(parse(&[], Some("env")), Ok(None));
        assert!(parse(&["--token", "t"], None).is_err());
    }

    #[test]
    fn without_a_daemon_the_app_runs_its_own_engine_once() {
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::under(root.path());
        paths.ensure_dirs().unwrap();
        // Keeps the engine off the router and off the usual port.
        let mut settings = slsk_config::settings::Settings::default_for(&paths);
        settings.network.port_mapping = false;
        settings.network.listen_port = 0;
        settings.save(&paths).unwrap();
        let first = start_or_attach(&paths, None).unwrap();
        assert!(first.lock.is_some());
        assert!(matches!(
            start_or_attach(&paths, None),
            Err(AttachError::AlreadyRunning)
        ));
        assert!(first.client.shutdown(std::time::Duration::from_secs(5)));
    }
}
