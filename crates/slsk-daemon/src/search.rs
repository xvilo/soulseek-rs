//! One search from start to finish, for the parts of seekd that ask on
//! someone's behalf (MCP, Lidarr), and the pace all searches keep.

use std::collections::VecDeque;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use slsk_core::api::{Command, Event, SearchId, SearchResult};
use slsk_core::remote::SEARCH_IDS_PER_RANGE;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

use crate::hub::Hub;
use crate::metrics::Source;

/// The server is reported to block accounts that search much faster than
/// this.
const PACE_SEARCHES: usize = 30;
const PACE_WINDOW: Duration = Duration::from_secs(220);

/// When the last searches started.
#[derive(Debug, Default)]
pub struct Pace {
    started: VecDeque<Instant>,
}

impl Pace {
    pub fn count(&mut self, now: Instant) {
        self.forget_old(now);
        self.started.push_back(now);
    }

    /// Counts a search if there's room for it, or says how long until there
    /// is.
    pub fn take(&mut self, now: Instant) -> Result<(), Duration> {
        self.forget_old(now);
        match self.started.len().checked_sub(PACE_SEARCHES) {
            None => {
                self.started.push_back(now);
                Ok(())
            }
            Some(over) => Err(self.started[over] + PACE_WINDOW - now),
        }
    }

    fn forget_old(&mut self, now: Instant) {
        while self
            .started
            .front()
            .is_some_and(|started| now.duration_since(*started) >= PACE_WINDOW)
        {
            self.started.pop_front();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchError {
    /// Every search id range is taken.
    TooManyFrontEnds,
    /// Too many searches lately; there's room again after this long.
    TooFast(Duration),
}

/// What to do when others already searched as often as is safe.
#[derive(Debug, Clone, Copy)]
pub enum Start {
    #[cfg_attr(not(feature = "postgres"), allow(dead_code))]
    Now,
    /// Wait for room, but no longer than this.
    WhenThereIsRoom(Duration),
}

/// A search and its id range, cancelled and given back when the caller is
/// done in any way, including being dropped halfway.
struct Searching<'a> {
    hub: &'a Hub,
    range: u32,
    search: Option<SearchId>,
}

impl Drop for Searching<'_> {
    fn drop(&mut self) {
        // Cancelled before the range is given back, so late results can't
        // reach whoever takes the range next.
        if let Some(search) = self.search {
            self.hub.send(Command::CancelSearch(search));
        }
        self.hub.release_range(self.range);
    }
}

/// Spreads the ids handed out within a range, so a range reused right after
/// a search is cancelled doesn't start a search with the same id.
static NEXT_SEARCH: AtomicU32 = AtomicU32::new(0);

/// Searches for `query` and collects results for `wait`, until there are
/// `max` of them, or until `stop` resolves.
pub async fn collect(
    hub: &Arc<Hub>,
    query: String,
    source: Source,
    start: Start,
    wait: Duration,
    max: usize,
    stop: impl Future<Output = ()>,
) -> Result<Vec<SearchResult>, SearchError> {
    let mut stop = std::pin::pin!(stop);
    let range = hub.take_range().ok_or(SearchError::TooManyFrontEnds)?;
    let mut searching = Searching {
        hub,
        range,
        search: None,
    };
    let offset = NEXT_SEARCH.fetch_add(1, Ordering::Relaxed) % SEARCH_IDS_PER_RANGE;
    let id = SearchId(range * SEARCH_IDS_PER_RANGE + offset);
    let mut events = hub.events();
    match start {
        Start::Now => hub.send(Command::Search { id, query }),
        Start::WhenThereIsRoom(patience) => {
            let give_up = Instant::now() + patience;
            while let Err(room_in) = hub.try_search(id, &query) {
                if Instant::now() + room_in > give_up {
                    return Err(SearchError::TooFast(room_in));
                }
                tokio::select! {
                    () = tokio::time::sleep(room_in) => {}
                    () = &mut stop => return Ok(Vec::new()),
                }
            }
        }
    }
    searching.search = Some(id);
    hub.metrics().searched(source);
    let mut results = Vec::new();
    let deadline = Instant::now() + wait;
    loop {
        tokio::select! {
            () = tokio::time::sleep_until(deadline) => break,
            () = &mut stop => break,
            event = events.recv() => match event {
                Ok(event) => {
                    if let Event::SearchResults { id: got, results: found } = &*event
                        && *got == id
                    {
                        results.extend(found.iter().cloned());
                        if results.len() >= max {
                            break;
                        }
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_above_the_pace_wait_for_the_oldest_to_age_out() {
        let start = Instant::now();
        let mut pace = Pace::default();
        for second in 0..30 {
            assert_eq!(pace.take(start + Duration::from_secs(second)), Ok(()));
        }
        assert_eq!(
            pace.take(start + Duration::from_secs(30)),
            Err(Duration::from_secs(190))
        );
        assert_eq!(pace.take(start + Duration::from_secs(220)), Ok(()));
        assert_eq!(
            pace.take(start + Duration::from_secs(220)),
            Err(Duration::from_secs(1))
        );
    }

    #[test]
    fn searches_that_never_wait_count_too() {
        let start = Instant::now();
        let mut pace = Pace::default();
        for _ in 0..40 {
            pace.count(start);
        }
        assert_eq!(pace.take(start), Err(PACE_WINDOW));
        assert_eq!(pace.take(start + PACE_WINDOW), Ok(()));
    }

    #[tokio::test]
    async fn front_ends_searches_count_and_a_full_pace_is_reported() {
        let detached = slsk_core::Client::detached();
        let hub = Hub::new(detached.client);
        for number in 0..30 {
            hub.send(Command::Search {
                id: SearchId(number),
                query: "x".into(),
            });
        }
        let refused = collect(
            &hub,
            "y".into(),
            Source::Lidarr,
            Start::WhenThereIsRoom(Duration::from_secs(1)),
            Duration::from_secs(1),
            10,
            std::future::pending(),
        )
        .await;
        assert!(
            matches!(refused, Err(SearchError::TooFast(room)) if room > Duration::from_secs(200)),
            "{refused:?}"
        );
        assert_eq!(hub.take_range(), Some(1), "the range is free again");
    }
}
