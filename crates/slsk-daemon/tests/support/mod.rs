// The fake Soulseek server and peer the engine tests use, shared rather than copied.
#![allow(dead_code)]

use std::time::Duration;

pub const TIMEOUT: Duration = Duration::from_secs(5);

#[path = "../../../slsk-core/tests/support/fake_server.rs"]
pub mod fake_server;

#[path = "../../../slsk-core/tests/support/fake_peer.rs"]
pub mod fake_peer;

#[cfg(feature = "postgres")]
pub mod database;
