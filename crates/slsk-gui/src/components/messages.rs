//! The message log of a conversation or room.

use std::collections::VecDeque;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use jiff::tz::TimeZone;
use slsk_core::api::{ChatLine, UNSUPPORTED_MESSAGE};
use slsk_core::chat_content::ChatContent;

use crate::app::SeekApp;
use crate::model::chat::group_messages;
use crate::model::format;
use crate::theme::SeekTheme;

pub fn message_list(
    id: &'static str,
    lines: &VecDeque<ChatLine>,
    own_name: &str,
    app: &SeekApp,
    cx: &mut Context<SeekApp>,
) -> impl IntoElement {
    let theme = &app.theme;
    let c = theme.colors;
    let zone = TimeZone::system();
    let mut rows = Vec::new();
    // One line per message, like a log: time, name, text. A run of lines
    // from one person names them once.
    for group in group_messages(lines.iter()) {
        let name_color = if group.username == own_name {
            c.accent
        } else {
            theme.name_color(&group.username)
        };
        let time = format::clock(group.time, &zone);
        for (position, (index, content)) in group.lines.into_iter().enumerate() {
            let first = position == 0;
            let is_action = matches!(content, Some(ChatContent::Action(_)));
            let username = group.username.clone();
            let open_card = cx.listener(move |app, event: &ClickEvent, window, cx| {
                app.open_user_card(&username, event.position(), window, cx);
            });
            let name = div()
                .id(("author", index))
                .debug_selector(move || format!("author-{index}"))
                .text_color(name_color)
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(gpui::Styled::underline)
                .on_click(open_card)
                .child(group.username.clone());
            let text = if let Some(ChatContent::Action(action)) = content {
                div()
                    .flex()
                    .flex_wrap()
                    .italic()
                    .gap_x(theme.unit)
                    .child(name)
                    .child(div().min_w_0().child(action))
                    .into_any_element()
            } else {
                let name_cell = div()
                    .w(px(120.0))
                    .flex_none()
                    .flex()
                    .when(first, |cell| cell.child(name.truncate()));
                let said = said(&lines[index], index, content, app, cx);
                div()
                    .flex()
                    .items_start()
                    .gap(theme.unit * 2.0)
                    .child(name_cell)
                    .child(div().flex_1().min_w_0().child(said))
                    .into_any_element()
            };
            rows.push(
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
                            .flex_1()
                            .min_w_0()
                            .text_color(c.text)
                            .line_height(theme.text.body * 1.45)
                            .when(is_action, |cell| {
                                cell.debug_selector(move || format!("action-{index}"))
                            })
                            .child(text),
                    ),
            );
        }
    }
    let empty = rows.is_empty();
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&app.chat_scroll)
        .pb(theme.gap)
        .children(rows)
        .when(empty, |list| {
            list.child(
                div()
                    .p(theme.unit * 4.0)
                    .text_color(c.text_muted)
                    .child("No messages yet. Say hello."),
            )
        })
}

fn said(
    line: &ChatLine,
    index: usize,
    content: Option<ChatContent>,
    app: &SeekApp,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let theme = &app.theme;
    let muted = theme.colors.text_muted;
    match content {
        None | Some(ChatContent::Hidden | ChatContent::Action(_)) => {
            div().child(line.text.clone()).into_any_element()
        }
        Some(ChatContent::Text(text)) => div().child(text).into_any_element(),
        Some(ChatContent::Reply { to, quote, text }) => div()
            .child(
                div()
                    .truncate()
                    .text_size(theme.text.small)
                    .text_color(muted)
                    .child(if quote.is_empty() {
                        format!("Reply to {to}")
                    } else {
                        format!("Reply to {to}: {quote}")
                    }),
            )
            .child(div().child(text))
            .into_any_element(),
        Some(ChatContent::Reaction { to, emoji }) => div()
            .text_color(muted)
            .child(format!("reacted {emoji} to a message from {to}"))
            .into_any_element(),
        Some(ChatContent::Unsupported) => {
            let copied = app.ui.copied_message.as_ref() == Some(&line.text);
            let original = line.text.clone();
            div()
                .flex()
                .child(
                    div()
                        .id(("unsupported", index))
                        .debug_selector(move || format!("unsupported-{index}"))
                        .italic()
                        .text_color(muted)
                        .cursor_pointer()
                        .hover(gpui::Styled::underline)
                        .on_click(cx.listener(move |app, _, _, cx| app.copy_message(&original, cx)))
                        .child(if copied {
                            "Original message copied"
                        } else {
                            UNSUPPORTED_MESSAGE
                        }),
                )
                .into_any_element()
        }
    }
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
