//! What the terminal writes to get attention for an alert: the bell, or a
//! desktop notification through OSC 9 (`iTerm2`, `WezTerm`, kitty, Ghostty,
//! Windows Terminal) or OSC 777 (rxvt, foot). Terminals that know neither
//! ignore the sequence.

use slsk_config::settings::TerminalAlert;
use slsk_core::alert::Alert;

const BELL: &str = "\x07";
/// Keeps a notification to a line or two; terminals cut long ones anyway.
const MAX_CHARS: usize = 160;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DesktopEscape {
    #[default]
    Osc9,
    Osc777,
}

impl DesktopEscape {
    /// OSC 777 for the terminals that use it, from `$TERM`.
    #[must_use]
    pub fn for_term(term: &str) -> Self {
        if term.starts_with("rxvt") || term.starts_with("foot") {
            Self::Osc777
        } else {
            Self::Osc9
        }
    }
}

/// The bytes to write between frames, or `None` when alerts only show in
/// the notice line.
#[must_use]
pub fn terminal_output(
    setting: TerminalAlert,
    escape: DesktopEscape,
    alert: &Alert,
) -> Option<String> {
    match setting {
        TerminalAlert::Off => None,
        TerminalAlert::Bell => Some(BELL.to_owned()),
        TerminalAlert::Desktop => Some(match escape {
            DesktopEscape::Osc9 => format!(
                "\x1b]9;{}\x07",
                clean(&format!("{}: {}", alert.title, alert.body))
            ),
            DesktopEscape::Osc777 => format!(
                "\x1b]777;notify;{};{}\x07",
                clean(&alert.title).replace(';', ","),
                clean(&alert.body)
            ),
        }),
    }
}

/// Usernames and chat lines come from other people, so control characters
/// that could end the sequence and start one of their own become spaces.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use slsk_core::alert::{AlertKind, AlertTarget};

    use super::*;

    fn alert(title: &str, body: &str) -> Alert {
        Alert {
            kind: AlertKind::PrivateMessage,
            title: title.into(),
            body: body.into(),
            target: AlertTarget::PrivateChat("erin".into()),
        }
    }

    #[test]
    fn each_setting_writes_its_own_sequence() {
        let hi = alert("Message from erin", "hi");
        assert_eq!(
            terminal_output(TerminalAlert::Off, DesktopEscape::Osc9, &hi),
            None
        );
        assert_eq!(
            terminal_output(TerminalAlert::Bell, DesktopEscape::Osc9, &hi).as_deref(),
            Some("\x07")
        );
        assert_eq!(
            terminal_output(TerminalAlert::Desktop, DesktopEscape::Osc9, &hi).as_deref(),
            Some("\x1b]9;Message from erin: hi\x07")
        );
        assert_eq!(
            terminal_output(TerminalAlert::Desktop, DesktopEscape::Osc777, &hi).as_deref(),
            Some("\x1b]777;notify;Message from erin;hi\x07")
        );
    }

    #[test]
    fn remote_text_cannot_break_out_of_the_sequence() {
        let nasty = alert("from a;b", "x\x07\x1b]52;c;evil\x1b\\\ny");
        let osc9 = terminal_output(TerminalAlert::Desktop, DesktopEscape::Osc9, &nasty).unwrap();
        let inner = &osc9[4..osc9.len() - 1];
        assert!(!inner.chars().any(char::is_control), "{osc9:?}");
        let osc777 =
            terminal_output(TerminalAlert::Desktop, DesktopEscape::Osc777, &nasty).unwrap();
        assert!(
            osc777.starts_with("\x1b]777;notify;from a,b;"),
            "{osc777:?}"
        );
    }

    #[test]
    fn rxvt_and_foot_get_osc_777() {
        assert_eq!(DesktopEscape::for_term("foot"), DesktopEscape::Osc777);
        assert_eq!(
            DesktopEscape::for_term("rxvt-unicode-256color"),
            DesktopEscape::Osc777
        );
        assert_eq!(
            DesktopEscape::for_term("xterm-ghostty"),
            DesktopEscape::Osc9
        );
    }
}
