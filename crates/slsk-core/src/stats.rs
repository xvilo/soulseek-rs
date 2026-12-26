//! What the engine counts for monitoring: things that call for no event,
//! since no front-end shows them.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct Count(AtomicU64);

impl Count {
    pub(crate) fn add(&self, amount: u64) {
        self.0.fetch_add(amount, Ordering::Relaxed);
    }

    #[must_use]
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Counts one more until it is dropped.
#[derive(Debug)]
pub(crate) struct Held(Arc<Count>);

impl Held {
    pub fn new(count: &Arc<Count>) -> Self {
        count.add(1);
        Self(Arc::clone(count))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Everything counts up from the engine's start, except `open_peers` and
/// `open_parents`, which are how many there are now.
#[derive(Debug, Default)]
pub struct EngineStats {
    /// Bytes of files that arrived, without what a resumed download already
    /// had.
    pub downloaded: Arc<Count>,
    pub uploaded: Arc<Count>,
    pub open_peers: Arc<Count>,
    /// Connections to the user who passes other users' searches down to us:
    /// one, or none.
    pub open_parents: Arc<Count>,
    /// Connections other users opened to us by themselves.
    pub peers_incoming: Arc<Count>,
    /// Connections we opened to a user's own address.
    pub peers_direct: Arc<Count>,
    /// Connections a user opened to us because we asked through the server.
    pub peers_indirect: Arc<Count>,
    /// Connections we opened because a user asked through the server.
    pub peers_connected_back: Arc<Count>,
    /// Users neither side could connect to.
    pub peers_unreachable: Arc<Count>,
    /// Other users' searches that reached us, and those our shares had
    /// matches for.
    pub searches_received: Arc<Count>,
    pub searches_answered: Arc<Count>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_counts_until_dropped() {
        let count = Arc::new(Count::default());
        let first = Held::new(&count);
        let second = Held::new(&count);
        assert_eq!(count.get(), 2);
        drop(first);
        assert_eq!(count.get(), 1);
        drop(second);
        assert_eq!(count.get(), 0);
    }
}
