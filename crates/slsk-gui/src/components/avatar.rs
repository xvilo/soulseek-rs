use gpui::{FontWeight, IntoElement, ParentElement, Pixels, Styled, div, hsla};

use crate::model::chat::{avatar_hue, initials};

/// A coloured circle with the user's initials, standing in for a picture.
pub fn avatar(name: &str, size: Pixels) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .rounded_full()
        .bg(hsla(avatar_hue(name), 0.55, 0.48, 1.0))
        .text_color(gpui::white())
        .text_size(size * 0.4)
        .font_weight(FontWeight::SEMIBOLD)
        .child(initials(name))
}
