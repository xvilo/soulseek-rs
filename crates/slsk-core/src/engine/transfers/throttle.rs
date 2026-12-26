//! Global speed limits: one token bucket per direction, shared by every
//! running transfer in that direction.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

use crate::stats::Count;

/// Bytes per second; `None` means no limit. The bucket holds at most one
/// second's worth, so a quiet spell doesn't allow a long burst after it.
const NANOS_PER_SEC: i128 = 1_000_000_000;

#[derive(Debug)]
pub(super) struct Bucket {
    rate: Option<u64>,
    available: i128,
    last: Instant,
}

impl Bucket {
    pub fn new(rate: Option<u64>, now: Instant) -> Self {
        Self {
            rate,
            available: rate.map_or(0, i128::from),
            last: now,
        }
    }

    pub fn set_rate(&mut self, rate: Option<u64>, now: Instant) {
        *self = Self::new(rate, now);
    }

    /// Takes `bytes` and says how long to wait before sending them. The
    /// bucket may go into debt, which later callers wait off.
    pub fn reserve(&mut self, bytes: u64, now: Instant) -> Duration {
        let Some(rate) = self.rate.map(i128::from) else {
            return Duration::ZERO;
        };
        let elapsed = i128::try_from(now.saturating_duration_since(self.last).as_nanos())
            .unwrap_or(i128::MAX / 2);
        self.last = now;
        self.available = (self.available + rate * elapsed / NANOS_PER_SEC).min(rate);
        self.available -= i128::from(bytes);
        if self.available >= 0 {
            return Duration::ZERO;
        }
        let wait_nanos = (-self.available * NANOS_PER_SEC + rate - 1) / rate;
        Duration::from_nanos(u64::try_from(wait_nanos).unwrap_or(u64::MAX))
    }
}

#[derive(Debug)]
pub(super) struct Throttle {
    bucket: Mutex<Bucket>,
    moved: Arc<Count>,
}

impl Throttle {
    /// `moved` counts every byte taken, limited or not.
    pub fn new(kib_per_sec: Option<u32>, moved: Arc<Count>) -> Self {
        Self {
            bucket: Mutex::new(Bucket::new(bytes_per_sec(kib_per_sec), Instant::now())),
            moved,
        }
    }

    pub fn set_limit(&self, kib_per_sec: Option<u32>) {
        if let Ok(mut bucket) = self.bucket.lock() {
            bucket.set_rate(bytes_per_sec(kib_per_sec), Instant::now());
        }
    }

    pub async fn take(&self, bytes: u64) {
        self.moved.add(bytes);
        let wait = match self.bucket.lock() {
            Ok(mut bucket) => bucket.reserve(bytes, Instant::now()),
            Err(_) => Duration::ZERO,
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

fn bytes_per_sec(kib_per_sec: Option<u32>) -> Option<u64> {
    kib_per_sec.map(|kib| u64::from(kib.max(1)) * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlimited_never_waits() {
        let now = Instant::now();
        let mut bucket = Bucket::new(None, now);
        assert_eq!(bucket.reserve(u64::MAX, now), Duration::ZERO);
    }

    #[test]
    fn a_full_bucket_lets_one_second_through_then_waits() {
        let start = Instant::now();
        let mut bucket = Bucket::new(Some(1000), start);
        assert_eq!(bucket.reserve(1000, start), Duration::ZERO);
        assert_eq!(bucket.reserve(500, start), Duration::from_millis(500));
        assert_eq!(bucket.reserve(500, start), Duration::from_secs(1));
    }

    #[test]
    fn time_refills_the_bucket_up_to_one_second() {
        let start = Instant::now();
        let mut bucket = Bucket::new(Some(1000), start);
        bucket.reserve(1000, start);
        let later = start + Duration::from_millis(250);
        assert_eq!(bucket.reserve(250, later), Duration::ZERO);
        let much_later = later + Duration::from_secs(10);
        assert_eq!(bucket.reserve(1000, much_later), Duration::ZERO);
        assert_eq!(bucket.reserve(100, much_later), Duration::from_millis(100));
    }

    #[test]
    fn lifting_the_limit_clears_the_debt() {
        let start = Instant::now();
        let mut bucket = Bucket::new(Some(1000), start);
        bucket.reserve(5000, start);
        bucket.set_rate(None, start);
        assert_eq!(bucket.reserve(1, start), Duration::ZERO);
    }

    #[test]
    fn kib_limits_become_bytes() {
        assert_eq!(bytes_per_sec(Some(2)), Some(2048));
        assert_eq!(bytes_per_sec(Some(0)), Some(1024));
        assert_eq!(bytes_per_sec(None), None);
    }
}
