//! Browses an attached front-end is waiting on. `seekd` sends a browse's
//! outcome only to the front-end that asked, over the connection it asked
//! on, so a front-end that reconnects asks again, and one that never hears
//! back stops waiting.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::api::{Command, Event};

/// A little over the engine's two-minute wait for a peer's answer, so the
/// engine's own reason arrives first whenever it can.
pub const BROWSE_SAFETY_TIMEOUT: Duration = Duration::from_secs(130);

pub const NO_OUTCOME: &str = "seekd never sent the outcome. Try again.";
pub const LOST_AGAIN: &str = "Lost the connection to seekd again while waiting for the list";
pub const NOT_CONNECTED: &str = "Not connected to seekd";

struct Pending {
    deadline: Instant,
    asked_again: bool,
}

#[derive(Default)]
pub struct PendingBrowses {
    by_user: HashMap<String, Pending>,
}

/// What to do with the pending browses after reconnecting.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AfterReconnect {
    pub ask_again: Vec<String>,
    /// Already asked again after an earlier reconnect: asking once more
    /// could repeat whatever is breaking the connection.
    pub give_up: Vec<String>,
}

impl PendingBrowses {
    pub fn command_sent(&mut self, command: &Command, now: Instant) {
        if let Command::BrowseUser(username) = command {
            self.by_user.insert(
                username.clone(),
                Pending {
                    deadline: now + BROWSE_SAFETY_TIMEOUT,
                    asked_again: false,
                },
            );
        }
    }

    pub fn event_received(&mut self, event: &Event) {
        if let Event::BrowseResult { username, .. } | Event::BrowseFailed { username, .. } = event {
            self.by_user.remove(username);
        }
    }

    pub fn reconnected(&mut self, now: Instant) -> AfterReconnect {
        let mut after = AfterReconnect::default();
        for (username, pending) in &mut self.by_user {
            if pending.asked_again {
                after.give_up.push(username.clone());
            } else {
                pending.asked_again = true;
                pending.deadline = now + BROWSE_SAFETY_TIMEOUT;
                after.ask_again.push(username.clone());
            }
        }
        for username in &after.give_up {
            self.by_user.remove(username);
        }
        after.ask_again.sort();
        after.give_up.sort();
        after
    }

    /// Takes out the browses whose deadline has passed.
    pub fn overdue(&mut self, now: Instant) -> Vec<String> {
        let mut overdue: Vec<String> = self
            .by_user
            .iter()
            .filter(|(_, pending)| pending.deadline <= now)
            .map(|(username, _)| username.clone())
            .collect();
        for username in &overdue {
            self.by_user.remove(username);
        }
        overdue.sort();
        overdue
    }
}

/// The event that ends a browse the front-end gave up on.
#[must_use]
pub fn browse_failed(username: String, reason: &str) -> Event {
    Event::BrowseFailed {
        username,
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browse(username: &str) -> Command {
        Command::BrowseUser(username.into())
    }

    #[test]
    fn a_browse_without_an_outcome_is_overdue_after_the_safety_timeout() {
        let start = Instant::now();
        let mut pending = PendingBrowses::default();
        pending.command_sent(&browse("bob"), start);
        pending.command_sent(&browse("eve"), start);
        pending.event_received(&browse_failed("eve".into(), "no"));

        assert_eq!(pending.overdue(start + Duration::from_secs(60)).len(), 0);
        assert_eq!(pending.overdue(start + BROWSE_SAFETY_TIMEOUT), ["bob"]);
        assert_eq!(pending.overdue(start + BROWSE_SAFETY_TIMEOUT).len(), 0);
    }

    #[test]
    fn a_browse_is_asked_again_after_one_reconnect_and_given_up_after_two() {
        let start = Instant::now();
        let mut pending = PendingBrowses::default();
        pending.command_sent(&browse("bob"), start);

        let later = start + Duration::from_secs(100);
        assert_eq!(
            pending.reconnected(later),
            AfterReconnect {
                ask_again: vec!["bob".into()],
                give_up: Vec::new(),
            }
        );
        assert_eq!(pending.overdue(start + BROWSE_SAFETY_TIMEOUT).len(), 0);
        assert_eq!(
            pending.reconnected(later),
            AfterReconnect {
                ask_again: Vec::new(),
                give_up: vec!["bob".into()],
            }
        );
    }

    #[test]
    fn browsing_again_after_a_reconnect_starts_afresh() {
        let start = Instant::now();
        let mut pending = PendingBrowses::default();
        pending.command_sent(&browse("bob"), start);
        pending.reconnected(start);
        pending.command_sent(&browse("bob"), start);
        assert_eq!(pending.reconnected(start).ask_again, ["bob"]);
    }
}
