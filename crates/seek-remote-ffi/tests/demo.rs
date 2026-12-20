//! The demo session the apps offer when there is no seekd to pair with.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use seek_remote::{Area, Connection, RemoteSession, StateListener};

const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Heard(Mutex<Vec<Area>>);

impl StateListener for Heard {
    fn changed(&self, areas: Vec<Area>) {
        self.0.lock().unwrap().extend(areas);
    }
}

impl Heard {
    fn heard(&self, area: Area) -> bool {
        self.0.lock().unwrap().contains(&area)
    }
}

fn until(mut check: impl FnMut() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < TIMEOUT, "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_demo_logs_in_by_itself_and_answers_searches() {
    let heard = Arc::new(Heard::default());
    let session = RemoteSession::demo(heard.clone()).unwrap();

    until(|| matches!(session.connection(), Connection::LoggedIn { .. }));
    let Connection::LoggedIn { username, .. } = session.connection() else {
        unreachable!();
    };
    assert_eq!(username, slsk_demo::DEMO_USERNAME);
    until(|| heard.heard(Area::Connection));
    until(|| !session.transfers().is_empty());

    let id = session.search("boards of canada".into());
    until(|| session.search_results(id).len() > 10);
    until(|| heard.heard(Area::Searches));
    assert!(
        session
            .search_results(id)
            .iter()
            .all(|result| result.file.path.contains("Boards Of Canada"))
    );

    session.log_out();
    until(|| matches!(session.connection(), Connection::LoggedOut { .. }));
    session.log_in("someone".into(), "anything".into());
    until(|| {
        matches!(session.connection(), Connection::LoggedIn { username, .. } if username == "someone")
    });

    session.disconnect();
}
