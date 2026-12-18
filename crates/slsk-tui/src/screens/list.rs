//! Moving a selection through a list with the usual keys.

use crossterm::event::KeyCode;

const PAGE: usize = 10;

/// Returns true if the key was a movement key.
pub fn move_selection(selected: &mut usize, len: usize, key: KeyCode) -> bool {
    let last = len.saturating_sub(1);
    *selected = match key {
        KeyCode::Up | KeyCode::Char('k') => selected.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => (*selected + 1).min(last),
        KeyCode::PageUp => selected.saturating_sub(PAGE),
        KeyCode::PageDown => (*selected + PAGE).min(last),
        KeyCode::Home | KeyCode::Char('g') => 0,
        KeyCode::End | KeyCode::Char('G') => last,
        _ => return false,
    };
    true
}

/// Like `move_selection`, but only for arrows and Home/End, in lists
/// where letters are commands and PgUp/PgDn scroll something else.
pub fn move_with_arrows(selected: &mut usize, len: usize, key: KeyCode) -> bool {
    match key {
        KeyCode::Up | KeyCode::Down | KeyCode::Home | KeyCode::End => {
            move_selection(selected, len, key)
        }
        _ => false,
    }
}

/// The first visible row, so that `selected` stays on screen while
/// scrolling as little as possible.
#[must_use]
pub fn scroll_offset(offset: usize, selected: usize, visible: usize) -> usize {
    if visible == 0 || selected < offset {
        selected
    } else if selected >= offset + visible {
        selected + 1 - visible
    } else {
        offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_stays_in_bounds() {
        let mut selected = 0;
        assert!(move_selection(&mut selected, 3, KeyCode::Up));
        assert_eq!(selected, 0);
        move_selection(&mut selected, 3, KeyCode::End);
        assert_eq!(selected, 2);
        move_selection(&mut selected, 3, KeyCode::Down);
        assert_eq!(selected, 2);
        move_selection(&mut selected, 3, KeyCode::PageUp);
        assert_eq!(selected, 0);
        move_selection(&mut selected, 0, KeyCode::Down);
        assert_eq!(selected, 0);
        assert!(!move_selection(&mut selected, 3, KeyCode::Char('x')));
    }

    #[test]
    fn offset_follows_the_selection() {
        assert_eq!(scroll_offset(0, 3, 5), 0);
        assert_eq!(scroll_offset(0, 7, 5), 3);
        assert_eq!(scroll_offset(4, 2, 5), 2);
        assert_eq!(scroll_offset(0, 2, 0), 2);
    }
}
