use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use crate::stats::EngineStats;

/// Timings and limits the engine uses. Tests shorten the timings so they
/// don't wait minutes, and keep the engine off the real network.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// How long to wait before each reconnect attempt. The last value is
    /// repeated for every attempt after it.
    pub reconnect_delays: Vec<Duration>,
    pub keepalive_interval: Duration,
    /// How long the server may take to answer our login before the attempt
    /// counts as failed. The real server sometimes takes more than 30 seconds
    /// to accept the connection and answer when it is busy.
    pub login_timeout: Duration,
    /// The server connection counts as lost when nothing has arrived on it
    /// for this long. The server answers every keepalive ping, so this
    /// should be a little over one `keepalive_interval`. The clock stops
    /// while the computer sleeps, so it counts from waking up.
    pub server_silence_timeout: Duration,
    /// The address the peer listener binds to, with the port from the
    /// settings.
    pub listen_ip: Ipv4Addr,
    pub port_mapping: PortMappingMode,
    /// How long to wait for the router to answer a port-mapping request.
    pub port_mapping_timeout: Duration,
    pub port_mapping_lease: Duration,
    /// The page that tells whether a port on our address can be reached from
    /// the internet, asked with `?port=`. `None` never checks.
    pub port_checker: Option<String>,
    /// How long the page may take, which includes its own attempt to reach
    /// us.
    pub port_check_timeout: Duration,
    /// How long after finding the port closed to check once more. In
    /// Kubernetes, connections get through only a moment after we log in.
    pub port_recheck_delay: Duration,
    /// How long reaching a peer may take, direct and through the server
    /// together, before the peer counts as unreachable.
    pub peer_connect_timeout: Duration,
    /// A peer connection with no traffic either way for this long is closed.
    pub peer_idle_timeout: Duration,
    /// How long a browse or user-info request waits for the peer's answer.
    pub peer_request_timeout: Duration,
    /// A browse or user-info request sent on a connection that had been
    /// quiet this long is sent again on a new connection if nothing at all
    /// arrives within this time, since a quiet connection may have died
    /// without either side noticing.
    pub stale_request_timeout: Duration,
    pub max_peer_connections: usize,
    /// Accepted connections that haven't said who they are yet. More are
    /// closed at once, so silent sockets can't use up our file descriptors.
    pub max_pending_handshakes: usize,
    /// Connections we are opening that aren't up yet. Beyond this, answers
    /// to other users' searches are dropped and the server's requests to
    /// connect to a peer are declined.
    pub max_pending_connects: usize,
    /// The largest message a peer may send, other than a shared file list
    /// we asked for.
    pub max_peer_message_len: usize,
    /// The largest shared file list we read from a peer we asked.
    pub max_file_list_len: usize,
    /// How long a peer browsing us before our shares have loaded for the
    /// first time waits for them, before getting an empty list.
    pub first_share_load_wait: Duration,
    pub max_results_per_search: usize,
    /// How long each step of starting a transfer may take: the token and
    /// offset on a file connection, and the uploader's connection after we
    /// accepted their offer.
    pub file_handshake_timeout: Duration,
    /// How long a download waits before asking the uploader again after a
    /// failed attempt.
    pub transfer_retry_delay: Duration,
    /// Failed attempts in a row, none of them receiving any data, before a
    /// download is marked failed.
    pub max_transfer_retries: u32,
    /// Changes to the download list are written to disk at most this often.
    pub transfer_save_delay: Duration,
    /// How often a running transfer reports its progress.
    pub transfer_progress_interval: Duration,
    /// How often queued downloads are asked about again, in case the
    /// uploader lost them or their place changed.
    pub download_queue_check_interval: Duration,
    /// Unfinished uploads we keep for everyone together. Peers name
    /// themselves, so the per-user limit alone doesn't bound the queue.
    pub max_queued_uploads: usize,
    /// Users who may have unfinished uploads at the same time.
    pub max_queuing_users: usize,
    /// Another user browsing us is reported at most this often, so one
    /// browse session of many folder requests is one event.
    pub browse_report_interval: Duration,
    /// Where the engine keeps its counts. Hold on to a clone to read them.
    pub stats: Arc<EngineStats>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortMappingMode {
    Upnp,
    /// Never talk to the router, as if it had no `UPnP`.
    Disabled,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            reconnect_delays: [5, 10, 30, 60].map(Duration::from_secs).to_vec(),
            keepalive_interval: Duration::from_mins(5),
            login_timeout: Duration::from_mins(2),
            server_silence_timeout: Duration::from_mins(7),
            listen_ip: Ipv4Addr::UNSPECIFIED,
            port_mapping: PortMappingMode::Upnp,
            port_mapping_timeout: Duration::from_secs(5),
            port_mapping_lease: Duration::from_hours(1),
            port_checker: Some("https://www.slsknet.org/porttest.php".into()),
            port_check_timeout: Duration::from_secs(30),
            port_recheck_delay: Duration::from_secs(15),
            peer_connect_timeout: Duration::from_secs(20),
            peer_idle_timeout: Duration::from_mins(2),
            peer_request_timeout: Duration::from_mins(2),
            stale_request_timeout: Duration::from_secs(20),
            max_peer_connections: 200,
            max_pending_handshakes: 100,
            max_pending_connects: 100,
            max_peer_message_len: 64 * 1024 * 1024,
            max_file_list_len: slsk_proto::peer::MAX_FILE_LIST_MESSAGE_LEN,
            first_share_load_wait: Duration::from_mins(1),
            max_results_per_search: 2000,
            file_handshake_timeout: Duration::from_mins(1),
            transfer_retry_delay: Duration::from_secs(30),
            max_transfer_retries: 5,
            transfer_save_delay: Duration::from_secs(1),
            transfer_progress_interval: Duration::from_millis(250),
            download_queue_check_interval: Duration::from_mins(5),
            max_queued_uploads: 5000,
            max_queuing_users: 500,
            browse_report_interval: Duration::from_mins(1),
            stats: Arc::default(),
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
