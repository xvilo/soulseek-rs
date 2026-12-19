use gpui::{Entity, IntoElement, ParentElement, Pixels, Styled, div};
use gpui_component::input::{Input, InputState};

use crate::theme::SeekTheme;

pub fn text_field(input: &Entity<InputState>, theme: &SeekTheme) -> impl IntoElement {
    div()
        .w_full()
        .text_size(theme.text.body)
        .child(Input::new(input).bg(theme.colors.surface))
}

/// A label above an input, with an error under it when the value was refused.
/// The input is `width` wide; the label and hint keep the full width.
pub fn labelled_field(
    label: &str,
    input: impl IntoElement,
    width: Pixels,
    hint: Option<&str>,
    error: Option<&str>,
    theme: &SeekTheme,
) -> impl IntoElement {
    let c = theme.colors;
    div()
        .flex()
        .flex_col()
        .gap(theme.unit)
        .child(
            div()
                .text_size(theme.text.small)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c.text_muted)
                .child(label.to_owned()),
        )
        .child(div().w(width).max_w_full().child(input))
        .children(hint.map(|hint| {
            div()
                .text_size(theme.text.small)
                .text_color(c.text_muted)
                .child(hint.to_owned())
        }))
        .children(error.map(|error| {
            div()
                .text_size(theme.text.small)
                .text_color(c.danger)
                .child(error.to_owned())
        }))
}
