//! Turns engine events into store writes, and notices when `seekd` logs in
//! again after being offline.

use std::time::SystemTime;

use slsk_core::api::{ConnectionState, Event, Gap};
use slsk_core::remote::ChatTarget;

use super::{Account, Restored, Write, gap_between};

/// When `seekd` stopped being logged in to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkEnd {
    pub at: SystemTime,
    /// The login ended in an earlier run of `seekd`.
    pub earlier_run: bool,
}

/// What one event means for the store.
#[derive(Debug, Default, PartialEq)]
pub struct Observed {
    pub writes: Vec<Write>,
    /// The offline time this event ended.
    pub gap: Option<Gap>,
    /// Rooms to join again: the ones `seekd` was in before it restarted.
    pub rejoin: Vec<String>,
}

/// Follows the events the hub publishes. It lives under the hub's lock, so
/// it sees events in the order front-ends do.
#[derive(Debug, Default)]
pub struct Recorder {
    logged_in: bool,
    last_link: Option<LinkEnd>,
    /// Taken at the first login: later the engine rejoins by itself.
    rejoin: Option<Vec<String>>,
    /// Saved once a login with this account succeeds.
    pending_account: Option<Account>,
    /// Who the saved login is for, as far as the writes sent so far go.
    saved_username: Option<String>,
}

impl Recorder {
    #[must_use]
    pub fn new(restored: &Restored) -> Self {
        Self {
            logged_in: false,
            last_link: restored.last_link,
            rejoin: Some(restored.rooms.keys().cloned().collect()),
            pending_account: None,
            saved_username: restored
                .account
                .as_ref()
                .map(|account| account.username.clone()),
        }
    }

    pub fn remember(&mut self, account: Account) {
        self.pending_account = Some(account);
    }

    pub fn forget(&mut self) {
        self.pending_account = None;
        self.saved_username = None;
    }

    /// Whether the saved login has to go because a front-end is logging in
    /// as someone else; a restart would otherwise log in as the old user.
    /// A login waiting to be saved stays.
    pub fn connecting_as(&mut self, username: &str) -> bool {
        let other = self
            .saved_username
            .as_ref()
            .is_some_and(|saved| saved != username);
        if other {
            self.saved_username = None;
        }
        other
    }

    #[must_use]
    pub fn saved_username(&self) -> Option<&str> {
        self.saved_username.as_deref()
    }

