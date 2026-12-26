//! Shares one engine between any number of attached front-ends. The hub
//! keeps a copy of the state every front-end shares, so one that attaches
//! later starts from where the others are, and hands out search id ranges.
//! With a store it also passes chat and rooms on to the database.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use slsk_core::api::{Command, ConnectionState, Event, SearchId};
use slsk_core::remote::MAX_RANGES;
use slsk_core::state::AppState;
use slsk_core::{Client, EventReceiver};
use slsk_model::alert::{Alert, alert_for};
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

use crate::metrics::Metrics;
use crate::search::Pace;
use crate::store::{Account, Recorder, Restored, Store, Write};

/// Events one slow front-end may fall behind by before it is sent the whole
/// state again instead.
const EVENT_BACKLOG: usize = 4096;
/// Alerts the web push sender may fall behind by.
const ALERT_BACKLOG: usize = 256;

pub struct Hub {
    client: Client,
    inner: Mutex<Inner>,
    events: broadcast::Sender<Arc<Event>>,
    alerts: broadcast::Sender<Arc<Alert>>,
    web_sessions: AtomicUsize,
    ready: watch::Sender<bool>,
    closing: watch::Sender<bool>,
    store: Option<Store>,
    pace: Mutex<Pace>,
    metrics: Metrics,
}

struct Inner {
    state: AppState,
    /// Search id ranges in use. Range 0 is never handed out.
    ranges: BTreeSet<u32>,
    recorder: Recorder,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub logged_in_as: Option<String>,
    pub active_transfers: usize,
}

pub struct WebSession {
    hub: Arc<Hub>,
}

