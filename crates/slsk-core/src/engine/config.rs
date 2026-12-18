use std::time::Duration;

/// Timings the engine uses. Tests shorten them so they don't wait minutes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineConfig {
    /// How long to wait before each reconnect attempt. The last value is
    /// repeated for every attempt after it.
    pub reconnect_delays: Vec<Duration>,
    /// How often to ping the server while logged in.
    pub keepalive_interval: Duration,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            reconnect_delays: [5, 10, 30, 60].map(Duration::from_secs).to_vec(),
            keepalive_interval: Duration::from_mins(5),
        }
    }
}

impl EngineConfig {
    /// `attempt` counts from 0 for the first retry.
    #[must_use]
    pub fn reconnect_delay(&self, attempt: usize) -> Duration {
        let last = self.reconnect_delays.len().saturating_sub(1);
        self.reconnect_delays
            .get(attempt.min(last))
            .copied()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_backs_off_then_stays_at_a_minute() {
        let config = EngineConfig::default();
        let delays: Vec<u64> = (0..6)
            .map(|attempt| config.reconnect_delay(attempt).as_secs())
            .collect();
        assert_eq!(delays, [5, 10, 30, 60, 60, 60]);
    }

    #[test]
    fn empty_schedule_retries_at_once() {
        let config = EngineConfig {
            reconnect_delays: Vec::new(),
            ..EngineConfig::default()
        };
        assert_eq!(config.reconnect_delay(3), Duration::ZERO);
    }
}
