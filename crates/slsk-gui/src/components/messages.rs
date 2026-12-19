//! The message log of a conversation or room.

use std::collections::VecDeque;

use gpui::{
    FontWeight, InteractiveElement, IntoElement, ParentElement, ScrollHandle,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use jiff::tz::TimeZone;
use slsk_core::api::ChatLine;

use crate::model::chat::group_messages;
use crate::model::format;
use crate::theme::SeekTheme;

pub fn message_list(
    id: &'static str,
    lines: &VecDeque<ChatLine>,
    own_name: &str,
    scroll: &ScrollHandle,
    theme: &SeekTheme,
) -> impl IntoElement {
    let c = theme.colors;
    let zone = TimeZone::system();
    // One line per message, like a log: time, name, text. A run of lines
    // from one person names them once.
    let rows = group_messages(lines.iter()).into_iter().flat_map(|group| {
        let name_color = if group.username == own_name {
            c.accent
        } else {
            theme.name_color(&group.username)
        };
        let time = format::clock(group.time, &zone);
        group
            .lines
            .iter()
            .enumerate()
            .map(|(position, &index)| {
                let first = position == 0;
                div()
                    .flex()
                    .items_start()
                    .gap(theme.unit * 2.0)
                    .px(theme.unit * 3.0)
                    .py(px(2.0))
                    .when(first, |row| row.mt(theme.unit))
                    .hover(move |style| style.bg(c.surface.opacity(0.35)))
                    .child(
                        div()
                            .w(px(44.0))
                            .flex_none()
                            .text_size(theme.text.small)
                            .text_color(c.text_muted)
                            .font_features(SeekTheme::tabular_figures())
                            .when(first, |cell| cell.child(time.clone())),
                    )
                    .child(
                        div()
                            .w(px(120.0))
                            .flex_none()
                            .truncate()
                            .text_color(name_color)
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(first, |cell| cell.child(group.username.clone())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(c.text)
                            .line_height(theme.text.body * 1.45)
                            .child(lines[index].text.clone()),
                    )
            })
            .collect::<Vec<_>>()
    });
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .pb(theme.gap)
        .children(rows)
        .when(lines.is_empty(), |list| {
            list.child(
                div()
                    .p(theme.unit * 4.0)
                    .text_color(c.text_muted)
                    .child("No messages yet. Say hello."),
            )
        })
}

/// The message box under a conversation.
pub fn composer(
    input: &gpui::Entity<gpui_component::input::InputState>,
    theme: &SeekTheme,
) -> impl IntoElement {
    div()
        .flex_none()
        .px(theme.unit * 3.0)
        .pb(theme.unit * 3.0)
        .pt(theme.unit)
        .child(crate::components::text_field::text_field(input, theme))
}
