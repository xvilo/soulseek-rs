//! What `seekd` reads from its command line and environment. Every flag has
//! a `SEEK_*` variable, which is how a container is configured.

use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use slsk_config::settings::Settings;

// Command-line flags are bools by nature.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Parser)]
#[command(
    name = "seekd",
    version = crate::VERSION,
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

    /// Serves only the API the apps attach to, without the web UI.
    #[arg(long)]
    pub no_web: bool,

    /// `false` does the same as `--no-web`.
    #[arg(long, env = "SEEK_WEB", default_value_t = true, action = clap::ArgAction::Set, hide = true)]
    pub web: bool,

    /// The address apps on other machines reach seekd at, such as
    /// `https://seek.example.com`, for pairing links. Behind an ingress or a
    /// proxy it differs from `--listen`.
    #[arg(long, env = "SEEK_PUBLIC_URL")]
    pub public_url: Option<String>,

    /// Keeps chat, the rooms seekd is in and, when asked to, the login in
    /// this Postgres database (`postgres://user:password@host/database`), so
    /// they survive a restart. Needs a secret key.
    #[arg(long, env = "SEEK_DATABASE_URL", hide_env_values = true)]
    pub database_url: Option<String>,

    /// A file holding the database URL, such as a mounted Kubernetes secret.
    #[arg(long, env = "SEEK_DATABASE_URL_FILE", conflicts_with = "database_url")]
    pub database_url_file: Option<PathBuf>,

    /// The secret the login saved in the database is encrypted with. Keep
    /// it: with another key seekd can't read the saved login back.
    #[arg(long, env = "SEEK_SECRET_KEY", hide_env_values = true)]
    pub secret_key: Option<String>,

    /// A file holding the secret key.
    #[arg(long, env = "SEEK_SECRET_KEY_FILE", conflicts_with = "secret_key")]
    pub secret_key_file: Option<PathBuf>,

    /// Experimental: serves an MCP endpoint at `/mcp`, so AI agents can search, chat and
    /// download through Seek once someone approves them in the web UI.
    /// Needs a database, `--public-url` and the web UI.
    #[arg(long, env = "SEEK_MCP")]
    pub mcp: bool,

    /// Lets Lidarr search and download through seekd with this key, as a
    /// Newznab indexer and a `SABnzbd` download client. Use another key than
    /// the token: Lidarr puts it in web addresses.
    #[arg(long, env = "SEEK_LIDARR_API_KEY", hide_env_values = true)]
    pub lidarr_api_key: Option<String>,

    /// A file holding the key for Lidarr.
    #[arg(
        long,
        env = "SEEK_LIDARR_API_KEY_FILE",
        conflicts_with = "lidarr_api_key"
    )]
    pub lidarr_api_key_file: Option<PathBuf>,

    /// How long a search for Lidarr collects results.
    #[arg(long, default_value_t = 15, hide = true)]
    pub lidarr_search_seconds: u64,

    /// Serves counts of transfers, messages, connections and more at
    /// `/metrics` on this address, for Prometheus or an OpenTelemetry
    /// collector. Anyone who can reach it can read them, without a token.
    #[arg(long, env = "SEEK_METRICS_LISTEN")]
    pub metrics_listen: Option<SocketAddr>,

    /// Shows an icon in the menu bar (macOS) or the notification area
    /// (Windows) to see what seekd is doing and to quit it. The apps start
    /// seekd with it when they find no Seek running.
    #[arg(long)]
    pub tray: bool,

    #[command(subcommand)]
    pub command: Option<DaemonCommand>,
}

#[derive(Debug, Clone, clap::Subcommand)]
pub enum DaemonCommand {
    /// Prints a link and a QR code that pair an app or a phone with this
    /// seekd, then exits. Uses the token and address of the seekd running
    /// with the same data folder, or `--token` and `--public-url`.
    Pair {
        /// What the app calls this seekd in its list of servers.
        #[arg(long)]
        name: Option<String>,
    },
    /// Stops the seekd running with the same data folder, as Ctrl-C would:
    /// it saves the download queue first.
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum LogFormat {
    Text,
    Json,
}

impl Options {
    #[must_use]
    pub fn serves_web(&self) -> bool {
        self.web && !self.no_web
    }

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
    fn the_web_ui_can_be_turned_off() {
        assert!(parse(&[]).serves_web());
        assert!(!parse(&["--no-web"]).serves_web());
        assert!(!parse(&["--web", "false"]).serves_web());
    }

    #[test]
    fn mcp_is_off_unless_asked_for() {
        assert!(!parse(&[]).mcp);
        assert!(parse(&["--mcp"]).mcp);
    }

    #[test]
    fn pair_is_a_subcommand() {
        let options = parse(&[
            "--public-url",
            "https://seek.example.com",
            "pair",
            "--name",
            "NAS",
        ]);
        assert_eq!(
            options.public_url.as_deref(),
            Some("https://seek.example.com")
        );
        assert!(matches!(
            options.command,
            Some(DaemonCommand::Pair { name: Some(ref name) }) if name == "NAS"
        ));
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
