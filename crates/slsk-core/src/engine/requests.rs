//! Browse and user-info requests waiting for a peer's answer.

use std::collections::HashMap;

use slsk_proto::peer::PeerMessage;

use super::peer_connection::ConnectionId;

/// A request a peer answers with one message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Request {
    Browse,
    UserInfo,
}

impl Request {
    pub fn message(self) -> PeerMessage {
        match self {
            Self::Browse => PeerMessage::GetSharedFileList,
            Self::UserInfo => PeerMessage::UserInfoRequest,
        }
    }

    pub fn of(message: &PeerMessage) -> Option<Self> {
        match message {
            PeerMessage::GetSharedFileList => Some(Self::Browse),
            PeerMessage::UserInfoRequest => Some(Self::UserInfo),
            _ => None,
        }
    }
}

/// Where a request went out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sent {
    pub connection: ConnectionId,
    /// For a connection that was open before the request, the bytes it had
    /// read when the request went out. Such a connection may have died
    /// unnoticed, so when nothing more arrives on it the request is sent
    /// again once on a new connection.
    pub reused_at: Option<u64>,
}

struct Pending {
    number: u64,
    sent: Option<Sent>,
    retried: bool,
}

/// Requests waiting for a peer's answer. Each has a number so a timeout
/// meant for an earlier request doesn't cancel a newer one.
#[derive(Default)]
pub(super) struct PendingRequests {
    by_user: HashMap<String, Pending>,
    next: u64,
}

impl PendingRequests {
    pub fn start(&mut self, username: &str) -> u64 {
        self.next += 1;
        self.by_user.insert(
            username.to_owned(),
            Pending {
                number: self.next,
                sent: None,
                retried: false,
            },
        );
        self.next
    }

    pub fn is_waiting_on(&self, username: &str) -> bool {
        self.by_user.contains_key(username)
    }

    pub fn finish(&mut self, username: &str) -> bool {
        self.by_user.remove(username).is_some()
    }

    pub fn finish_if_current(&mut self, username: &str, request: u64) -> bool {
        let current = self
            .by_user
            .get(username)
            .is_some_and(|pending| pending.number == request);
        if current {
            self.by_user.remove(username);
        }
        current
    }

    pub fn sent(&mut self, username: &str, sent: Sent) {
        if let Some(pending) = self.by_user.get_mut(username) {
            pending.sent = Some(sent);
        }
    }

    pub fn sent_on(&self, username: &str) -> Option<Sent> {
        self.by_user.get(username).and_then(|pending| pending.sent)
    }

    pub fn has_retried(&self, username: &str) -> bool {
        self.by_user
            .get(username)
            .is_some_and(|pending| pending.retried)
    }

    /// Returns false when the request was already sent again once.
    pub fn retry(&mut self, username: &str) -> bool {
        match self.by_user.get_mut(username) {
            Some(pending) if !pending.retried => {
                pending.retried = true;
                pending.sent = None;
                true
            }
            _ => false,
        }
    }

    /// The users whose request went out on `connection`, with where.
    pub fn sent_on_connection(&self, connection: ConnectionId) -> Vec<(String, Sent)> {
        self.by_user
            .iter()
            .filter_map(|(username, pending)| {
                pending
                    .sent
                    .filter(|sent| sent.connection == connection)
                    .map(|sent| (username.clone(), sent))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_sent_again_only_once() {
        let mut requests = PendingRequests::default();
        requests.start("bob");
        requests.sent(
            "bob",
            Sent {
                connection: 3,
                reused_at: Some(10),
            },
        );
        assert_eq!(requests.sent_on_connection(3).len(), 1);
        assert!(requests.retry("bob"));
        assert_eq!(requests.sent_on_connection(3).len(), 0);
        assert!(requests.has_retried("bob"));
        assert!(!requests.retry("bob"));
    }

    #[test]
    fn a_timeout_for_an_earlier_request_leaves_the_newer_one() {
        let mut requests = PendingRequests::default();
        let first = requests.start("bob");
        requests.start("bob");
        assert!(!requests.finish_if_current("bob", first));
        assert!(requests.is_waiting_on("bob"));
    }
}
