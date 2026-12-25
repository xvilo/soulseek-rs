//! What the emoji picker shows: rows of one height, so the list only draws
//! the ones in view, and moving around in them.

use slsk_core::emoji::{Emoji, groups, search};

pub const COLUMNS: usize = 9;
pub const RECENT: &str = "Recently used";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Heading(&'static str),
    /// Emoji by their place in `EmojiList::shown`.
    Emoji {
        first: usize,
        count: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Default)]
pub struct EmojiList {
    pub shown: Vec<&'static Emoji>,
    pub rows: Vec<Row>,
}

impl EmojiList {
    #[must_use]
    pub fn all(recent: &[&'static Emoji]) -> Self {
        let mut list = Self::default();
        if !recent.is_empty() {
            list.push_category(RECENT, recent.iter().copied());
        }
        for group in groups() {
            list.push_category(group.title, &group.emoji);
        }
        list
    }

    #[must_use]
    pub fn found(query: &str) -> Self {
        let mut list = Self::default();
        list.push_emoji(
            search(query, usize::MAX)
                .into_iter()
                .map(|found| found.emoji),
        );
        list
    }

    fn push_category(
        &mut self,
        title: &'static str,
        emoji: impl IntoIterator<Item = &'static Emoji>,
    ) {
        self.rows.push(Row::Heading(title));
        self.push_emoji(emoji);
    }

    fn push_emoji(&mut self, emoji: impl IntoIterator<Item = &'static Emoji>) {
        let start = self.shown.len();
        self.shown.extend(emoji);
        let end = self.shown.len();
        self.rows
            .extend((start..end).step_by(COLUMNS).map(|first| Row::Emoji {
                first,
                count: COLUMNS.min(end - first),
            }));
    }

    /// The titles, each with the row its heading is on.
    pub fn categories(&self) -> impl DoubleEndedIterator<Item = (usize, &'static str)> {
        self.rows.iter().enumerate().filter_map(|(row, what)| {
            let Row::Heading(title) = what else {
                return None;
            };
            Some((row, *title))
        })
    }

    /// Which of the categories `row` is in.
    #[must_use]
    pub fn category_at(&self, row: usize) -> usize {
        self.categories()
            .filter(|(heading, _)| *heading <= row)
            .count()
            .saturating_sub(1)
    }

    #[must_use]
    pub fn first_after(&self, row: usize) -> Option<usize> {
        self.rows.get(row..)?.iter().find_map(|row| match row {
            Row::Emoji { first, .. } => Some(*first),
            Row::Heading(_) => None,
        })
    }

    #[must_use]
    pub fn row_of(&self, place: usize) -> Option<usize> {
        self.rows.iter().position(
            |row| matches!(row, Row::Emoji { first, count } if (*first..first + count).contains(&place)),
        )
    }

    /// Up and down keep the column, or take the last emoji of a shorter row.
    #[must_use]
    pub fn moved(&self, from: usize, step: Move) -> usize {
        let last = self.shown.len().saturating_sub(1);
        let Some(row) = self.row_of(from) else {
            return 0;
        };
        let column = match self.rows[row] {
            Row::Emoji { first, .. } => from - first,
            Row::Heading(_) => 0,
        };
        match step {
            Move::Left => from.saturating_sub(1),
            Move::Right => (from + 1).min(last),
            Move::Up => in_first_row(self.rows[..row].iter().rev(), column).unwrap_or(from),
            Move::Down => in_first_row(&self.rows[row + 1..], column).unwrap_or(from),
        }
    }
}

fn in_first_row<'a>(rows: impl IntoIterator<Item = &'a Row>, column: usize) -> Option<usize> {
    rows.into_iter().find_map(|row| match row {
        Row::Emoji { first, count } => Some(first + column.min(count - 1)),
        Row::Heading(_) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_follow_each_other_with_recent_ones_first() {
        let recent = [&groups()[1].emoji[0]];
        let list = EmojiList::all(&recent);
        assert_eq!(list.categories().count(), 10);
        assert_eq!(list.categories().next(), Some((0, RECENT)));
        assert_eq!(list.categories().nth(1), Some((2, "Smileys & emotion")));
        assert_eq!(list.category_at(1), 0);
        assert_eq!(list.category_at(2), 1);
        assert_eq!(list.first_after(2), Some(1));
        assert_eq!(EmojiList::all(&[]).categories().count(), 9);
    }

    #[test]
    fn arrows_cross_headings_and_stop_at_the_ends() {
        let recent = [&groups()[1].emoji[0], &groups()[1].emoji[1]];
        let list = EmojiList::all(&recent);
        assert_eq!(list.moved(0, Move::Left), 0);
        assert_eq!(list.moved(0, Move::Up), 0);
        assert_eq!(list.moved(1, Move::Down), 3);
        assert_eq!(list.moved(6, Move::Up), 1, "the row above is shorter");
        let end = list.shown.len() - 1;
        assert_eq!(list.moved(end, Move::Right), end);
        assert_eq!(list.moved(end, Move::Down), end);
    }

    #[test]
    fn a_search_has_no_headings() {
        let list = EmojiList::found("cat");
        assert_eq!(list.categories().count(), 0);
        assert_eq!(list.shown[0].text, "🐱");
        assert_eq!(EmojiList::found("qwerty").rows, []);
    }
}
