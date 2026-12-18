//! A single-line text input: the value, the cursor, and the editing keys.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextField {
    value: String,
    /// Counted in chars, not bytes, so non-ASCII names edit correctly.
    cursor: usize,
}

impl TextField {
    #[must_use]
    pub fn with_value(value: &str) -> Self {
        let mut field = Self::default();
        field.set(value);
        field
    }

    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set(&mut self, value: &str) {
        value.clone_into(&mut self.value);
        self.cursor = self.len();
    }

    pub fn clear(&mut self) {
        self.set("");
    }

    /// Returns false for keys that aren't editing keys, so the caller can
    /// handle them (Enter, Tab, Esc, arrows up and down).
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('u') if ctrl => self.clear(),
            KeyCode::Char('w') if ctrl => self.delete_word(),
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = self.len(),
            KeyCode::Char(c) if !ctrl && !alt => self.insert(c),
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.remove_at_cursor();
            }
            KeyCode::Delete if self.cursor < self.len() => self.remove_at_cursor(),
            KeyCode::Backspace | KeyCode::Delete => {}
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.len(),
            _ => return false,
        }
        true
    }

    fn len(&self) -> usize {
        self.value.chars().count()
    }

    fn byte_index(&self, char_index: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_index)
            .map_or(self.value.len(), |(index, _)| index)
    }

    fn insert(&mut self, c: char) {
        let index = self.byte_index(self.cursor);
        self.value.insert(index, c);
        self.cursor += 1;
    }

    fn remove_at_cursor(&mut self) {
        let index = self.byte_index(self.cursor);
        self.value.remove(index);
    }

    fn delete_word(&mut self) {
        let before: Vec<char> = self.value.chars().take(self.cursor).collect();
        let mut start = before.len();
        while start > 0 && before[start - 1] == ' ' {
            start -= 1;
        }
        while start > 0 && before[start - 1] != ' ' {
            start -= 1;
        }
        let (from, to) = (self.byte_index(start), self.byte_index(self.cursor));
        self.value.replace_range(from..to, "");
        self.cursor = start;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(field: &mut TextField, code: KeyCode) -> bool {
        field.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn ctrl(field: &mut TextField, c: char) -> bool {
        field.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
    }

    fn typed(text: &str) -> TextField {
        let mut field = TextField::default();
        for c in text.chars() {
            press(&mut field, KeyCode::Char(c));
        }
        field
    }

    #[test]
    fn typing_inserts_at_the_cursor() {
        let mut field = typed("helo");
        press(&mut field, KeyCode::Left);
        press(&mut field, KeyCode::Char('l'));
        assert_eq!(field.value(), "hello");
        assert_eq!(field.cursor(), 4);
    }

    #[test]
    fn shifted_characters_are_typed() {
        let mut field = TextField::default();
        field.handle_key(KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::SHIFT));
        assert_eq!(field.value(), "Q");
    }

    #[test]
    fn backspace_and_delete_remove_around_the_cursor() {
        let mut field = typed("abcd");
        press(&mut field, KeyCode::Backspace);
        assert_eq!(field.value(), "abc");
        press(&mut field, KeyCode::Home);
        press(&mut field, KeyCode::Delete);
        assert_eq!(field.value(), "bc");
        press(&mut field, KeyCode::Backspace);
        assert_eq!(field.value(), "bc");
    }

    #[test]
    fn home_end_and_arrows_move_within_bounds() {
        let mut field = typed("ab");
        press(&mut field, KeyCode::Right);
        assert_eq!(field.cursor(), 2);
        press(&mut field, KeyCode::Home);
        press(&mut field, KeyCode::Left);
        assert_eq!(field.cursor(), 0);
        press(&mut field, KeyCode::End);
        assert_eq!(field.cursor(), 2);
    }

    #[test]
    fn non_ascii_is_edited_by_character() {
        let mut field = typed("café");
        press(&mut field, KeyCode::Backspace);
        assert_eq!(field.value(), "caf");
    }

    #[test]
    fn ctrl_u_clears_and_ctrl_w_deletes_a_word() {
        let mut field = typed("daft punk discovery");
        ctrl(&mut field, 'w');
        assert_eq!(field.value(), "daft punk ");
        ctrl(&mut field, 'u');
        assert_eq!(field.value(), "");
    }

    #[test]
    fn enter_tab_and_escape_are_left_to_the_caller() {
        let mut field = typed("x");
        assert!(!press(&mut field, KeyCode::Enter));
        assert!(!press(&mut field, KeyCode::Tab));
        assert!(!press(&mut field, KeyCode::Esc));
        assert!(!press(&mut field, KeyCode::Up));
        assert!(!ctrl(&mut field, 'c'));
    }

    #[test]
    fn set_moves_the_cursor_to_the_end() {
        let mut field = TextField::with_value("abc");
        assert_eq!(field.cursor(), 3);
        field.set("hello");
        assert_eq!(field.cursor(), 5);
        field.clear();
        assert_eq!((field.value(), field.cursor()), ("", 0));
    }
}
