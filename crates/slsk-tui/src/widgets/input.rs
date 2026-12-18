//! Draws a `TextField` on one line, scrolled so the cursor stays visible.

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthChar;

use crate::widgets::text_field::TextField;

pub struct InputLook<'a> {
    pub style: Style,
    pub placeholder: &'a str,
    pub placeholder_style: Style,
    pub focused: bool,
    pub masked: bool,
}

pub fn draw(frame: &mut Frame, area: Rect, field: &TextField, look: &InputLook) {
    let padded = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(2),
        ..area
    };
    frame.render_widget(Paragraph::new("").style(look.style), area);
    if field.value().is_empty() && !look.placeholder.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                look.placeholder,
                look.placeholder_style,
            ))),
            padded,
        );
    }
    let chars: Vec<char> = if look.masked {
        field.value().chars().map(|_| '•').collect()
    } else {
        field.value().chars().collect()
    };
    let width = usize::from(padded.width.max(1));
    let first = field.cursor().saturating_sub(width - 1);
    let mut shown = String::new();
    let mut used = 0;
    for c in chars.iter().skip(first) {
        let char_width = c.width().unwrap_or(0);
        if used + char_width > width {
            break;
        }
        shown.push(*c);
        used += char_width;
    }
    if !shown.is_empty() {
        frame.render_widget(Paragraph::new(shown).style(look.style), padded);
    }
    if look.focused {
        let before_cursor: usize = chars[first..field.cursor()]
            .iter()
            .map(|c| c.width().unwrap_or(0))
            .sum();
        let offset = u16::try_from(before_cursor).unwrap_or(u16::MAX);
        frame.set_cursor_position(Position::new(
            (padded.x + offset).min(padded.right().saturating_sub(1).max(padded.x)),
            padded.y,
        ));
    }
}
