use gpui::{Entity, IntoElement, ParentElement, Styled, div};
use gpui_component::input::{Input, InputState};

use crate::theme::SeekTheme;

pub fn text_field(input: &Entity<InputState>, theme: &SeekTheme) -> impl IntoElement {
    div()
        .w_full()
        .text_size(theme.text.body)
        .child(Input::new(input).bg(theme.colors.surface))
}

/// A label above an input, with an error under it when the value was refused.
pub fn labelled_field(
    label: &str,
    input: &Entity<InputState>,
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
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(c.text_muted)
                .child(label.to_uppercase()),
        )
        .child(text_field(input, theme))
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
