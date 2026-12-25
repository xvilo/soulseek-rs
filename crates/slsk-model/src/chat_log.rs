//! A conversation as it's drawn: its lines, with a note where Seek was
//! offline. The web UI has a copy of `with_gaps` in `web/src/chat.ts`.

use std::time::SystemTime;

use crate::api::{ChatLine, Gap, GapReason};

#[derive(Debug, Clone, PartialEq)]
pub enum LogItem<'a> {
    /// With the line's place in the conversation.
    Line(usize, &'a ChatLine),
    Missing(Missing),
}

/// One gap, or several with no line between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing {
    pub from: SystemTime,
    pub to: SystemTime,
    /// `None` when the gaps had different reasons.
    pub reason: Option<GapReason>,
}

impl Missing {
    /// `format` ends in the time of day, which is all the second time needs
    /// on the same date.
    #[must_use]
    pub fn text(&self, format: impl Fn(SystemTime) -> String) -> String {
        let what = match self.reason {
            Some(GapReason::ServerDisconnected) => "Seek wasn't connected to the Soulseek server",
            Some(GapReason::DaemonDown) | None => "Seek was offline",
        };
        let (from, to) = (format(self.from), format(self.to));
        let to = match (from.rsplit_once(' '), to.rsplit_once(' ')) {
            (Some((day, _)), Some((same_day, time))) if day == same_day => time,
            _ => &to,
        };
        format!("{what} from {from} to {to}; messages may be missing.")
    }
}

/// The lines that say something, with a note where Seek was offline. A gap
/// shows only after a line older than it, so a conversation that started
/// later isn't marked.
#[must_use]
pub fn with_gaps<'a>(
    lines: impl IntoIterator<Item = &'a ChatLine>,
    gaps: impl IntoIterator<Item = &'a Gap>,
) -> Vec<LogItem<'a>> {
    let mut items = Vec::new();
    let mut gaps = gaps.into_iter().peekable();
    for (index, line) in lines.into_iter().enumerate() {
        if !line.is_shown() {
            continue;
        }
        while let Some(gap) = gaps.next_if(|gap| gap.from < line.time) {
            push_gap(&mut items, gap);
        }
        items.push(LogItem::Line(index, line));
    }
    for gap in gaps {
        push_gap(&mut items, gap);
    }
    items
}

fn push_gap(items: &mut Vec<LogItem>, gap: &Gap) {
    match items.last_mut() {
        None => {}
        Some(LogItem::Missing(missing)) => {
            missing.to = missing.to.max(gap.to);
            missing.reason = missing.reason.filter(|reason| *reason == gap.reason);
        }
        Some(LogItem::Line(..)) => items.push(LogItem::Missing(Missing {
            from: gap.from,
            to: gap.to,
            reason: Some(gap.reason),
        })),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn line(secs: u64) -> ChatLine {
        ChatLine {
            username: "carol".into(),
            text: "hi".into(),
            time: at(secs),
            incoming: true,
        }
    }

    fn gap(from: u64, to: u64, reason: GapReason) -> Gap {
        Gap {
            from: at(from),
            to: at(to),
            reason,
        }
    }

    fn missing(from: u64, to: u64, reason: Option<GapReason>) -> LogItem<'static> {
        LogItem::Missing(Missing {
            from: at(from),
            to: at(to),
            reason,
        })
    }

    #[test]
    fn a_gap_goes_between_the_lines_around_it() {
        let lines = [line(10), line(50)];
        let gaps = [
            gap(1, 5, GapReason::DaemonDown),
            gap(20, 40, GapReason::DaemonDown),
        ];
        assert_eq!(
            with_gaps(&lines, &gaps),
            [
                LogItem::Line(0, &lines[0]),
                missing(20, 40, Some(GapReason::DaemonDown)),
                LogItem::Line(1, &lines[1]),
            ]
        );
    }

    #[test]
    fn gaps_with_no_line_between_them_become_one() {
        let lines = [line(10)];
        let gaps = [
            gap(20, 30, GapReason::ServerDisconnected),
            gap(50, 90, GapReason::DaemonDown),
        ];
        assert_eq!(with_gaps(&lines, &gaps)[1..], [missing(20, 90, None)]);
        assert_eq!(with_gaps(&[], &gaps), []);
    }

    #[test]
    fn the_note_says_why() {
        let note = |reason| {
            let missing = Missing {
                from: at(1),
                to: at(2),
                reason,
            };
            missing.text(|time| format!("t{}", time.duration_since(at(0)).unwrap().as_secs()))
        };
        assert_eq!(
            note(Some(GapReason::ServerDisconnected)),
            "Seek wasn't connected to the Soulseek server from t1 to t2; messages may be missing."
        );
        assert_eq!(
            note(None),
            "Seek was offline from t1 to t2; messages may be missing."
        );
    }

    #[test]
    fn the_date_is_said_once_for_a_gap_within_a_day() {
        let missing = Missing {
            from: at(1),
            to: at(2),
            reason: None,
        };
        let on = |first: &'static str, second: &'static str| {
            missing.text(|time| if time == at(1) { first } else { second }.to_owned())
        };
        assert!(
            on("25 Dec 2026 18:15", "25 Dec 2026 18:30")
                .contains("from 25 Dec 2026 18:15 to 18:30;")
        );
        assert!(on("25 Dec 2026 23:15", "26 Dec 2026 01:30").contains("to 26 Dec 2026 01:30;"));
    }
}
