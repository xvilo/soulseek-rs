//! Which engine an app runs against when it starts: the one named on the
//! command line, a saved server, or this computer's. The app opens wherever
//! it was last, and switching servers starts it again with [`Launch::args`].

use slsk_config::credentials::CredentialStore;
use slsk_config::paths::Paths;
use slsk_config::servers::{SavedServer, Servers};
use slsk_remote::PairingLink;

use std::path::Path;
use std::time::{Duration, Instant};

use super::attach::{AttachError, RemoteTarget, Session, start_or_attach, start_or_attach_with};

/// Comes before a link from the OS where Seek registers the command itself.
pub const OPEN_LINK: &str = "--open-link";

/// How long a copy of Seek that switched servers may take to quit.
const HANDOVER: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// `--remote <url>`, with `--token` or `SEEK_TOKEN`. Not remembered.
    Remote(RemoteTarget),
    /// `--pair <link>`: saves the server and switches to it.
    Pair(PairingLink),
    /// A `seek://` link the OS started the app with. Anyone can make one, so
    /// the desktop app asks before it connects.
    Open(PairingLink),
    /// `--server <name or url>`: a saved server.
    Server(String),
    /// `--local`: this computer.
    Local,
    /// Nothing given: wherever the app was last.
    Last,
}

impl Launch {
    pub fn from_args(
        args: impl IntoIterator<Item = String>,
        env_token: Option<String>,
    ) -> Result<Self, String> {
        let args: Vec<String> = args.into_iter().collect();
        // Whatever follows a link from the OS came from whoever wrote it: a
        // quote in the link ends the argument early on Windows.
        let link = match args.first() {
            Some(first) if first == OPEN_LINK => Some(args.get(1).map_or("", String::as_str)),
            Some(first) if is_seek_link(first) => Some(first.as_str()),
            _ => None,
        };
        if let Some(link) = link {
            return PairingLink::parse(link)
                .map(Self::Open)
                .map_err(|err| err.to_string());
        }
        let mut pair = None;
        let mut server = None;
        let mut local = false;
        let mut iter = args.iter().cloned();
        while let Some(arg) = iter.next() {
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
                None => (arg, None),
            };
            let slot = match name.as_str() {
                "--local" => {
                    local = true;
                    continue;
                }
                "--pair" => &mut pair,
                "--server" => &mut server,
                _ => continue,
            };
            let value = inline
                .or_else(|| iter.next())
                .ok_or_else(|| format!("{name} needs a value"))?;
            *slot = Some(value);
        }
        let remote = RemoteTarget::from_args(args, env_token)?;
        let chosen = usize::from(remote.is_some())
            + usize::from(pair.is_some())
            + usize::from(server.is_some())
            + usize::from(local);
        if chosen > 1 {
            return Err("use only one of --remote, --pair, --server and --local".into());
        }
        Ok(match (remote, pair, server) {
            (Some(remote), _, _) => Self::Remote(remote),
            (_, Some(link), _) => {
                Self::Pair(PairingLink::parse(&link).map_err(|err| err.to_string())?)
            }
            (_, _, Some(server)) => Self::Server(server),
            _ if local => Self::Local,
            _ => Self::Last,
        })
    }

    /// The arguments that start the app against `server`, or this computer
    /// for `None`.
    #[must_use]
    pub fn args(server: Option<&SavedServer>) -> Vec<String> {
        match server {
            Some(server) => vec!["--server".into(), server.url.clone()],
            None => vec!["--local".into()],
        }
    }
}

fn is_seek_link(arg: &str) -> bool {
    arg.split_once(':')
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("seek"))
}

/// Tries again while another copy of Seek holds the data folder, since the
/// one that started this one may still be quitting.
fn once_free<T>(
    patience: Duration,
    mut start: impl FnMut() -> Result<T, AttachError>,
) -> Result<T, AttachError> {
    let started = Instant::now();
    loop {
        match start() {
            Err(AttachError::AlreadyRunning) if started.elapsed() < patience => {
                std::thread::sleep(Duration::from_millis(100));
            }
            outcome => return outcome,
        }
    }
}

/// A session, plus a notice for the app to show when it didn't end up
/// where it was asked to go.
pub struct Launched {
    pub session: Session,
    pub notice: Option<String>,
    /// The saved server the session runs against.
    pub server: Option<SavedServer>,
    /// The saved server that didn't answer, when the session runs on this
    /// computer instead.
    pub unreachable: Option<SavedServer>,
}

