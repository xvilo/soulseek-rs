//! Asking Soulseek's website whether other users can reach our listen port.
//! The site connects back to the address the question came from and answers
//! with a web page, so this is a real test from the internet, unlike the
//! router's word in [`super::port_mapping`].

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ureq::Agent;
use ureq::config::IpFamily;
use ureq::tls::TlsConfig;

use super::inbox::Background;
use super::{Engine, PortStatus};
use crate::api::{Event, PortCheck};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ANSWER_LEN: u64 = 256 * 1024;

#[derive(Default)]
pub(super) struct PortChecks {
    /// The newest check. An answer to an earlier one is about a port or
    /// router setting we no longer have.
    last: u64,
    running: bool,
    /// Whether the front-ends show an outcome that would be wrong for
    /// another port.
    reported: bool,
}

impl Engine {
    /// Checks the port once we're logged in and the router has answered.
    /// Earlier, the port could be closed only because it isn't mapped yet.
    /// Whatever else lets connections through may need a moment too, so a
    /// closed port gets a second chance.
    pub(super) fn port_settled(&mut self) {
        if self.session.is_logged_in() && self.port_status != PortStatus::Unknown {
            self.start_port_check(Some(self.config.port_recheck_delay));
        }
    }

    pub(super) fn check_port(&mut self) {
        self.start_port_check(None);
    }

    fn start_port_check(&mut self, recheck_delay: Option<Duration>) {
        let Some(url) = self.config.port_checker.clone() else {
            return;
        };
        let Some(port) = self.listener.as_ref().map(|listener| listener.port) else {
            return;
        };
        if self.port_checks.running {
            return;
        }
        self.port_checks.last += 1;
        self.port_checks.running = true;
        self.port_checks.reported = true;
        self.emit(Event::PortCheck(Some(PortCheck::Checking)));

        let id = self.port_checks.last;
        let timeout = self.config.port_check_timeout;
        let release = self.port_release.take();
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            // Checking before the router has closed the old port would find
            // it open one last time.
            if let Some(release) = release {
                let _ = release.await;
            }
            let mut outcome = check(url.clone(), port, timeout).await;
            if let (PortCheck::Closed { .. }, Some(delay)) = (&outcome, recheck_delay) {
                tokio::time::sleep(delay).await;
                outcome = check(url, port, timeout).await;
            }
            let _ = inbox.send(Background::PortCheck { id, outcome });
        });
    }

    pub(super) fn port_checked(&mut self, id: u64, outcome: PortCheck) {
        if id == self.port_checks.last && self.port_checks.running {
            self.port_checks.running = false;
            self.emit(Event::PortCheck(Some(outcome)));
        }
    }

    pub(super) fn forget_port_check(&mut self) {
        self.port_checks.running = false;
        if std::mem::take(&mut self.port_checks.reported) {
            self.emit(Event::PortCheck(None));
        }
    }
}

async fn check(url: String, port: u16, timeout: Duration) -> PortCheck {
    let answer = tokio::task::spawn_blocking(move || ask(&url, port, timeout)).await;
    let checked_at = SystemTime::now();
    match answer {
        Ok(Ok(page)) => match reachable(&page, port) {
            Some(true) => PortCheck::Open { port, checked_at },
            Some(false) => PortCheck::Closed { port, checked_at },
            None => {
                tracing::warn!("could not read the answer of Soulseek's port checker");
                failed("Soulseek's port checker gave an answer Seek doesn't understand")
            }
        },
        Ok(Err(err)) => {
            tracing::warn!(%err, "could not check the port");
            failed("Soulseek's port checker didn't answer")
        }
        Err(err) => {
            tracing::warn!(%err, "the port check stopped");
            failed("The check stopped unexpectedly")
        }
    }
}

fn failed(reason: &str) -> PortCheck {
    PortCheck::Failed {
        reason: reason.into(),
    }
}

/// Goes over IPv4 and around any proxy: the site tests the address it hears
/// from, and that has to be the one we listen on.
fn ask(url: &str, port: u16, timeout: Duration) -> Result<String, ureq::Error> {
    agent(timeout)
        .get(url)
        .query("port", port.to_string())
        .call()?
        .body_mut()
        .with_config()
        .limit(MAX_ANSWER_LEN)
        .lossy_utf8(true)
        .read_to_string()
}

// Ring is already in the build through other crates; ureq's default,
// aws-lc, would need cmake and NASM on Windows. Its deprecation is only about
// post-quantum key exchange, which a port number doesn't need.
#[allow(deprecated)]
fn agent(timeout: Duration) -> Agent {
    let tls = TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    Agent::config_builder()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(CONNECT_TIMEOUT.min(timeout)))
        .ip_family(IpFamily::Ipv4Only)
        .proxy(None)
        .user_agent("Seek")
        .tls_config(tls)
        .build()
        .new_agent()
}

/// Finds "Port: 2234/tcp open" or "Port: 2234/tcp CLOSED" in the page.
fn reachable(page: &str, port: u16) -> Option<bool> {
    let page = page.to_ascii_lowercase();
    let (_, verdict) = page.split_once(&format!("port: {port}/tcp "))?;
    if verdict.starts_with("open") {
        Some(true)
    } else if verdict.starts_with("closed") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_verdict_for_our_port_only() {
        let open = "<br>IP: 192.0.2.7 Port: 2234/tcp open. Your router and Soulseek client is";
        let closed = "<br>IP: 192.0.2.7 Port: 2235/tcp CLOSED. Your router and/or Soulseek";
        assert_eq!(reachable(open, 2234), Some(true));
        assert_eq!(reachable(closed, 2235), Some(false));
        assert_eq!(reachable(open, 234), None);
        assert_eq!(reachable("Port: 2234/tcp unknown", 2234), None);
        assert_eq!(reachable("<html>Down for maintenance</html>", 2234), None);
    }
}
