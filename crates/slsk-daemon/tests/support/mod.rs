// The fake Soulseek server the engine tests use, shared rather than copied.
#![allow(dead_code)]

use std::time::Duration;

pub const TIMEOUT: Duration = Duration::from_secs(5);

#[path = "../../../slsk-core/tests/support/fake_server.rs"]
pub mod fake_server;

#[cfg(feature = "postgres")]
pub mod database;
