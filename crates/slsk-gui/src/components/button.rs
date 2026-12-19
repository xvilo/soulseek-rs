use gpui::prelude::FluentBuilder;
use gpui::{
    Div, ElementId, FontWeight, InteractiveElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::theme::SeekTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
    variant: Variant,
    theme: &SeekTheme,
) -> Stateful<Div> {
    let c = theme.colors;
    let (background, hover, text) = match variant {
        Variant::Primary => (c.accent, c.accent.opacity(0.85), c.accent_text),
        Variant::Secondary => (c.surface, c.surface_hover, c.text),
        Variant::Danger => (gpui::transparent_black(), c.danger.opacity(0.12), c.text),
        Variant::Ghost => (gpui::transparent_black(), c.surface_hover, c.text_muted),
    };
    // Destructive actions stay quiet until pointed at. Only the outline and
    // fill take the danger colour: as text it misses 4.5:1 on some grounds.
    let danger = variant == Variant::Danger;
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(theme.unit)
        .h(theme.row_height * 0.9)
        .px(theme.unit * 2.5)
        .rounded(theme.radius)
        .bg(background)
        .text_color(text)
        .text_size(theme.text.body)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(danger, |button| button.border_1().border_color(c.border))
        .hover(move |style| {
            let style = style.bg(hover);
            if danger {
                style.border_color(c.danger)
            } else {
                style
            }
        })
        .active(|style| style.opacity(0.8))
        .child(label.into())
}

/// A square button holding only an icon, for compact row actions.
pub fn icon_button(id: impl Into<ElementId>, icon: IconName, theme: &SeekTheme) -> Stateful<Div> {
    let c = theme.colors;
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(theme.row_height * 0.75)
        .rounded(theme.radius)
        .text_color(c.text_muted)
        .cursor_pointer()
        .hover(move |style| style.bg(c.surface_hover).text_color(c.text))
        .child(Icon::new(icon).size(theme.text.large))
}