    pub fn observe(&mut self, event: &Event, now: SystemTime) -> Observed {
        let mut observed = Observed::default();
        match event {
            Event::Connection(ConnectionState::LoggedIn { username, .. }) => {
                if !self.logged_in {
                    self.logged_in = true;
                    observed.writes.push(Write::LinkUp(now));
                    observed.gap = self
                        .last_link
                        .take()
                        .and_then(|end| gap_between(end.at, now, end.earlier_run));
                    observed.rejoin = self.rejoin.take().unwrap_or_default();
                }
                if let Some(account) = self.pending_account.take()
                    && account.username == *username
                {
                    self.saved_username = Some(account.username.clone());
                    observed.writes.push(Write::SaveAccount(account));
                }
            }
            Event::Connection(connection) => {
                if self.logged_in {
                    self.logged_in = false;
                    observed.writes.push(Write::LinkDown(now));
                    self.last_link = Some(LinkEnd {
                        at: now,
                        earlier_run: false,
                    });
                }
                // A login that failed: the password it was given is wrong.
                if matches!(connection, ConnectionState::Disconnected { .. }) {
                    self.pending_account = None;
                }
            }
            Event::RoomMessage { room, line } => observed.writes.push(Write::Line {
                target: ChatTarget::Room(room.clone()),
                line: line.clone(),
            }),
            Event::PrivateMessage { username, line } => observed.writes.push(Write::Line {
                target: ChatTarget::Private(username.clone()),
                line: line.clone(),
            }),
            Event::RoomJoined { room, .. } => {
                observed.writes.push(Write::RoomJoined(room.clone()));
            }
            Event::RoomLeft(room) => {
                if let Some(rejoin) = &mut self.rejoin {
                    rejoin.retain(|name| name != room);
                }
                observed.writes.push(Write::RoomLeft(room.clone()));
            }
            _ => {}
        }
        observed
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use slsk_core::api::{ChatLine, GapReason};

    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn logged_in(username: &str) -> Event {
        Event::Connection(ConnectionState::LoggedIn {
            username: username.into(),
            motd: String::new(),
        })
    }

    fn account(password: &str) -> Account {
        Account {
            username: "me".into(),
            password: password.into(),
        }
    }

    fn restored() -> Restored {
        Restored {
            rooms: [("jazz".into(), Vec::new()), ("lounge".into(), Vec::new())].into(),
            last_link: Some(LinkEnd {
                at: at(100),
                earlier_run: true,
            }),
            ..Restored::default()
        }
    }

    #[test]
    fn the_first_login_after_a_restart_closes_one_gap_and_rejoins() {
        let mut recorder = Recorder::new(&restored());
        let connecting = recorder.observe(&Event::Connection(ConnectionState::Connecting), at(110));
        assert_eq!(connecting, Observed::default());
        let observed = recorder.observe(&logged_in("me"), at(130));
        assert_eq!(observed.writes, [Write::LinkUp(at(130))]);
        assert_eq!(
            observed.gap,
            Some(Gap {
                from: at(100),
                to: at(130),
                reason: GapReason::DaemonDown
            })
        );
        assert_eq!(observed.rejoin, ["jazz", "lounge"]);

        let dropped = Event::Connection(ConnectionState::Reconnecting {
            retry_in_secs: 5,
            reason: "gone".into(),
        });
        assert_eq!(
            recorder.observe(&dropped, at(200)).writes,
            [Write::LinkDown(at(200))]
        );
        let again = recorder.observe(&logged_in("me"), at(210));
        assert_eq!(
            again.gap.map(|gap| (gap.from, gap.to, gap.reason)),
            Some((at(200), at(210), GapReason::ServerDisconnected))
        );
        assert!(again.rejoin.is_empty(), "the engine rejoins by itself");
    }

    #[test]
    fn the_account_is_saved_only_after_its_login_succeeds() {
        let mut recorder = Recorder::default();
        recorder.remember(account("wrong"));
        recorder.observe(
            &Event::Connection(ConnectionState::Disconnected {
                reason: Some("INVALIDPASS".into()),
            }),
            at(1),
        );
        assert!(
            !recorder
                .observe(&logged_in("me"), at(2))
                .writes
                .iter()
                .any(|write| matches!(write, Write::SaveAccount(_)))
        );

        recorder.remember(account("right"));
        let writes = recorder.observe(&logged_in("me"), at(3)).writes;
        assert_eq!(writes, [Write::SaveAccount(account("right"))]);

        recorder.remember(account("other's"));
        let writes = recorder.observe(&logged_in("someone else"), at(4)).writes;
        assert!(writes.is_empty(), "{writes:?}");
    }

    #[test]
    fn logging_in_as_someone_else_forgets_the_saved_login_but_not_one_to_save() {
        let mut recorder = Recorder::new(&Restored {
            account: Some(account("pw")),
            ..Restored::default()
        });
        assert_eq!(recorder.saved_username(), Some("me"));
        assert!(!recorder.connecting_as("me"), "the same user keeps it");
        assert_eq!(recorder.saved_username(), Some("me"));

        let new = Account {
            username: "new".into(),
            password: "pw".into(),
        };
        recorder.remember(new.clone());
        assert!(recorder.connecting_as("new"));
        assert_eq!(recorder.saved_username(), None);
        assert!(!recorder.connecting_as("new"), "nothing is left to forget");
        let writes = recorder.observe(&logged_in("new"), at(1)).writes;
        assert!(writes.contains(&Write::SaveAccount(new)), "{writes:?}");
        assert_eq!(recorder.saved_username(), Some("new"));

        recorder.forget();
        assert_eq!(recorder.saved_username(), None);
    }

    #[test]
    fn chat_and_rooms_become_writes() {
        let mut recorder = Recorder::new(&restored());
        let line = ChatLine {
            username: "carol".into(),
            text: "hi".into(),
            time: at(5),
            incoming: true,
        };
        let writes = [
            Event::RoomMessage {
                room: "jazz".into(),
                line: line.clone(),
            },
            Event::PrivateMessage {
                username: "carol".into(),
                line: line.clone(),
            },
            Event::RoomJoined {
                room: "jazz".into(),
                members: Vec::new(),
            },
            Event::RoomLeft("lounge".into()),
        ]
        .iter()
        .flat_map(|event| recorder.observe(event, at(6)).writes)
        .collect::<Vec<_>>();
        assert_eq!(
            writes,
            [
                Write::Line {
                    target: ChatTarget::Room("jazz".into()),
                    line: line.clone()
                },
                Write::Line {
                    target: ChatTarget::Private("carol".into()),
                    line
                },
                Write::RoomJoined("jazz".into()),
                Write::RoomLeft("lounge".into()),
            ]
        );
        assert_eq!(recorder.observe(&logged_in("me"), at(7)).rejoin, ["jazz"]);
    }
}