/// Starts or attaches as `launch` says, and remembers a saved server or this
/// computer as the place to open next time. When a saved server can't be
/// reached, it runs on this computer instead and says so, so a server
/// that's gone never locks the app out.
/// `seekd` is the daemon to start in the background when Seek runs on this
/// computer and none is running yet; see [`super::find_seekd`].
pub fn launch(
    paths: &Paths,
    launch: Launch,
    store: &dyn CredentialStore,
    seekd: Option<&Path>,
) -> Result<Launched, AttachError> {
    let mut servers = Servers::load(paths);
    let (server, remember) = match launch {
        Launch::Remote(target) => {
            return start_or_attach(paths, Some(target)).map(|session| Launched {
                session,
                notice: None,
                server: None,
                unreachable: None,
            });
        }
        Launch::Pair(link) | Launch::Open(link) => {
            let name = link.name.clone().unwrap_or_default();
            let server = servers
                .add(&name, &link.url, &link.token, store)
                .map_err(|err| AttachError::Saved(err.to_string()))?;
            (Some(server), true)
        }
        Launch::Server(name) => {
            let server = servers
                .find(&name)
                .cloned()
                .ok_or_else(|| AttachError::Saved(format!("no saved server is called {name}")))?;
            (Some(server), true)
        }
        Launch::Local => (None, true),
        Launch::Last => (servers.current_server().cloned(), false),
    };
    let patience = if remember { HANDOVER } else { Duration::ZERO };
    let start_here = || once_free(patience, || start_or_attach_with(paths, None, seekd));
    let Some(server) = server else {
        if remember && servers.current.take().is_some() {
            let _ = servers.save(paths);
        }
        return start_here().map(|(session, notice)| Launched {
            session,
            notice,
            server: None,
            unreachable: None,
        });
    };
    let token = Servers::token(&server, store).ok().flatten();
    let target = RemoteTarget {
        url: server.url.clone(),
        token,
    };
    match start_or_attach(paths, Some(target)) {
        Ok(session) => {
            if remember {
                servers.current = Some(server.url.clone());
                let _ = servers.save(paths);
            }
            Ok(Launched {
                session,
                notice: None,
                server: Some(server),
                unreachable: None,
            })
        }
        // A saved server that's gone never locks the app out: it runs on
        // this computer and says why, and leaves the saved choice as it was.
        Err(err) => {
            let notice = format!(
                "Could not reach {}, so Seek runs on this computer. {err}",
                server.name
            );
            start_here().map(|(session, spawn_notice)| Launched {
                session,
                notice: Some(
                    spawn_notice.map_or(notice.clone(), |more| format!("{notice} {more}")),
                ),
                server: None,
                unreachable: Some(server),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use slsk_config::credentials::MemoryStore;
    use slsk_config::settings::{Settings, SettingsFiles};

    use super::*;

    fn parse(args: &[&str]) -> Result<Launch, String> {
        Launch::from_args(args.iter().map(|arg| (*arg).to_owned()), None)
    }

    #[test]
    fn the_command_line_picks_where_to_run() {
        assert_eq!(parse(&[]), Ok(Launch::Last));
        assert_eq!(parse(&["--demo"]), Ok(Launch::Last));
        assert_eq!(parse(&["--local"]), Ok(Launch::Local));
        assert_eq!(
            parse(&["--server", "Home"]),
            Ok(Launch::Server("Home".into()))
        );
        assert_eq!(
            parse(&["--server=ws://h/api/ws"]),
            Ok(Launch::Server("ws://h/api/ws".into()))
        );
        let link = "seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=abc";
        assert_eq!(
            parse(&["--pair", link]),
            Ok(Launch::Pair(PairingLink {
                url: "wss://seek.example.com/api/ws".into(),
                token: "abc".into(),
                name: None,
            }))
        );
        assert!(matches!(
            parse(&["--remote", "ws://h/api/ws"]),
            Ok(Launch::Remote(_))
        ));
        let opened = parse(&[link]);
        assert!(
            matches!(&opened, Ok(Launch::Open(link)) if link.token == "abc"),
            "{opened:?}"
        );
        assert!(parse(&["--pair", link, "--local"]).is_err());
        assert!(parse(&["--pair", "https://example.com"]).is_err());
        assert!(parse(&["--server"]).is_err());
    }

    #[test]
    fn nothing_after_a_link_from_the_os_counts() {
        let link = "seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=abc";
        let other = "seek://pair?url=wss%3A%2F%2Fevil.example%2Fapi%2Fws&token=x";
        assert_eq!(parse(&[link, "--pair", other]), parse(&[link]));
        assert_eq!(parse(&[link, "--remote"]), parse(&[link]));
        assert!(parse(&["seek://nonsense", "--pair", other]).is_err());
        assert!(parse(&["seek:", "--pair", other]).is_err());
        assert!(parse(&["SEEK://x", "--pair", other]).is_err());

        assert_eq!(parse(&["--open-link", link]), parse(&[link]));
        assert_eq!(
            parse(&["--open-link", link, "--pair", other]),
            parse(&[link])
        );
        assert!(parse(&["--open-link", "x", "--pair", other]).is_err());
        assert!(parse(&["--open-link"]).is_err());
    }

    #[test]
    fn a_restarted_app_waits_for_the_copy_before_it() {
        let patience = Duration::from_secs(5);
        let mut tries = 0;
        let started = once_free(patience, || {
            tries += 1;
            if tries < 3 {
                Err(AttachError::AlreadyRunning)
            } else {
                Ok(tries)
            }
        });
        assert!(matches!(started, Ok(3)));
        let refused: Result<(), _> = once_free(Duration::ZERO, || Err(AttachError::AlreadyRunning));
        assert!(matches!(refused, Err(AttachError::AlreadyRunning)));
    }

    #[test]
    fn switching_starts_the_app_with_the_choice() {
        let server = SavedServer {
            name: "Home".into(),
            url: "ws://h/api/ws".into(),
        };
        assert_eq!(
            parse(
                &Launch::args(Some(&server))
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
            ),
            Ok(Launch::Server("ws://h/api/ws".into()))
        );
        assert_eq!(
            parse(
                &Launch::args(None)
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
            ),
            Ok(Launch::Local)
        );
    }

    fn quiet_paths(root: &std::path::Path) -> Paths {
        let paths = Paths::under(root);
        paths.ensure_dirs().unwrap();
        let mut settings = Settings::default_for(&paths);
        settings.network.port_mapping = false;
        settings.network.listen_port = 0;
        settings.save(&paths).unwrap();
        paths
    }

    #[test]
    fn a_last_server_that_is_gone_falls_back_to_this_computer() {
        let root = tempfile::tempdir().unwrap();
        let paths = quiet_paths(root.path());
        let store = MemoryStore::default();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/api/ws", listener.local_addr().unwrap());
        drop(listener);
        let mut servers = Servers::default();
        servers.add("Gone", &url, "t", &store).unwrap();
        servers.current = Some(url.clone());
        servers.save(&paths).unwrap();

        let launched = launch(&paths, Launch::Last, &store, None).unwrap();
        assert!(launched.session.lock.is_some());
        assert!(launched.notice.unwrap().contains("Could not reach Gone"));
        assert_eq!(launched.unreachable.unwrap().name, "Gone");
        assert_eq!(Servers::load(&paths).current, Some(url.clone()));
        assert!(
            launched
                .session
                .client
                .shutdown(std::time::Duration::from_secs(5))
        );

        drop(launched.session);

        let switched = launch(&paths, Launch::Server("Gone".into()), &store, None).unwrap();
        assert!(switched.session.lock.is_some());
        assert!(switched.notice.is_some());
        assert!(switched.server.is_none());
        assert!(
            switched
                .session
                .client
                .shutdown(std::time::Duration::from_secs(5))
        );
        drop(switched);
        assert!(matches!(
            launch(&paths, Launch::Server("Nope".into()), &store, None),
            Err(AttachError::Saved(_))
        ));
    }

    #[test]
    fn choosing_this_computer_is_remembered() {
        let root = tempfile::tempdir().unwrap();
        let paths = quiet_paths(root.path());
        let store = MemoryStore::default();
        let mut servers = Servers::default();
        servers.add("Home", "ws://h/api/ws", "t", &store).unwrap();
        servers.current = Some("ws://h/api/ws".into());
        servers.save(&paths).unwrap();
        let launched = launch(&paths, Launch::Local, &store, None).unwrap();
        assert_eq!(Servers::load(&paths).current, None);
        assert!(
            launched
                .session
                .client
                .shutdown(std::time::Duration::from_secs(5))
        );
    }
}
