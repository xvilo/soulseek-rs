//! Fitting text into a number of terminal columns.

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Cuts the end off and adds "…" when `text` is wider than `width`.
#[must_use]
pub fn truncate(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut kept = String::new();
    let mut used = 0;
    for c in text.chars() {
        let char_width = c.width().unwrap_or(0);
        if used + char_width + 1 > width {
            break;
        }
        kept.push(c);
        used += char_width;
    }
    kept.push('…');
    kept
}

/// Cuts the start off instead, for paths, where the end matters most.
#[must_use]
pub fn truncate_start(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut kept: Vec<char> = Vec::new();
    let mut used = 0;
    for c in text.chars().rev() {
        let char_width = c.width().unwrap_or(0);
        if used + char_width + 1 > width {
            break;
        }
        kept.push(c);
        used += char_width;
    }
    std::iter::once('…').chain(kept.into_iter().rev()).collect()
}

/// Splits `text` into lines no wider than `width`, breaking at spaces
/// where possible and inside long words where not.
#[must_use]
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let separator = usize::from(!line.is_empty());
            if line.width() + separator + word.width() <= width {
                if separator == 1 {
                    line.push(' ');
                }
                line.push_str(word);
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            for c in word.chars() {
                if line.width() + c.width().unwrap_or(0) > width {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_unchanged() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate_start("abc", 5), "abc");
    }

    #[test]
    fn long_text_gets_an_ellipsis_within_the_width() {
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate_start("Music\\Album", 6), "…Album");
        assert_eq!(truncate("abc", 0), "");
    }

    #[test]
    fn wide_characters_count_double() {
        assert_eq!(truncate("日本語です", 5), "日本…");
    }

    #[test]
    fn wrap_breaks_at_spaces() {
        assert_eq!(
            wrap("the quick brown fox", 10),
            vec!["the quick", "brown fox"]
        );
    }

    #[test]
    fn wrap_splits_words_longer_than_a_line() {
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn wrap_keeps_empty_text_as_one_line() {
        assert_eq!(wrap("", 10), vec![String::new()]);
        assert_eq!(wrap("hi", 0), vec!["hi"]);
    }

    #[test]
    fn wrap_respects_explicit_newlines() {
        assert_eq!(wrap("a\nb", 10), vec!["a", "b"]);
    }
}
