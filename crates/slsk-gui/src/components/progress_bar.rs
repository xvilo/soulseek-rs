use gpui::{Hsla, IntoElement, ParentElement, Styled, div, px, relative};

use crate::theme::SeekTheme;

pub fn progress_bar(fraction: f32, color: Hsla, theme: &SeekTheme) -> impl IntoElement {
    div()
        .w_full()
        .h(px(4.0))
        .rounded_full()
        .bg(theme.colors.surface_hover)
        .child(
            div()
                .h_full()
                .w(relative(fraction.clamp(0.0, 1.0)))
                .rounded_full()
                .bg(color),
        )
}
