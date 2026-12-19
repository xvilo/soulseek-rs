//! The pieces every screen draws the same way: tab bars, rules, the cursor
//! mark and the message shown when there's nothing to list.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use slsk_config::settings::Borders;

use crate::theme::Theme;

/// A horizontal line between a screen's controls and its content. With
/// borders turned off it stays blank, so layouts keep their shape.
pub fn rule(frame: &mut Frame, area: Rect, theme: &Theme) {
    if area.height == 0 || theme.borders == Borders::None {
        return;
    }
    let line = theme.glyphs.rule.repeat(usize::from(area.width));
    frame.render_widget(Paragraph::new(Line::styled(line, theme.border())), area);
}

/// The mark in the left column of the row the cursor is on. It shows focus
/// without relying on the selection colour, which 256-colour and
/// colour-blind users may not tell apart.
#[must_use]
pub fn cursor(selected: bool, theme: &Theme) -> Span<'static> {
    if selected {
        Span::styled(theme.glyphs.cursor, theme.accent())
    } else {
        Span::raw(" ")
    }
}

/// The area right of the cursor column, for lines that should line up with
/// table text rather than with the cursor mark.
#[must_use]
pub fn past_cursor(area: Rect) -> Rect {
    Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(1),
        ..area
    }
}

/// Section names inside a screen, in sentence case.
#[must_use]
pub fn label(text: &str, theme: &Theme) -> Line<'static> {
    Line::styled(text.to_owned(), theme.muted())
}

pub struct TabLabel {
    pub title: String,
    pub detail: Option<String>,
}

/// Tabs as plain words. The active one is bracketed, so it shows without
/// colour; it takes the accent while its pane has focus.
#[must_use]
pub fn tabs(labels: &[TabLabel], active: usize, focused: bool, theme: &Theme) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        let (open, close) = if index == active {
            ("[", "]")
        } else {
            (" ", " ")
        };
        let text = match &label.detail {
            Some(detail) => format!("{open}{} {detail}{close}", label.title),
            None => format!("{open}{}{close}", label.title),
        };
        let style = if index == active && focused {
            theme.accent().add_modifier(Modifier::BOLD)
        } else if index == active {
            theme.text().add_modifier(Modifier::BOLD)
        } else {
            theme.muted()
        };
        spans.push(Span::styled(text, style));
        spans.push(Span::raw(" "));
    }
    Line::from(spans)
}

pub fn empty(frame: &mut Frame, area: Rect, title: &str, hint: &str, theme: &Theme) {
    let top = area.y + area.height / 3;
    let text_area = Rect {
        y: top,
        height: area.bottom().saturating_sub(top),
        ..area
    };
    frame.render_widget(
        Paragraph::new(vec![
            Line::styled(title.to_owned(), theme.text().add_modifier(Modifier::BOLD)),
            Line::styled(hint.to_owned(), theme.muted()),
        ])
        .centered()
        .wrap(Wrap { trim: true }),
        text_area,
    );
}
