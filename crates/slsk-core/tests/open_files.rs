//! In its own test binary because it changes the limits of the whole
//! process.

// Windows has no RLIMIT_NOFILE; the engine's raise is a no-op there.
#![cfg(unix)]

mod support;

use rlimit::Resource;
use support::{FakeServer, TestClient};

/// What macOS gives an app started from Finder.
const LAUNCHD_SOFT_LIMIT: u64 = 256;

#[tokio::test]
async fn startup_raises_a_low_open_file_limit() {
    let (_, hard) = Resource::NOFILE.get().unwrap();
    assert!(hard > LAUNCHD_SOFT_LIMIT, "the hard limit leaves no room");
    Resource::NOFILE.set(LAUNCHD_SOFT_LIMIT, hard).unwrap();

    let server = FakeServer::start().await;
    let _client = TestClient::start(&server).await;

    let (soft, _) = Resource::NOFILE.get().unwrap();
    assert!(
        soft > LAUNCHD_SOFT_LIMIT && soft <= 10_240,
        "soft limit is {soft}"
    );
}
