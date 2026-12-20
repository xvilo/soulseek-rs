//! How a front-end decides whether to run its own engine or attach to a
//! daemon: `--remote` names one; otherwise it runs its own, unless a local
//! `seekd` already holds the data folder, in which case it attaches to that.

use slsk_config::instance::{InstanceLock, LockError};
use slsk_config::paths::Paths;
use thiserror::Error;

use std::path::Path;

use super::spawn::spawn_seekd;
use super::{LocalDaemon, RemoteError};
use crate::{Client, EventReceiver};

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
    /// Attached to the daemon `daemon.json` named, on this machine.
    pub found_locally: bool,
}

impl Session {
    /// True when attached with `--remote`, where the daemon's download and
    /// share folders may be on another machine even behind a loopback
    /// address (an SSH tunnel, a container port). A daemon found through
    /// `daemon.json` shares this machine's folders.
    #[must_use]
    pub fn paths_are_elsewhere(&self) -> bool {
        self.remote.is_some() && !self.found_locally
    }
}

#[derive(Debug, Error)]
pub enum AttachError {
    #[error("Seek is already running")]
    AlreadyRunning,
    #[error("could not create the lock file: {0}")]
    Lock(std::io::Error),
    #[error("could not attach to {url}: {error}")]
    Remote { url: String, error: RemoteError },
    #[error("{0}")]
    Saved(String),
}

/// Attaches to `target` if given. Otherwise takes the data folder and
/// starts an engine, or attaches to the local daemon that already has it.
pub fn start_or_attach(
    paths: &Paths,
    target: Option<RemoteTarget>,
) -> Result<Session, AttachError> {
    start_or_attach_with(paths, target, None).map(|(session, _)| session)
}

/// Like [`start_or_attach`], but with no Seek running, starts `seekd` from
/// `seekd` in the background and attaches to it, so the next app joins the
/// same session. Falls back to running the engine itself when that fails,
/// and returns why as a notice.
pub fn start_or_attach_with(
    paths: &Paths,
    target: Option<RemoteTarget>,
    seekd: Option<&Path>,
) -> Result<(Session, Option<String>), AttachError> {
    if let Some(target) = target {
        return attach(target.url, target.token.as_deref(), false).map(|session| (session, None));
    }
    let mut notice = None;
    if let Some(seekd) = seekd {
        match InstanceLock::acquire(paths) {
            Ok(lock) => {
                drop(lock);
                match spawn_seekd(seekd, paths) {
                    Ok(daemon) => match attach(daemon.url, Some(&daemon.token), true) {
                        Ok(session) => return Ok((session, None)),
                        Err(err) => {
                            notice =
                                Some(format!("Could not attach to the background Seek: {err}"));
                        }
                    },
                    Err(err) => {
                        notice = Some(format!("Could not start Seek in the background: {err}"));
                    }
                }
            }
            Err(LockError::AlreadyRunning) => {}
            Err(LockError::Io(err)) => return Err(AttachError::Lock(err)),
        }
    }
    in_process_or_attach(paths).map(|session| (session, notice))
}

fn in_process_or_attach(paths: &Paths) -> Result<Session, AttachError> {
    match InstanceLock::acquire(paths) {
        Ok(lock) => {
            let (client, events) = crate::start_engine(paths.clone());
            Ok(Session {
                client,
                events,
                lock: Some(lock),
                remote: None,
                found_locally: false,
            })
        }
        Err(LockError::AlreadyRunning) => {
            let daemon = LocalDaemon::read(paths).ok_or(AttachError::AlreadyRunning)?;
            // daemon.json can outlive a daemon that crashed while another
            // app took the folder; then the attempt fails and the app is
            // simply already running. A seekd from another version says so.
            attach(daemon.url, Some(&daemon.token), true).map_err(|err| match err {
                AttachError::Remote {
                    error: RemoteError::Version(_),
                    ..
                } => err,
                _ => AttachError::AlreadyRunning,
            })
        }
        Err(LockError::Io(err)) => Err(AttachError::Lock(err)),
    }
}

fn attach(url: String, token: Option<&str>, found_locally: bool) -> Result<Session, AttachError> {
    match slsk_remote::connect(&url, token) {
        Ok((client, events)) => Ok(Session {
            client,
            events,
            lock: None,
            remote: Some(url),
            found_locally,
        }),
        Err(error) => Err(AttachError::Remote { url, error }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slsk_config::settings::SettingsFiles;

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
