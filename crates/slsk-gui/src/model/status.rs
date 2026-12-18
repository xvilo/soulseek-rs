//! Short descriptions of the connection and port for the status bar and the
//! login screen.

use slsk_core::api::{ConnectionState, PortStatus};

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

pub fn port_label(port: &PortStatus) -> String {
    match port {
        PortStatus::Unknown => "Port: checking".into(),
        PortStatus::Mapped { external_port } => format!("Port {external_port} open"),
        PortStatus::Unmapped => "Port not confirmed".into(),
        PortStatus::Failed { reason } => format!("Port closed: {reason}"),
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(port_label(&PortStatus::Unknown), "Port: checking");
        assert_eq!(
            port_label(&PortStatus::Mapped {
                external_port: 2234
            }),
            "Port 2234 open"
        );
        assert_eq!(port_label(&PortStatus::Unmapped), "Port not confirmed");
        assert_eq!(
            port_label(&PortStatus::Failed {
                reason: "no router".into()
            }),
            "Port closed: no router"
        );
    }
}
