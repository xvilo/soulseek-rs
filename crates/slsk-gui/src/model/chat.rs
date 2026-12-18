//! Chat helpers: Discord-style message grouping and initials avatars.

use std::time::{Duration, SystemTime};

use slsk_core::api::ChatLine;

/// Messages from the same person closer together than this share one header.
pub const GROUP_GAP: Duration = Duration::from_mins(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageGroup {
    pub username: String,
    pub time: SystemTime,
    /// Indexes into the chat's lines.
    pub lines: Vec<usize>,
}

pub fn group_messages<'a>(lines: impl IntoIterator<Item = &'a ChatLine>) -> Vec<MessageGroup> {
    let mut groups: Vec<MessageGroup> = Vec::new();
    let mut last_time = SystemTime::UNIX_EPOCH;
    for (index, line) in lines.into_iter().enumerate() {
        let close_in_time = line
            .time
            .duration_since(last_time)
            .is_ok_and(|gap| gap < GROUP_GAP);
        match groups.last_mut() {
            Some(group) if group.username == line.username && close_in_time => {
                group.lines.push(index);
            }
            _ => groups.push(MessageGroup {
                username: line.username.clone(),
                time: line.time,
                lines: vec![index],
            }),
        }
        last_time = line.time;
    }
    groups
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
pub fn avatar_hue(name: &str) -> f32 {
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
        let groups = group_messages(&lines);
        let shape: Vec<(&str, Vec<usize>)> = groups
            .iter()
            .map(|group| (group.username.as_str(), group.lines.clone()))
            .collect();
        assert_eq!(
            shape,
            [("amy", vec![0, 1]), ("bob", vec![2]), ("amy", vec![3])]
        );
    }

    #[test]
    fn a_long_pause_starts_a_new_group() {
        let lines = [line("amy", 0), line("amy", 10 * 60)];
        assert_eq!(group_messages(&lines).len(), 2);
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
        assert!((avatar_hue("amy") - avatar_hue("amy")).abs() < f32::EPSILON);
        assert!((avatar_hue("amy") - avatar_hue("bob")).abs() > f32::EPSILON);
        for name in ["", "a", "someone with a long name"] {
            let hue = avatar_hue(name);
            assert!((0.0..1.0).contains(&hue), "{name}: {hue}");
        }
    }
}
