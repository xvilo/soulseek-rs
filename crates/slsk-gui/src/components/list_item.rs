use gpui::{Div, ElementId, InteractiveElement, ParentElement, Stateful, Styled, div, px};

use crate::theme::SeekTheme;

/// A row in a list pane: muted until hovered, highlighted when selected.
/// The selected row also gets an accent bar on its left edge, so it stands
/// out without relying on the fill colour.
pub fn sidebar_item(id: impl Into<ElementId>, selected: bool, theme: &SeekTheme) -> Stateful<Div> {
    let c = theme.colors;
    let row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(theme.unit * 1.5)
        .h(theme.row_height)
        .px(theme.unit * 1.5)
        .rounded(theme.radius)
        .text_size(theme.text.body)
        .cursor_pointer();
    if selected {
        row.bg(c.selected_row)
            .text_color(c.text)
            .border_l(px(3.0))
            .border_color(c.accent)
    } else {
        row.text_color(c.text_muted)
            .hover(move |style| style.bg(c.surface_hover).text_color(c.text))
    }
}

/// The small heading above a group of rows in a list pane.
pub fn section_label(text: &str, theme: &SeekTheme) -> Div {
    div()
        .px(theme.unit * 1.5)
        .pt(theme.unit * 2.0)
        .pb(theme.unit)
        .text_size(theme.text.small)
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(theme.colors.text_muted)
        .child(text.to_owned())
}
