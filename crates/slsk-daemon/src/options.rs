//! What `seekd` reads from its command line and environment. Every flag has
//! a `SEEK_*` variable, which is how a container is configured.

use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use slsk_config::settings::Settings;

#[derive(Debug, Clone, Parser)]
#[command(
    name = "seekd",
    version,
    about = "Runs Seek without a window and serves it over HTTP."
)]
pub struct Options {
    /// Keep settings, the download queue and caches here instead of the
    /// usual per-user folders.
    #[arg(long, env = "SEEK_HOME")]
    pub data_dir: Option<PathBuf>,

    /// Where the web UI and the WebSocket API listen.
    #[arg(long, env = "SEEK_HTTP_LISTEN", default_value = "127.0.0.1:2280")]
    pub listen: SocketAddr,

    /// The token front-ends must send. Without one, seekd makes one up, but
    /// only when it listens on loopback.
    #[arg(long, env = "SEEK_TOKEN", hide_env_values = true)]
    pub token: Option<String>,

    /// A file holding the token, such as a mounted Kubernetes secret.
    #[arg(long, env = "SEEK_TOKEN_FILE", conflicts_with = "token")]
    pub token_file: Option<PathBuf>,

    /// Log in with this account at start. Without it, seekd waits for a
    /// front-end to log in.
    #[arg(long, env = "SEEK_USERNAME")]
    pub username: Option<String>,

    #[arg(long, env = "SEEK_PASSWORD", hide_env_values = true)]
    pub password: Option<String>,

    #[arg(long, env = "SEEK_PASSWORD_FILE", conflicts_with = "password")]
    pub password_file: Option<PathBuf>,

    /// Replaces the downloads folder in the settings at every start.
    #[arg(long, env = "SEEK_DOWNLOADS_DIR")]
    pub downloads_dir: Option<PathBuf>,

    /// Replaces the folder for unfinished downloads at every start.
    #[arg(long, env = "SEEK_INCOMPLETE_DIR")]
    pub incomplete_dir: Option<PathBuf>,

    /// Replaces the shared folders at every start. Separate several with
    /// `:` (`;` on Windows).
    #[arg(long, env = "SEEK_SHARES")]
    pub shares: Option<std::ffi::OsString>,

    /// Replaces the port other users connect to at every start.
    #[arg(long, env = "SEEK_LISTEN_PORT")]
    pub listen_port: Option<u16>,

    /// Turns asking the router to forward the port (`UPnP`) on or off. It
    /// can't work from inside a container, so turn it off there.
    #[arg(long, env = "SEEK_PORT_MAPPING")]
    pub port_mapping: Option<bool>,

    /// `text` for people, `json` for log collectors.
    #[arg(long, env = "SEEK_LOG_FORMAT", default_value = "text")]
    pub log_format: LogFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum LogFormat {
    Text,
    Json,
}

impl Options {
    /// Settings with the overrides from the command line and environment
    /// applied, or `None` when they change nothing.
    #[must_use]
    pub fn override_settings(&self, settings: &Settings) -> Option<Settings> {
        let mut changed = settings.clone();
        if let Some(dir) = &self.downloads_dir {
            changed.downloads.folder.clone_from(dir);
        }
        if let Some(dir) = &self.incomplete_dir {
            changed.downloads.incomplete_folder.clone_from(dir);
        }
        if let Some(shares) = &self.shares {
            changed.shares.folders = std::env::split_paths(shares)
                .filter(|path| !path.as_os_str().is_empty())
                .collect();
        }
        if let Some(port) = self.listen_port {
            changed.network.listen_port = port;
        }
        if let Some(mapping) = self.port_mapping {
            changed.network.port_mapping = mapping;
        }
        (changed != *settings).then_some(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Options {
        Options::try_parse_from(std::iter::once("seekd").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn nothing_to_override_changes_nothing() {
        let options = parse(&[]);
        assert_eq!(options.override_settings(&Settings::default()), None);
    }

    #[test]
    fn overrides_replace_the_settings() {
        let shares = std::env::join_paths(["/shares/a", "/shares/b"]).unwrap();
        let options = parse(&[
            "--downloads-dir",
            "/downloads",
            "--shares",
            shares.to_str().unwrap(),
            "--listen-port",
            "31234",
            "--port-mapping",
            "false",
        ]);
        let settings = options.override_settings(&Settings::default()).unwrap();
        assert_eq!(settings.downloads.folder, PathBuf::from("/downloads"));
        assert_eq!(
            settings.shares.folders,
            vec![PathBuf::from("/shares/a"), PathBuf::from("/shares/b")]
        );
        assert_eq!(settings.network.listen_port, 31234);
        assert!(!settings.network.port_mapping);
        assert_eq!(options.override_settings(&settings), None);
    }
}
