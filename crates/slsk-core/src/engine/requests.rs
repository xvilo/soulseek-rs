//! Browse and user-info requests waiting for a peer's answer.

use std::collections::HashMap;

/// Requests waiting for a peer's answer. Each has a number so a timeout
/// meant for an earlier request doesn't cancel a newer one.
#[derive(Default)]
pub(super) struct PendingRequests {
    by_user: HashMap<String, u64>,
    next: u64,
}

impl PendingRequests {
    pub fn start(&mut self, username: &str) -> u64 {
        self.next += 1;
        self.by_user.insert(username.to_owned(), self.next);
        self.next
    }

    pub fn is_waiting_on(&self, username: &str) -> bool {
        self.by_user.contains_key(username)
    }

    pub fn finish(&mut self, username: &str) -> bool {
        self.by_user.remove(username).is_some()
    }

    pub fn finish_if_current(&mut self, username: &str, request: u64) -> bool {
        let current = self.by_user.get(username) == Some(&request);
        if current {
            self.by_user.remove(username);
        }
        current
    }
}
