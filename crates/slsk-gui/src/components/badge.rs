use gpui::{FontWeight, Hsla, IntoElement, ParentElement, Pixels, Styled, div, px};

use crate::theme::SeekTheme;

/// A red pill with a number, like Discord's unread mention count.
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
        .bg(theme.colors.danger)
        .text_color(gpui::white())
        .text_size(px(10.0))
        .font_weight(FontWeight::BOLD)
        .child(label)
}

pub fn dot(color: Hsla, size: Pixels) -> impl IntoElement {
    div().flex_none().size(size).rounded_full().bg(color)
}
