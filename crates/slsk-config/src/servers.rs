//! The `seekd` daemons an app has been paired with, kept in `servers.toml`
//! in the config folder. Their tokens go in the keychain, never the file.

use std::io;

use serde::{Deserialize, Serialize};

use crate::credentials::{CredentialError, CredentialStore};
use crate::paths::Paths;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedServer {
    pub name: String,
    /// The daemon's WebSocket, `ws://` or `wss://`.
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Servers {
    pub servers: Vec<SavedServer>,
    /// The URL of the server the app last ran against, which it opens next
    /// time. `None` means this computer.
    pub current: Option<String>,
}

/// Where an app keeps its servers. Tokens always go in this computer's
/// keychain, even while the account password belongs to a daemon elsewhere.
#[derive(Clone)]
pub struct ServerFiles {
    pub paths: Paths,
    pub tokens: std::sync::Arc<dyn CredentialStore>,
}

impl ServerFiles {
    /// Loads the list, lets `edit` change it, and saves it again. Returns
    /// what `edit` returned, and the list as it now stands either way.
    pub fn edit<T>(
        &self,
        edit: impl FnOnce(&mut Servers, &dyn CredentialStore) -> Result<T, String>,
    ) -> (Result<T, String>, Vec<SavedServer>) {
        let mut servers = Servers::load(&self.paths);
        let outcome = edit(&mut servers, self.tokens.as_ref()).and_then(|value| {
            servers
                .save(&self.paths)
                .map(|()| value)
                .map_err(|err| format!("Could not save the servers: {err}"))
        });
        (outcome, servers.servers)
    }
}

/// Keychain entries for tokens sit next to the account passwords, so they
/// get a prefix no Soulseek username has.
fn token_key(url: &str) -> String {
    format!("seekd {url}")
}

impl Servers {
    #[must_use]
    pub fn file(paths: &Paths) -> std::path::PathBuf {
        paths.config_dir.join("servers.toml")
    }

    /// A missing or unreadable file is an empty list.
    #[must_use]
    pub fn load(paths: &Paths) -> Self {
        std::fs::read_to_string(Self::file(paths))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        std::fs::create_dir_all(&paths.config_dir)?;
        std::fs::write(Self::file(paths), text)
    }

    /// By name first, then by URL, so `--server` takes either.
    #[must_use]
    pub fn find(&self, name_or_url: &str) -> Option<&SavedServer> {
        self.servers
            .iter()
            .find(|server| server.name == name_or_url)
            .or_else(|| self.servers.iter().find(|server| server.url == name_or_url))
    }

    #[must_use]
    pub fn current_server(&self) -> Option<&SavedServer> {
        let url = self.current.as_deref()?;
        self.servers.iter().find(|server| server.url == url)
    }

    /// Adds a server, or renames the one with the same URL, and stores its
    /// token. Without a name it keeps the one it has. Two servers never share a name: a clash gets a number.
    pub fn add(
        &mut self,
        name: &str,
        url: &str,
        token: &str,
        store: &dyn CredentialStore,
    ) -> Result<SavedServer, CredentialError> {
        store.set_password(&token_key(url), token)?;
        let known = self
            .servers
            .iter()
            .position(|server| server.url == url)
            .map(|index| self.servers.remove(index).name);
        let base = if name.trim().is_empty() {
            known.unwrap_or_else(|| host_of(url))
        } else {
            name.trim().to_owned()
        };
        let mut name = base.clone();
        let mut n = 2;
        while self.servers.iter().any(|server| server.name == name) {
            name = format!("{base} ({n})");
            n += 1;
        }
        let server = SavedServer {
            name,
            url: url.to_owned(),
        };
        self.servers.push(server.clone());
        Ok(server)
    }

    /// Forgets the server and its token. If it was current, the app goes
    /// back to this computer next time.
    pub fn remove(
        &mut self,
        url: &str,
        store: &dyn CredentialStore,
    ) -> Result<(), CredentialError> {
        self.servers.retain(|server| server.url != url);
        if self.current.as_deref() == Some(url) {
            self.current = None;
        }
        store.delete_password(&token_key(url))
    }

    pub fn token(
        server: &SavedServer,
        store: &dyn CredentialStore,
    ) -> Result<Option<String>, CredentialError> {
        store.password(&token_key(&server.url))
    }
}

/// `nas.local` from `ws://nas.local:2280/api/ws`, as a name for a server
/// that came without one.
#[must_use]
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split('/').next().unwrap_or(rest);
    let host = if authority.starts_with('[') {
        authority.split(']').next().map_or(authority, |h| &h[1..])
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    if host.is_empty() {
        url.to_owned()
    } else {
        host.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::MemoryStore;

    #[test]
    fn servers_round_trip_without_their_tokens() {
        let root = tempfile::tempdir().unwrap();
        let paths = Paths::under(root.path());
        let store = MemoryStore::default();
        let mut servers = Servers::load(&paths);
        assert_eq!(servers, Servers::default());
        let nas = servers
            .add("", "ws://nas.local:2280/api/ws", "secret", &store)
            .unwrap();
        assert_eq!(nas.name, "nas.local");
        servers.current = Some(nas.url.clone());
        servers.save(&paths).unwrap();

        let text = std::fs::read_to_string(Servers::file(&paths)).unwrap();
        assert!(!text.contains("secret"));
        let loaded = Servers::load(&paths);
        assert_eq!(loaded, servers);
        assert_eq!(loaded.current_server(), Some(&nas));
        assert_eq!(
            Servers::token(&nas, &store).unwrap().as_deref(),
            Some("secret")
        );
    }

    #[test]
    fn names_stay_unique_and_urls_are_replaced() {
        let store = MemoryStore::default();
        let mut servers = Servers::default();
        servers.add("Home", "ws://a/api/ws", "1", &store).unwrap();
        let second = servers.add("Home", "ws://b/api/ws", "2", &store).unwrap();
        assert_eq!(second.name, "Home (2)");
        servers.add("Office", "ws://a/api/ws", "3", &store).unwrap();
        assert_eq!(servers.servers.len(), 2);
        assert_eq!(servers.find("Office").unwrap().url, "ws://a/api/ws");
        assert_eq!(servers.find("ws://b/api/ws").unwrap().name, "Home (2)");
    }

    #[test]
    fn a_new_token_without_a_name_keeps_the_name() {
        let store = MemoryStore::default();
        let mut servers = Servers::default();
        servers
            .add("Home", "wss://h/api/ws", "old", &store)
            .unwrap();
        let server = servers.add("", "wss://h/api/ws", "new", &store).unwrap();
        assert_eq!(server.name, "Home");
        assert_eq!(
            Servers::token(&server, &store).unwrap().as_deref(),
            Some("new")
        );
    }

    #[test]
    fn removing_the_current_server_goes_back_to_this_computer() {
        let store = MemoryStore::default();
        let mut servers = Servers::default();
        let server = servers.add("Home", "ws://a/api/ws", "1", &store).unwrap();
        servers.current = Some(server.url.clone());
        servers.remove(&server.url, &store).unwrap();
        assert_eq!(servers.current, None);
        assert_eq!(servers.servers, Vec::new());
        assert_eq!(Servers::token(&server, &store).unwrap(), None);
    }

    #[test]
    fn hosts_name_unnamed_servers() {
        assert_eq!(host_of("wss://seek.example.com/api/ws"), "seek.example.com");
        assert_eq!(host_of("ws://[::1]:2280/api/ws"), "::1");
        assert_eq!(host_of("ws://10.0.0.2:8080/api/ws"), "10.0.0.2");
    }
}
