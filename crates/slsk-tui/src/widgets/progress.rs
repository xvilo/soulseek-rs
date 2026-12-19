//! A thin text progress bar that fits in a table cell.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::theme::Theme;

/// Fills in eighths of a cell, so slow transfers still visibly move.
#[must_use]
pub fn bar(percent: u16, width: usize, fill: Style, theme: &Theme) -> Line<'static> {
    let eighths = width * 8 * usize::from(percent.min(100)) / 100;
    let (whole_cells, remainder) = (eighths / 8, eighths % 8);
    let glyphs = theme.glyphs;
    let mut filled = glyphs.bar[7].repeat(whole_cells);
    if remainder > 0 {
        filled.push_str(glyphs.bar[remainder - 1]);
    }
    let empty = width - whole_cells - usize::from(remainder > 0);
    Line::from(vec![
        Span::styled(filled, fill),
        Span::styled(glyphs.track.repeat(empty), theme.border()),
        Span::styled(format!(" {percent:>3}%"), theme.muted()),
    ])
}
