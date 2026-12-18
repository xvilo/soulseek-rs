//! A Discord-style message list: consecutive lines from one person share a
//! single avatar, name and time.

use std::collections::VecDeque;

use gpui::{
    FontWeight, InteractiveElement, IntoElement, ParentElement, ScrollHandle,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};
use jiff::tz::TimeZone;
use slsk_core::api::ChatLine;

use crate::components::avatar::avatar;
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
    let groups = group_messages(lines.iter()).into_iter().map(|group| {
        let name_color = if group.username == own_name {
            c.accent
        } else {
            c.text
        };
        div()
            .flex()
            .gap(theme.unit * 2.0)
            .px(theme.unit * 3.0)
            .py(theme.unit)
            .mt(theme.gap * 0.6)
            .hover(move |style| style.bg(c.surface.opacity(0.35)))
            .child(avatar(&group.username, theme.text.body * 2.8))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(theme.unit * 1.5)
                            .child(
                                div()
                                    .text_color(name_color)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(group.username.clone()),
                            )
                            .child(
                                div()
                                    .text_size(theme.text.small)
                                    .text_color(c.text_muted)
                                    .child(format::clock(group.time, &zone)),
                            ),
                    )
                    .children(group.lines.iter().map(|&index| {
                        div()
                            .text_color(c.text)
                            .line_height(theme.text.body * 1.45)
                            .child(lines[index].text.clone())
                    })),
            )
    });
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .pb(theme.gap)
        .children(groups)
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
