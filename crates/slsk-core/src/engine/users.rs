//! Watching other users, the buddy, ban and ignore lists, and settings
//! changes from the front-end.

use slsk_config::settings::{Settings, SettingsFiles};
use slsk_proto::server::ToServer;
use slsk_proto::types::{UserStats, UserStatus};

use super::Engine;
use crate::api::{Event, NoticeLevel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UserList {
    Buddies,
    Banned,
    Ignored,
}

impl Engine {
    pub(super) fn watch_user(&mut self, username: String) {
        if self.ensure_logged_in() {
            self.watched_users.insert(username.clone());
            self.send_watch(username);
        }
    }

    /// Watches a user the front-end didn't ask about, such as a chat
    /// partner or an uploader, unless they are watched already.
    pub(super) fn watch_quietly(&mut self, username: &str) {
        let is_buddy = self
            .settings
            .users
            .buddies
            .iter()
            .any(|name| name == username);
        if is_buddy || !self.watched_users.insert(username.to_owned()) {
            return;
        }
        self.send_watch(username.to_owned());
    }

    /// The server answers `WatchUser` with stats and `GetUserStatus` with
    /// the status and privilege flag, and pushes status changes from then on.
    pub(super) fn send_watch(&self, username: String) {
        self.send(ToServer::WatchUser {
            username: username.clone(),
        });
        self.send(ToServer::GetUserStatus { username });
    }

    /// The reply has no privilege flag, so for a user who exists only the
    /// stats are passed on; the status comes from the `GetUserStatus` reply.
    pub(super) fn watch_reply_received(
        &self,
        username: String,
        stats: Option<(UserStatus, UserStats)>,
    ) {
        match stats {
            Some((_, stats)) => self.emit(Event::UserStats { username, stats }),
            None => self.emit(Event::UserStatus {
                username,
                status: UserStatus::Offline,
                privileged: false,
            }),
        }
    }

    pub(super) fn add_to_list(&mut self, list: UserList, username: String) {
        if !add_unique(self.user_list(list), &username) {
            return;
        }
        self.settings_edited();
        match list {
            UserList::Buddies if self.session.is_logged_in() => self.send_watch(username),
            UserList::Banned => self.stop_uploads_to(&username),
            _ => {}
        }
    }

    pub(super) fn remove_from_list(&mut self, list: UserList, username: &str) {
        if remove_name(self.user_list(list), username) {
            self.settings_edited();
        }
    }

    pub(super) fn is_banned(&self, username: &str) -> bool {
        self.settings
            .users
            .banned
            .iter()
            .any(|name| name == username)
    }

    pub(super) fn is_ignored(&self, username: &str) -> bool {
        self.settings
            .users
            .ignored
            .iter()
            .any(|name| name == username)
    }

    pub(super) fn update_settings(&mut self, mut settings: Settings) {
        settings.validate();
        // A front-end that hasn't heard the settings yet sends the model's
        // defaults, which leave the server's address to this crate.
        if settings.network.server_host.trim().is_empty() {
            slsk_config::settings::DEFAULT_SERVER_HOST
                .clone_into(&mut settings.network.server_host);
        }
        let old = std::mem::replace(&mut self.settings, settings);
        let new = &self.settings.network;
        let port_changed = new.listen_port != old.network.listen_port;
        let mapping_changed = new.port_mapping != old.network.port_mapping;
        let folders_changed = self.settings.shares.folders != old.shares.folders;
        let newly_banned: Vec<String> = self
            .settings
            .users
            .banned
            .iter()
            .filter(|name| !old.users.banned.contains(name))
            .cloned()
            .collect();
        self.settings_edited();
        for username in &newly_banned {
            self.stop_uploads_to(username);
        }
        self.transfer_limits_changed();
        if port_changed {
            self.start_listening();
            if self.session.is_logged_in() {
                self.send(ToServer::SetWaitPort {
                    port: u32::from(self.settings.network.listen_port),
                });
            }
        } else if mapping_changed {
            self.start_port_mapping();
        }
        if folders_changed {
            self.rescan_shares();
        }
    }

    fn user_list(&mut self, list: UserList) -> &mut Vec<String> {
        let users = &mut self.settings.users;
        match list {
            UserList::Buddies => &mut users.buddies,
            UserList::Banned => &mut users.banned,
            UserList::Ignored => &mut users.ignored,
        }
    }

    /// A failed save keeps the change for this run and tells the user, so
    /// they can fix the folder's permissions without losing it.
    fn settings_edited(&self) {
        if let Err(err) = self.settings.save(&self.paths) {
            self.notice(
                NoticeLevel::Error,
                format!("Could not save the settings: {err}"),
            );
        }
        self.emit(Event::SettingsChanged(Box::new(self.settings.clone())));
    }
}

fn add_unique(list: &mut Vec<String>, name: &str) -> bool {
    let missing = !list.iter().any(|existing| existing == name);
    if missing {
        list.push(name.to_owned());
    }
    missing
}

fn remove_name(list: &mut Vec<String>, name: &str) -> bool {
    let before = list.len();
    list.retain(|existing| existing != name);
    list.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_added_once() {
        let mut list = vec!["bob".to_owned()];
        assert!(!add_unique(&mut list, "bob"));
        assert!(add_unique(&mut list, "carol"));
        assert_eq!(list, ["bob", "carol"]);
    }

    #[test]
    fn removing_reports_whether_anything_changed() {
        let mut list = vec!["bob".to_owned()];
        assert!(!remove_name(&mut list, "carol"));
        assert!(remove_name(&mut list, "bob"));
        assert_eq!(list, Vec::<String>::new());
    }
}
