//! Login state: who we're logged in as and whether a dropped connection
//! should be retried.

use std::time::Duration;

use super::EngineConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Credentials {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Offline,
    LoggingIn,
    LoggedIn,
    WaitingToReconnect,
}

#[derive(Debug)]
pub(super) struct Session {
    pub credentials: Option<Credentials>,
    pub phase: Phase,
    /// Set once a login succeeds. Until then a dropped connection is
    /// reported instead of retried, so a typo in the server address doesn't
    /// retry forever.
    pub reconnect: bool,
    pub failed_attempts: usize,
    pub away: bool,
}

impl Session {
    pub fn new() -> Self {
        Self {
            credentials: None,
            phase: Phase::Offline,
            reconnect: false,
            failed_attempts: 0,
            away: false,
        }
    }

    pub fn start_login(&mut self, credentials: Credentials) {
        self.credentials = Some(credentials);
        self.phase = Phase::LoggingIn;
        self.reconnect = false;
        self.failed_attempts = 0;
    }

    pub fn logged_in(&mut self) {
        self.phase = Phase::LoggedIn;
        self.reconnect = true;
        self.failed_attempts = 0;
    }

    pub fn end(&mut self) {
        self.credentials = None;
        self.phase = Phase::Offline;
        self.reconnect = false;
        self.failed_attempts = 0;
    }

    /// Returns how long to wait before the next retry.
    pub fn schedule_retry(&mut self, config: &EngineConfig) -> Duration {
        let delay = config.reconnect_delay(self.failed_attempts);
        self.failed_attempts += 1;
        self.phase = Phase::WaitingToReconnect;
        delay
    }

    pub fn is_logged_in(&self) -> bool {
        self.phase == Phase::LoggedIn
    }

    pub fn username(&self) -> &str {
        self.credentials
            .as_ref()
            .map_or("", |credentials| credentials.username.as_str())
    }
}

/// Turns the server's reason code into a sentence for the user. The codes
/// are listed under Login in the Nicotine+ protocol document.
pub(super) fn login_failure_text(reason: &str, detail: Option<&str>) -> String {
    match (reason, detail) {
        ("INVALIDPASS", _) => "Wrong password".into(),
        ("EMPTYPASSWORD", _) => "The password is empty".into(),
        ("INVALIDUSERNAME", Some(detail)) => format!("Invalid username: {detail}"),
        ("INVALIDUSERNAME", None) => "Invalid username".into(),
        ("INVALIDVERSION", _) => "The server does not accept this client's version".into(),
        ("SVRFULL", _) => "The server is full".into(),
        ("SVRPRIVATE", _) => "The server only accepts existing accounts".into(),
        (other, _) => format!("The server refused the login: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_reasons_read_as_sentences() {
        assert_eq!(login_failure_text("INVALIDPASS", None), "Wrong password");
        assert_eq!(
            login_failure_text("INVALIDUSERNAME", Some("too long")),
            "Invalid username: too long"
        );
        assert_eq!(login_failure_text("SVRFULL", None), "The server is full");
    }

    #[test]
    fn unknown_reason_is_passed_through() {
        assert_eq!(
            login_failure_text("BANNED", None),
            "The server refused the login: BANNED"
        );
    }

    #[test]
    fn each_failed_retry_waits_longer_until_a_login_succeeds() {
        let config = EngineConfig::default();
        let mut session = Session::new();
        let mut next = || session.schedule_retry(&config).as_secs();
        assert_eq!([next(), next(), next()], [5, 10, 30]);
        session.logged_in();
        assert_eq!(session.schedule_retry(&config).as_secs(), 5);
        assert_eq!(session.phase, Phase::WaitingToReconnect);
    }

    #[test]
    fn reconnect_is_armed_only_by_a_successful_login() {
        let mut session = Session::new();
        session.start_login(Credentials {
            username: "me".into(),
            password: "pw".into(),
        });
        assert!(!session.reconnect);
        session.failed_attempts = 3;
        session.logged_in();
        assert!(session.reconnect);
        assert_eq!(session.failed_attempts, 0);
        session.end();
        assert!(!session.reconnect);
        assert_eq!(session.credentials, None);
    }
}
