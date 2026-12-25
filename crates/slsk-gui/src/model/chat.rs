//! Chat helpers: Discord-style message grouping and initials avatars.

use std::time::{Duration, SystemTime};

use slsk_core::api::{ChatLine, Gap};
use slsk_core::chat_content::ChatContent;
use slsk_core::chat_log::{LogItem, Missing, with_gaps};

/// Messages from the same person closer together than this share one header.
/// A `/me` line stands alone, since it says the name itself.
pub const GROUP_GAP: Duration = Duration::from_mins(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageGroup {
    pub username: String,
    pub time: SystemTime,
    /// The chat's lines by index, with what they say if that isn't their
    /// text.
    pub lines: Vec<(usize, Option<ChatContent>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    Group(MessageGroup),
    Missing(Missing),
}

pub fn log_entries<'a>(
    lines: impl IntoIterator<Item = &'a ChatLine>,
    gaps: impl IntoIterator<Item = &'a Gap>,
) -> Vec<LogEntry> {
    let mut entries: Vec<LogEntry> = Vec::new();
    let mut last_time = SystemTime::UNIX_EPOCH;
    for item in with_gaps(lines, gaps) {
        let (index, line) = match item {
            LogItem::Line(index, line) => (index, line),
            LogItem::Missing(missing) => {
                entries.push(LogEntry::Missing(missing));
                continue;
            }
        };
        let content = line.content();
        let is_action = matches!(content, Some(ChatContent::Action(_)));
        let close_in_time = line
            .time
            .duration_since(last_time)
            .is_ok_and(|gap| gap < GROUP_GAP);
        match entries.last_mut() {
            Some(LogEntry::Group(group))
                if group.username == line.username
                    && close_in_time
                    && !is_action
                    && !matches!(group.lines[..], [(_, Some(ChatContent::Action(_)))]) =>
            {
                group.lines.push((index, content));
            }
            _ => entries.push(LogEntry::Group(MessageGroup {
                username: line.username.clone(),
                time: line.time,
                lines: vec![(index, content)],
            })),
        }
        last_time = line.time;
    }
    entries
}

/// Up to two letters: the first letters of the first two words, or the
/// first two letters of a single word.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let letters: String = match words.as_slice() {
        [] => return "?".into(),
        [word] => word.chars().take(2).collect(),
        [first, second, ..] => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .collect(),
    };
    letters.to_uppercase()
}

/// A stable hue from 0.0 to 1.0, so a user's avatar keeps its colour.
#[allow(
    clippy::cast_precision_loss,
    reason = "only 360 distinct hues are needed"
)]
pub fn name_hue(name: &str) -> f32 {
    // FNV-1a: tiny, and unlike the std hasher it is the same on every run.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in name.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    (hash % 360) as f32 / 360.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups(lines: &[ChatLine], gaps: &[Gap]) -> Vec<MessageGroup> {
        log_entries(lines, gaps)
            .into_iter()
            .filter_map(|entry| match entry {
                LogEntry::Group(group) => Some(group),
                LogEntry::Missing(_) => None,
            })
            .collect()
    }

    fn line(user: &str, secs: u64) -> ChatLine {
        ChatLine {
            username: user.into(),
            text: "hi".into(),
            time: SystemTime::UNIX_EPOCH + Duration::from_secs(secs),
            incoming: true,
        }
    }

    #[test]
    fn consecutive_messages_from_one_user_are_grouped() {
        let lines = [
            line("amy", 0),
            line("amy", 60),
            line("bob", 70),
            line("amy", 80),
        ];
        let groups = groups(&lines, &[]);
        let shape: Vec<(&str, Vec<usize>)> = groups
            .iter()
            .map(|group| {
                let lines = group.lines.iter().map(|(index, _)| *index).collect();
                (group.username.as_str(), lines)
            })
            .collect();
        assert_eq!(
            shape,
            [("amy", vec![0, 1]), ("bob", vec![2]), ("amy", vec![3])]
        );
    }

    #[test]
    fn actions_stand_alone_and_app_greetings_are_left_out() {
        let greeting = "!SS1!eNqrVipQsqpWylayUspIzcnJV9JRSixTsrI0qdVRAtKGOkolQCmlWgDnuArB";
        let mut lines = [0, 1, 2, 3, 4].map(|secs| line("amy", secs));
        lines[1].text = greeting.into();
        lines[3].text = "/me waves".into();
        let shape: Vec<Vec<usize>> = groups(&lines, &[])
            .iter()
            .map(|group| group.lines.iter().map(|(index, _)| *index).collect())
            .collect();
        assert_eq!(shape, [vec![0, 2], vec![3], vec![4]]);
    }

    #[test]
    fn a_gap_splits_a_group() {
        let lines = [line("amy", 0), line("amy", 60)];
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let gap = Gap {
            from: at(10),
            to: at(50),
            reason: slsk_core::api::GapReason::DaemonDown,
        };
        assert_eq!(groups(&lines, &[gap]).len(), 2);
        let entries = log_entries(&lines, &[gap]);
        assert!(matches!(entries[1], LogEntry::Missing(_)), "{entries:?}");
    }

    #[test]
    fn a_long_pause_starts_a_new_group() {
        let lines = [line("amy", 0), line("amy", 10 * 60)];
        assert_eq!(groups(&lines, &[]).len(), 2);
    }

    #[test]
    fn initials_take_up_to_two_letters() {
        assert_eq!(initials("dj shadow"), "DS");
        assert_eq!(initials("nicotine"), "NI");
        assert_eq!(initials("x"), "X");
        assert_eq!(initials("__bob_ross"), "BR");
        assert_eq!(initials(""), "?");
    }

    #[test]
    fn hue_is_stable_and_in_range() {
        assert!((name_hue("amy") - name_hue("amy")).abs() < f32::EPSILON);
        assert!((name_hue("amy") - name_hue("bob")).abs() > f32::EPSILON);
        for name in ["", "a", "someone with a long name"] {
            let hue = name_hue(name);
            assert!((0.0..1.0).contains(&hue), "{name}: {hue}");
        }
    }
}