impl Drop for WebSession {
    fn drop(&mut self) {
        self.hub.web_sessions.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What a front-end gets when it attaches, or catches up after falling
/// behind: the state so far and every event after it, with none missed.
pub struct Subscription {
    pub state: AppState,
    pub events: broadcast::Receiver<Arc<Event>>,
}

impl Hub {
    #[must_use]
    pub fn new(client: Client) -> Arc<Self> {
        Self::build(client, None, Recorder::default())
    }

    /// A hub that saves chat and rooms to `store` and starts from what it
    /// had. Call it before reading engine events, so the restored lines
    /// come before any new ones.
    #[must_use]
    pub fn with_store(client: Client, store: Store, restored: &Restored) -> Arc<Self> {
        let hub = Self::build(client, Some(store), Recorder::new(restored));
        hub.publish(restored.history_event());
        hub
    }

    fn build(client: Client, store: Option<Store>, recorder: Recorder) -> Arc<Self> {
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        Arc::new(Self {
            client,
            inner: Mutex::new(Inner {
                state: AppState::default(),
                ranges: BTreeSet::new(),
                recorder,
            }),
            events,
            alerts: broadcast::channel(ALERT_BACKLOG).0,
            web_sessions: AtomicUsize::new(0),
            ready: watch::Sender::new(false),
            closing: watch::Sender::new(false),
            store,
            pace: Mutex::default(),
            metrics: Metrics::default(),
        })
    }

    /// The database, when `seekd` was given one.
    #[must_use]
    pub fn store(&self) -> Option<&Store> {
        self.store.as_ref()
    }

    /// Saves `account` once a login with it succeeds. Does nothing without
    /// a store.
    pub fn remember_account(&self, account: Account) {
        if self.store.is_some() {
            self.inner().recorder.remember(account);
        }
    }

    /// Forgets the saved login, and one waiting to be saved.
    pub fn forget_account(&self) {
        if let Some(store) = &self.store {
            self.inner().recorder.forget();
            store.write(Write::ForgetAccount);
        }
    }

    /// Forgets the saved login when a front-end logs in as someone else.
    pub fn connecting_as(&self, username: &str) {
        let Some(store) = &self.store else {
            return;
        };
        let forget = self.inner().recorder.connecting_as(username);
        if forget {
            store.write(Write::ForgetAccount);
        }
    }

    /// Who the saved login is for, unless it was forgotten since `seekd`
    /// started.
    #[must_use]
    pub fn saved_username(&self) -> Option<String> {
        self.inner().recorder.saved_username().map(str::to_owned)
    }

    /// The appearance settings in force, or the defaults before the engine
    /// has sent its settings.
    pub fn appearance(&self) -> slsk_config::settings::Appearance {
        self.inner()
            .state
            .settings
            .as_ref()
            .map_or_else(slsk_config::settings::Appearance::default, |settings| {
                settings.appearance.clone()
            })
    }

    /// What the tray icon shows.
    #[must_use]
    pub fn status(&self) -> Status {
        let inner = self.inner();
        let logged_in_as = match &inner.state.connection {
            ConnectionState::LoggedIn { username, .. } => Some(username.clone()),
            _ => None,
        };
        let active_transfers = inner
            .state
            .transfers
            .values()
            .filter(|transfer| !transfer.state.is_finished())
            .count();
        Status {
            logged_in_as,
            active_transfers,
        }
    }

    pub(crate) fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// True once the engine has reported its settings.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        *self.ready.borrow()
    }

    pub fn ready(&self) -> watch::Receiver<bool> {
        self.ready.subscribe()
    }

    /// Tells every attached front-end that seekd is stopping.
    pub fn close(&self) {
        self.closing.send_replace(true);
    }

    /// Becomes true once [`Hub::close`] was called.
    pub fn closing(&self) -> watch::Receiver<bool> {
        self.closing.subscribe()
    }

    #[must_use]
    pub fn subscribe(&self) -> Subscription {
        let inner = self.inner();
        Subscription {
            state: inner.state.shared(),
            events: self.events.subscribe(),
        }
    }

    /// Events from now on, for waiting on an answer without copying the
    /// state.
    pub fn events(&self) -> broadcast::Receiver<Arc<Event>> {
        self.events.subscribe()
    }

    /// The notification each engine event calls for, as
    /// [`slsk_model::alert::alert_for`] decides it.
    pub fn alerts(&self) -> broadcast::Receiver<Arc<Alert>> {
        self.alerts.subscribe()
    }

    /// Counts a web UI tab as attached until the guard is dropped. A tab
    /// shows notifications itself, so web push waits until none is left.
    #[must_use]
    pub fn attach_web(self: &Arc<Self>) -> WebSession {
        self.web_sessions.fetch_add(1, Ordering::SeqCst);
        WebSession { hub: self.clone() }
    }

    #[must_use]
    pub fn web_sessions(&self) -> usize {
        self.web_sessions.load(Ordering::SeqCst)
    }

    /// Looks at the shared state without copying it. `read` runs under the
    /// hub's lock, so it must be quick.
    pub fn read_state<R>(&self, read: impl FnOnce(&AppState) -> R) -> R {
        read(&self.inner().state)
    }

    /// The lowest free search id range, or `None` when every one is taken.
    #[must_use]
    pub fn take_range(&self) -> Option<u32> {
        let mut inner = self.inner();
        let range = (1..MAX_RANGES).find(|range| !inner.ranges.contains(range))?;
        inner.ranges.insert(range);
        Some(range)
    }

    pub fn release_range(&self, range: u32) {
        self.inner().ranges.remove(&range);
    }

    pub fn send(&self, command: Command) {
        if matches!(command, Command::Search { .. }) {
            self.pace().count(Instant::now());
        }
        self.client.send(command);
    }

    /// Starts a search unless there were too many lately, whoever asked for
    /// them; then it says how long until there's room.
    pub fn try_search(&self, id: SearchId, query: &str) -> Result<(), Duration> {
        self.pace().take(Instant::now())?;
        self.client.send(Command::Search {
            id,
            query: query.to_owned(),
        });
        Ok(())
    }

    fn pace(&self) -> MutexGuard<'_, Pace> {
        self.pace.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Folds one engine event into the shared state and passes it on. The
    /// lock is held for both so a front-end attaching at the same moment
    /// sees the event either in its state or on its channel, never both.
    pub fn publish(&self, event: Event) {
        // The store knows the gaps from before this run too.
        if self.store.is_some() && matches!(event, Event::GapRecorded(_)) {
            return;
        }
        let mut inner = self.inner();
        let mut gap = None;
        let mut rejoin = Vec::new();
        if let Some(store) = &self.store {
            let observed = inner.recorder.observe(&event, SystemTime::now());
            for write in observed.writes {
                store.write(write);
            }
            gap = observed.gap;
            rejoin = observed.rejoin;
        }
        if let Some(alert) = alert_for(&inner.state, &event) {
            let _ = self.alerts.send(Arc::new(alert));
        }
        self.fold(&mut inner, event);
        if let Some(gap) = gap {
            self.fold(&mut inner, Event::GapRecorded(gap));
        }
        if !rejoin.is_empty() {
            // The engine joins these by itself, and would join them twice.
            if let Some(settings) = &inner.state.settings {
                rejoin.retain(|room| !settings.chat.auto_join_rooms.contains(room));
            }
        }
        drop(inner);
        for room in rejoin {
            self.send(Command::JoinRoom(room));
        }
    }

    fn fold(&self, inner: &mut Inner, event: Event) {
        self.metrics.observe(&inner.state, &event);
        inner.state.apply(&event);
        // Browses and user info belong to the front-end that asked; the
        // shared copy would only grow.
        inner.state.browses.clear();
        inner.state.user_infos.clear();
        inner.state.user_info_failures.clear();
        if matches!(event, Event::SettingsChanged(_)) {
            self.ready.send_replace(true);
        }
        let _ = self.events.send(Arc::new(event));
    }

    /// Reads engine events until the engine stops.
    pub async fn run(self: Arc<Self>, mut events: EventReceiver) {
        while let Some(event) = events.recv().await {
            self.publish(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use slsk_core::api::{ConnectionState, NoticeLevel, UserInfo};

    use super::*;

    fn hub() -> Arc<Hub> {
        Hub::new(Client::detached().client)
    }

    #[test]
    fn ranges_are_unique_and_reused() {
        let hub = hub();
        let a = hub.take_range().unwrap();
        let b = hub.take_range().unwrap();
        assert_ne!(a, b);
        assert_ne!(a, 0);
        hub.release_range(a);
        assert_eq!(hub.take_range(), Some(a));
    }

    #[test]
    fn a_late_subscriber_gets_the_state_then_new_events() {
        let hub = hub();
        hub.publish(Event::Connection(ConnectionState::Connecting));
        let mut subscription = hub.subscribe();
        assert_eq!(subscription.state.connection, ConnectionState::Connecting);
        hub.publish(Event::Notice {
            level: NoticeLevel::Info,
            text: "hi".into(),
        });
        let event = subscription.events.try_recv().unwrap();
        assert!(matches!(*event, Event::Notice { .. }));
        assert!(subscription.events.try_recv().is_err());
    }

    #[test]
    fn per_front_end_views_stay_out_of_the_shared_state() {
        let hub = hub();
        hub.publish(Event::UserInfo {
            username: "bob".into(),
            info: UserInfo {
                description: String::new(),
                picture: Some(vec![0; 1000]),
                upload_slots: 1,
                queue_size: 0,
                slots_free: true,
            },
        });
        hub.publish(Event::BrowseFailed {
            username: "bob".into(),
            reason: "gone".into(),
        });
        hub.publish(Event::SearchResults {
            id: SearchId(1),
            results: Vec::new(),
        });
        let state = hub.subscribe().state;
        assert!(state.user_infos.is_empty(), "{:?}", state.user_infos);
        assert!(state.browses.is_empty(), "{:?}", state.browses);
        assert!(state.searches.is_empty(), "{:?}", state.searches);
    }

    #[test]
    fn events_that_call_for_a_notification_are_passed_on_as_alerts() {
        let hub = hub();
        let mut alerts = hub.alerts();
        hub.publish(Event::SharesBrowsed {
            username: "bob".into(),
            allowed: true,
            folder: None,
        });
        hub.publish(Event::Notice {
            level: NoticeLevel::Info,
            text: "hi".into(),
        });
        assert_eq!(
            alerts.try_recv().unwrap().title,
            "bob is browsing your shares"
        );
        assert!(alerts.try_recv().is_err());
    }

    #[test]
    fn web_sessions_count_until_their_guard_goes() {
        let hub = hub();
        let first = hub.attach_web();
        let second = hub.attach_web();
        assert_eq!(hub.web_sessions(), 2);
        drop(first);
        drop(second);
        assert_eq!(hub.web_sessions(), 0);
    }

    #[test]
    fn ready_after_the_first_settings() {
        let hub = hub();
        assert!(!hub.is_ready());
        hub.publish(Event::SettingsChanged(Box::default()));
        assert!(hub.is_ready());
    }
}
