use gpui::{FontWeight, Hsla, IntoElement, ParentElement, Pixels, Styled, div, px};
use slsk_core::api::{QualityTier, RemoteFile};

use crate::model::format;
use crate::theme::SeekTheme;

/// A small pill with an unread count.
pub fn count_badge(count: u32, theme: &SeekTheme) -> impl IntoElement {
    let label = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(16.0))
        .h(px(16.0))
        .px(px(4.0))
        .rounded_full()
        .bg(theme.colors.accent)
        .text_color(theme.colors.accent_text)
        .text_size(px(10.0))
        .font_weight(FontWeight::BOLD)
        .child(label)
}

pub fn dot(color: Hsla, size: Pixels) -> impl IntoElement {
    div().flex_none().size(size).rounded_full().bg(color)
}

/// Lossless files stand out in the accent, good lossy ones in the text
/// colour, the rest recede. The label still says the format, so the chip
/// never depends on colour alone.
pub fn quality_chip(file: &RemoteFile, theme: &SeekTheme) -> impl IntoElement {
    let c = theme.colors;
    let (text, border) = match file.quality_tier() {
        QualityTier::Lossless => (c.accent, c.accent),
        QualityTier::High => (c.text, c.border),
        QualityTier::Low | QualityTier::Unknown => (c.text_muted, c.border),
    };
    div()
        .flex_none()
        .px(px(5.0))
        .rounded(theme.radius.min(px(4.0)))
        .border_1()
        .border_color(border)
        .text_size(theme.text.small)
        .text_color(text)
        .child(format::quality_chip(file))
}
