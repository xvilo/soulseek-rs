//! Short descriptions of the connection and port for the status bar and the
//! login screen.

use jiff::tz::TimeZone;
use slsk_core::api::{ConnectionState, PortCheck, PortStatus};

use super::format::clock;
use super::transfers::Tone;

pub fn connection_label(state: &ConnectionState) -> String {
    match state {
        ConnectionState::Disconnected { reason: None } => "Offline".into(),
        ConnectionState::Disconnected {
            reason: Some(reason),
        } => format!("Offline: {reason}"),
        ConnectionState::Connecting => "Connecting…".into(),
        ConnectionState::Reconnecting {
            retry_in_secs,
            reason,
        } => format!("Reconnecting in {retry_in_secs} s: {reason}"),
        ConnectionState::LoggedIn { username, .. } => format!("Online as {username}"),
    }
}

pub fn connection_tone(state: &ConnectionState) -> Tone {
    match state {
        ConnectionState::Disconnected { reason: None } => Tone::Normal,
        ConnectionState::Disconnected { reason: Some(_) } => Tone::Danger,
        ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => Tone::Warning,
        ConnectionState::LoggedIn { .. } => Tone::Success,
    }
}

/// A check from the internet says more than the router's word, so its
/// outcome goes first.
pub fn port_label(port: &PortStatus, check: Option<&PortCheck>) -> String {
    match check {
        Some(PortCheck::Checking) => return "Port: checking".into(),
        Some(PortCheck::Open { port, .. }) => return format!("Port {port} open"),
        Some(PortCheck::Closed { port, .. }) => return format!("Port {port} closed"),
        Some(PortCheck::Failed { .. }) | None => {}
    }
    match port {
        PortStatus::Unknown => "Port: checking".into(),
        PortStatus::Mapped { external_port } => format!("Port {external_port} open"),
        PortStatus::Unmapped => "Port not confirmed".into(),
        PortStatus::Failed { reason } => format!("Port closed: {reason}"),
    }
}

/// What the last check found, for the settings.
#[derive(Debug, PartialEq, Eq)]
pub struct PortReport {
    pub tone: Tone,
    pub headline: String,
    pub detail: String,
}

pub fn port_report(port: &PortStatus, check: &PortCheck, zone: &TimeZone) -> PortReport {
    let (tone, headline, detail) = match check {
        PortCheck::Checking => (
            Tone::Normal,
            "Checking the port…".into(),
            "Asking Soulseek's website to connect to you".into(),
        ),
        PortCheck::Open { port, checked_at } => (
            Tone::Success,
            format!("Port {port} is open"),
            format!("Checked from the internet at {}", clock(*checked_at, zone)),
        ),
        PortCheck::Closed {
            port: number,
            checked_at,
        } => {
            let checked = format!("Checked from the internet at {}", clock(*checked_at, zone));
            let detail = match port {
                PortStatus::Failed { reason } => format!("{reason}. {checked}"),
                _ => checked,
            };
            (
                Tone::Danger,
                format!("Port {number} is closed: other users can't connect to you"),
                detail,
            )
        }
        PortCheck::Failed { reason } => (
            Tone::Warning,
            "Couldn't check the port".into(),
            reason.clone(),
        ),
    };
    PortReport {
        tone,
        headline,
        detail,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn connection_labels() {
        let cases = [
            (
                ConnectionState::Disconnected { reason: None },
                "Offline",
                Tone::Normal,
            ),
            (
                ConnectionState::Disconnected {
                    reason: Some("Wrong password".into()),
                },
                "Offline: Wrong password",
                Tone::Danger,
            ),
            (ConnectionState::Connecting, "Connecting…", Tone::Warning),
            (
                ConnectionState::Reconnecting {
                    retry_in_secs: 5,
                    reason: "Server closed".into(),
                },
                "Reconnecting in 5 s: Server closed",
                Tone::Warning,
            ),
            (
                ConnectionState::LoggedIn {
                    username: "me".into(),
                    motd: String::new(),
                },
                "Online as me",
                Tone::Success,
            ),
        ];
        for (state, label, tone) in cases {
            assert_eq!(connection_label(&state), label);
            assert_eq!(connection_tone(&state), tone, "{label}");
        }
    }

    #[test]
    fn port_labels() {
        assert_eq!(port_label(&PortStatus::Unknown, None), "Port: checking");
        assert_eq!(
            port_label(
                &PortStatus::Mapped {
                    external_port: 2234
                },
                None
            ),
            "Port 2234 open"
        );
        assert_eq!(
            port_label(&PortStatus::Unmapped, None),
            "Port not confirmed"
        );
        assert_eq!(
            port_label(
                &PortStatus::Failed {
                    reason: "no router".into()
                },
                None
            ),
            "Port closed: no router"
        );
    }

    #[test]
    fn a_check_from_the_internet_outranks_the_router() {
        let checked_at = UNIX_EPOCH + Duration::from_mins(13 * 60 + 5);
        let open = PortCheck::Open {
            port: 2234,
            checked_at,
        };
        let closed = PortCheck::Closed {
            port: 2234,
            checked_at,
        };
        let no_answer = PortCheck::Failed {
            reason: "no answer".into(),
        };
        let mapped = PortStatus::Mapped {
            external_port: 2234,
        };
        let refused = PortStatus::Failed {
            reason: "The router did not answer".into(),
        };
        assert_eq!(port_label(&refused, Some(&open)), "Port 2234 open");
        assert_eq!(port_label(&mapped, Some(&closed)), "Port 2234 closed");
        assert_eq!(port_label(&mapped, Some(&no_answer)), "Port 2234 open");
        assert_eq!(
            port_label(&PortStatus::Unmapped, Some(&PortCheck::Checking)),
            "Port: checking"
        );

        let zone = TimeZone::UTC;
        assert_eq!(
            port_report(&refused, &open, &zone),
            PortReport {
                tone: Tone::Success,
                headline: "Port 2234 is open".into(),
                detail: "Checked from the internet at 13:05".into(),
            }
        );
        assert_eq!(
            port_report(&refused, &closed, &zone).detail,
            "The router did not answer. Checked from the internet at 13:05"
        );
        assert_eq!(
            port_report(&mapped, &no_answer, &zone).headline,
            "Couldn't check the port"
        );
    }
}
