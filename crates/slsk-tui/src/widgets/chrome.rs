//! The pieces every screen draws the same way: its title line, tab bars
//! and the message shown when there's nothing to list.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::theme::Theme;

pub fn header(frame: &mut Frame, area: Rect, title: &str, subtitle: &str, theme: &Theme) {
    let line = Line::from(vec![
        Span::styled(title.to_owned(), theme.text().add_modifier(Modifier::BOLD)),
        Span::styled(format!("   {subtitle}"), theme.muted()),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

pub struct TabLabel {
    pub title: String,
    pub detail: Option<String>,
}

/// Tabs as pills: the active one filled with the accent colour.
#[must_use]
pub fn tabs(labels: &[TabLabel], active: usize, focused: bool, theme: &Theme) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        let text = match &label.detail {
            Some(detail) => format!(" {}  {detail} ", label.title),
            None => format!(" {} ", label.title),
        };
        let style = if index == active && focused {
            theme.on_accent()
        } else if index == active {
            theme.selected().add_modifier(Modifier::BOLD)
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
