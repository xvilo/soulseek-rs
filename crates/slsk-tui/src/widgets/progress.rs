//! A thin text progress bar that fits in a table cell.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::theme::Theme;

#[must_use]
pub fn bar(percent: u16, width: usize, fill: Style, theme: &Theme) -> Line<'static> {
    let filled = width * usize::from(percent.min(100)) / 100;
    Line::from(vec![
        Span::styled("━".repeat(filled), fill),
        Span::styled("─".repeat(width - filled), theme.border()),
        Span::styled(format!(" {percent:>3}%"), theme.muted()),
    ])
}
