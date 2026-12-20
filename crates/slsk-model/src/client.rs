//! The handle a front-end holds. Whatever answers it, an engine thread or a
//! connection to `seekd`, runs on its own thread with its own async
//! runtime, so front-ends don't need one.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::mpsc;

use crate::api::{Command, Event, SearchId};

pub type EventReceiver = mpsc::UnboundedReceiver<Event>;

#[derive(Debug, Clone)]
pub struct Client {
    commands: mpsc::UnboundedSender<Command>,
    next_search_id: Arc<AtomicU32>,
    /// Hears once the engine has saved its state and stopped.
    engine_stopped: Arc<Mutex<Option<Receiver<()>>>>,
}

/// A client with no engine behind it, for UI tests and previews. Commands
/// the UI sends appear on `commands`; events sent on `events` reach the UI.
pub struct DetachedClient {
    pub client: Client,
    pub commands: mpsc::UnboundedReceiver<Command>,
    pub events: mpsc::UnboundedSender<Event>,
    pub event_receiver: EventReceiver,
}

impl Client {
    #[must_use]
    pub fn detached() -> DetachedClient {
        let (command_tx, commands) = mpsc::unbounded_channel();
        let (events, event_receiver) = mpsc::unbounded_channel();
        DetachedClient {
            client: Self::from_sender(command_tx),
            commands,
            events,
            event_receiver,
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn from_sender(commands: mpsc::UnboundedSender<Command>) -> Self {
        Self::with_search_ids(commands, Arc::new(AtomicU32::new(1)))
    }

    /// A client whose search ids come from `next_search_id`, which an
    /// attached front-end shares with the task that talks to the daemon.
    #[doc(hidden)]
    #[must_use]
    pub fn with_search_ids(
        commands: mpsc::UnboundedSender<Command>,
        next_search_id: Arc<AtomicU32>,
    ) -> Self {
        Self {
            commands,
            next_search_id,
            engine_stopped: Arc::new(Mutex::new(None)),
        }
    }

    /// `stopped` hears once whatever runs behind this client has finished.
    #[doc(hidden)]
    pub fn set_stopped(&self, stopped: Receiver<()>) {
        *self.engine_stopped.lock().expect("engine thread lock") = Some(stopped);
    }

    /// Sending fails only after the engine has stopped, which happens when
    /// the app is quitting, so the error is ignored.
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Stops the engine and waits up to `timeout` for it to save its state.
    /// Returns false if it was still running when the time ran out. Call it
    /// when the app quits; without it, the last second of download-queue
    /// changes may not reach the disk.
    ///
    /// # Panics
    /// If another thread panicked while shutting the engine down.
    #[must_use]
    pub fn shutdown(&self, timeout: Duration) -> bool {
        self.send(Command::Shutdown);
        let Some(stopped) = self
            .engine_stopped
            .lock()
            .expect("engine thread lock")
            .take()
        else {
            return true;
        };
        stopped.recv_timeout(timeout).is_ok()
    }

    #[must_use]
    pub fn search(&self, query: &str) -> SearchId {
        let id = SearchId(self.next_search_id.fetch_add(1, Ordering::Relaxed));
        self.send(Command::Search {
            id,
            query: query.to_owned(),
        });
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ids_are_unique_and_commands_arrive() {
        let detached = Client::detached();
        let a = detached.client.search("one");
        let b = detached.client.search("two");
        assert_ne!(a, b);
        let mut commands = detached.commands;
        assert_eq!(
            commands.try_recv().unwrap(),
            Command::Search {
                id: a,
                query: "one".into()
            }
        );
    }
}
