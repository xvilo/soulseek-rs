//! A one-line speed trace made of block characters.

use ratatui::style::Style;
use ratatui::text::Span;

use crate::theme::Theme;

/// The last `width` samples, right-aligned so the newest is always at the
/// end. Both directions share `peak`, so a trickle of uploads doesn't look
/// as busy as a full download.
#[must_use]
pub fn spans(
    samples: &[u64],
    width: usize,
    peak: u64,
    fill: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let levels = theme.glyphs.spark;
    let recent = &samples[samples.len().saturating_sub(width)..];
    let mut spans = vec![Span::styled(
        levels[0].repeat(width - recent.len()),
        theme.border(),
    )];
    for &sample in recent {
        let level = level(sample, peak, levels.len());
        let style = if sample == 0 { theme.border() } else { fill };
        spans.push(Span::styled(levels[level], style));
    }
    spans
}

fn level(sample: u64, peak: u64, steps: usize) -> usize {
    if sample == 0 || peak == 0 {
        return 0;
    }
    let steps = steps as u64;
    let scaled = (sample.min(peak) * steps).div_ceil(peak);
    usize::try_from(scaled.saturating_sub(1)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_scale_to_the_peak() {
        assert_eq!(level(0, 100, 8), 0);
        assert_eq!(level(1, 100, 8), 0);
        assert_eq!(level(50, 100, 8), 3);
        assert_eq!(level(100, 100, 8), 7);
        assert_eq!(level(500, 100, 8), 7);
        assert_eq!(level(5, 0, 8), 0);
    }
}
