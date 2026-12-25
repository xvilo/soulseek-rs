//! The emoji the picker offers, and finding them by the name typed after a
//! `:`. The web UI has a copy of the search in `web/src/emoji.ts`, checked
//! against the results `tests/web_emoji.rs` writes.

use std::ops::Range;
use std::sync::LazyLock;

use emojis::UnicodeVersion;

/// Newer emoji show as an empty box on systems that are a year or two old.
const NEWEST: (u32, u32) = (15, 1);
/// Fewer letters would open the list for smileys such as `:D`.
const MIN_TYPED: usize = 2;

#[derive(Debug)]
pub struct Emoji {
    pub text: &'static str,
    /// Such as "grinning face".
    pub name: &'static str,
    /// What to type between colons, the usual one first.
    pub codes: Vec<String>,
}

impl Emoji {
    #[must_use]
    pub fn code(&self) -> &str {
        &self.codes[0]
    }
}

#[derive(Debug)]
pub struct Group {
    pub title: &'static str,
    pub emoji: Vec<Emoji>,
}

static GROUPS: LazyLock<Vec<Group>> = LazyLock::new(|| {
    emojis::Group::iter()
        .map(|group| Group {
            title: title(group),
            emoji: group
                .emojis()
                .filter(|emoji| is_common(emoji.unicode_version()))
                .map(|emoji| Emoji {
                    text: emoji.as_str(),
                    name: emoji.name(),
                    codes: codes(emoji),
                })
                .collect(),
        })
        .collect()
});

#[must_use]
pub fn groups() -> &'static [Group] {
    &GROUPS
}

fn title(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "Smileys & emotion",
        emojis::Group::PeopleAndBody => "People & body",
        emojis::Group::AnimalsAndNature => "Animals & nature",
        emojis::Group::FoodAndDrink => "Food & drink",
        emojis::Group::TravelAndPlaces => "Travel & places",
        emojis::Group::Activities => "Activities",
        emojis::Group::Objects => "Objects",
        emojis::Group::Symbols => "Symbols",
        emojis::Group::Flags => "Flags",
    }
}

fn is_common(version: UnicodeVersion) -> bool {
    (version.major(), version.minor()) <= NEWEST
}

/// GitHub's names, or one made of the Unicode name where it has none.
fn codes(emoji: &emojis::Emoji) -> Vec<String> {
    let codes: Vec<String> = emoji.shortcodes().map(str::to_owned).collect();
    if codes.is_empty() {
        vec![code_from_name(emoji.name())]
    } else {
        codes
    }
}

fn code_from_name(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// An emoji a search found, with the code that matched, or the usual one
/// when only the name did.
#[derive(Debug, Clone, Copy)]
pub struct Found {
    pub emoji: &'static Emoji,
    pub code: &'static str,
}

/// The emoji whose code or name has `query` in it, best match first: the
/// code itself, then codes that start with it, then words that do.
#[must_use]
pub fn search(query: &str, limit: usize) -> Vec<Found> {
    let query = query.trim().to_lowercase().replace(' ', "_");
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, usize, Found)> = groups()
        .iter()
        .flat_map(|group| &group.emoji)
        .filter_map(|emoji| best_match(emoji, &query))
        .collect();
    found.sort_by_key(|(rank, length, _)| (*rank, *length));
    found
        .into_iter()
        .take(limit)
        .map(|(_, _, found)| found)
        .collect()
}

/// With its rank and length: lower is better, and the length puts `cat`
/// before `cat2`.
fn best_match(emoji: &'static Emoji, query: &str) -> Option<(u8, usize, Found)> {
    // Two letters are inside so many words that `:DD` would find something.
    let anywhere = query.len() > 2;
    let of_code = |code: &'static str| {
        let rank = if code == query {
            0
        } else if code.starts_with(query) {
            1
        } else if starts_a_word(code, query) {
            2
        } else if anywhere && code.contains(query) {
            4
        } else {
            return None;
        };
        Some((rank, code.len(), Found { emoji, code }))
    };
    let name = code_from_name(emoji.name);
    let by_name = |rank| {
        let found = Found {
            emoji,
            code: emoji.code(),
        };
        (rank, name.chars().count(), found)
    };
    let of_name = if starts_a_word(&name, query) {
        Some(by_name(3))
    } else if anywhere && name.contains(query) {
        Some(by_name(5))
    } else {
        None
    };
    emoji
        .codes
        .iter()
        .filter_map(|code| of_code(code))
        .chain(of_name)
        .min_by_key(|(rank, length, _)| (*rank, *length))
}

fn starts_a_word(text: &str, query: &str) -> bool {
    text.starts_with(query)
        || text
            .match_indices('_')
            .any(|(index, _)| text[index + 1..].starts_with(query))
}

fn is_code_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-')
}

/// A `:` counts only where a word could start, so `10:30` and
/// `https://host:80` are left alone.
fn may_open(before: &str) -> bool {
    !before
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || c == ':' || c == '/')
}

/// Where the code being typed at `cursor` is, with its `:`, when it's long
/// enough to look up.
#[must_use]
pub fn typed_code(text: &str, cursor: usize) -> Option<Range<usize>> {
    let before = text.get(..cursor)?;
    let start = before.trim_end_matches(is_code_char).len();
    let colon = start.checked_sub(1)?;
    (before.as_bytes()[colon] == b':' && cursor - start >= MIN_TYPED && may_open(&before[..colon]))
        .then_some(colon..cursor)
}

fn with_code(code: &str) -> Option<&'static Emoji> {
    let code = code.to_lowercase();
    groups()
        .iter()
        .flat_map(|group| &group.emoji)
        .find(|emoji| emoji.codes.contains(&code))
}

/// The whole `:code:` that ends at `cursor`, and the emoji it names.
#[must_use]
pub fn closed_code(text: &str, cursor: usize) -> Option<(Range<usize>, &'static Emoji)> {
    let inside = text.get(..cursor)?.strip_suffix(':')?;
    let start = inside.trim_end_matches(is_code_char).len();
    let colon = start.checked_sub(1)?;
    let emoji = (inside.as_bytes()[colon] == b':' && may_open(&inside[..colon]))
        .then(|| with_code(&inside[start..]))??;
    Some((colon..cursor, emoji))
}

/// `text` with every whole `:code:` as the emoji it names.
#[must_use]
pub fn replace_codes(text: &str) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find(':') {
        let (before, after) = (&rest[..open], &rest[open + 1..]);
        replaced.push_str(before);
        let code = &after[..after.find(|c| !is_code_char(c)).unwrap_or(after.len())];
        let found = (after[code.len()..].starts_with(':') && may_open(&replaced))
            .then(|| with_code(code))
            .flatten();
        if let Some(emoji) = found {
            replaced.push_str(emoji.text);
            rest = &after[code.len() + 1..];
        } else {
            replaced.push(':');
            rest = after;
        }
    }
    replaced.push_str(rest);
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str) -> Vec<&'static str> {
        search(query, 5)
            .iter()
            .map(|found| found.emoji.text)
            .collect()
    }

    #[test]
    fn there_are_nine_groups_and_every_emoji_has_a_code_of_its_own() {
        assert_eq!(groups().len(), 9);
        let mut seen = std::collections::HashMap::new();
        for emoji in groups().iter().flat_map(|group| &group.emoji) {
            for code in &emoji.codes {
                assert!(!code.is_empty() && code.chars().all(is_code_char), "{code}");
                assert_eq!(seen.insert(code, emoji.text), None, "{code}");
            }
        }
    }

    #[test]
    fn the_closest_code_comes_first() {
        assert_eq!(found("smile")[0], "😄");
        assert_eq!(found("+1")[0], "👍");
        assert_eq!(found("heart")[0], "❤️");
        assert_eq!(found("HEADPHONES"), ["🎧"]);
        assert!(found("smil").contains(&"😄"));
        assert!(found("tears of joy").contains(&"😂"));
        assert_eq!(found("no such thing"), [""; 0]);
        assert_eq!(found(" "), [""; 0]);
    }

    #[test]
    fn a_match_comes_with_the_code_that_matched() {
        assert_eq!(search("+1", 1)[0].code, "+1");
        assert_eq!(search("thumbsup", 1)[0].code, "thumbsup");
        assert_eq!(search("tears of joy", 5)[1].code, "joy");
    }

    #[test]
    fn text_smileys_find_nothing() {
        for smiley in ["DD", "pp", "xD", "-D", "-P", "-O", "-/"] {
            assert_eq!(found(smiley), [""; 0], "{smiley}");
        }
    }

    #[test]
    fn a_code_is_typed_after_a_colon_that_starts_a_word() {
        let typed = |text: &str| typed_code(text, text.len()).map(|range| text[range].to_owned());
        assert_eq!(typed(":sm").as_deref(), Some(":sm"));
        assert_eq!(typed("hé 🎧 (:+1").as_deref(), Some(":+1"));
        for text in [
            ":D",
            ":s",
            "10:30",
            "https://host:80",
            "::sm",
            ":sm ",
            ":-)",
            "smile",
            "",
        ] {
            assert_eq!(typed(text), None, "{text}");
        }
        assert_eq!(typed_code("say :smile now", 8), Some(4..8));
        assert_eq!(typed_code("é", 1), None);
    }

    #[test]
    fn a_code_is_closed_by_its_second_colon() {
        let closed = |text: &str| {
            closed_code(text, text.len()).map(|(range, emoji)| (text[range].to_owned(), emoji.text))
        };
        assert_eq!(closed("hé :smile:"), Some((":smile:".into(), "😄")));
        for text in [":smile", ":nothing_like_it:", "10:100:", "::", ":", ""] {
            assert_eq!(closed(text), None, "{text}");
        }
    }

    #[test]
    fn whole_codes_become_emoji() {
        assert_eq!(replace_codes("nice :Smile: :+1:"), "nice 😄 👍");
        assert_eq!(replace_codes(":cat::dog:"), "🐱🐶");
        for text in [
            "at 10:100:20",
            ":nothing_like_it:",
            "a: b :",
            ":smile",
            "::",
            "",
        ] {
            assert_eq!(replace_codes(text), text);
        }
    }
}
