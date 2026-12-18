//! Private messages: conversations in the sidebar, the open conversation
//! in the content pane.

use gpui::{
    AnyElement, Context, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use gpui_kit_assets::IconName;
use slsk_core::api::Command;
use slsk_proto::types::UserStatus;

use super::{empty_state, header, sidebar_body};
use crate::app::SeekApp;
use crate::components::avatar::avatar;
use crate::components::badge::{count_badge, dot};
use crate::components::button::icon_button;
use crate::components::list_item::{section_label, sidebar_item};
use crate::components::messages::{composer, message_list};
use crate::components::text_field::text_field;
use crate::theme::SeekTheme;

pub fn status_color(app: &SeekApp, username: &str) -> gpui::Hsla {
    let c = app.theme.colors;
    match app
        .state
        .users
        .get(username)
        .map(|presence| presence.status)
    {
        Some(UserStatus::Online) => c.success,
        Some(UserStatus::Away) => c.warning,
        Some(UserStatus::Offline) | None => c.text_muted,
    }
}

/// An avatar with a presence dot on its corner, as in Discord's lists.
pub fn avatar_with_status(app: &SeekApp, username: &str, theme: &SeekTheme) -> impl IntoElement {
    let size = theme.row_height * 0.8;
    div()
        .relative()
        .flex_none()
        .child(avatar(username, size))
        .child(
            div()
                .absolute()
                .bottom(px(-2.0))
                .right(px(-2.0))
                .p(px(2.0))
                .rounded_full()
                .bg(theme.colors.sidebar)
                .child(dot(status_color(app, username), size * 0.3)),
        )
}

pub fn sidebar(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let chats: Vec<(String, u32)> = app
        .state
        .private_chats
        .iter()
        .map(|(name, chat)| (name.clone(), chat.unread))
        .collect();
    let rows = chats
        .into_iter()
        .enumerate()
        .map(|(index, (username, unread))| {
            let selected = app.ui.active_chat.as_ref() == Some(&username);
            let name = username.clone();
            sidebar_item(("chat", index), selected, &theme)
                .on_click(cx.listener(move |app, _, _, cx| app.open_chat(&name, cx)))
                .child(avatar_with_status(app, &username, &theme))
                .child(div().flex_1().truncate().child(username.clone()))
                .children((unread > 0).then(|| count_badge(unread, &theme)))
        });
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Direct Messages", app))
        .child(
            div()
                .px(theme.unit * 1.5)
                .pt(theme.unit * 2.0)
                .child(text_field(&app.inputs.new_chat, &theme)),
        )
        .child(
            sidebar_body("chats", app)
                .child(section_label("Direct messages", &theme))
                .children(rows),
        )
        .into_any_element()
}

pub fn content(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let Some(username) = app.ui.active_chat.clone() else {
        return empty_state(
            "No conversation open",
            "Pick a conversation, or type a username in the sidebar to start one.",
            app,
        );
    };
    let theme = app.theme.clone();
    let own_name = app.state.own_username().unwrap_or_default().to_owned();
    let lines = app
        .state
        .private_chats
        .get(&username)
        .map_or_default(|chat| chat.messages.clone());
    let top = header(username.clone(), app)
        .child(div().flex_1())
        .child(
            icon_button("chat-browse", IconName::FolderOpen, &theme).on_click(cx.listener({
                let username = username.clone();
                move |app, _, _, cx| app.browse_user(&username, cx)
            })),
        )
        .child(
            icon_button("chat-add-buddy", IconName::UserPlus, &theme).on_click(cx.listener({
                let username = username.clone();
                move |app, _, _, _| app.client.send(Command::AddBuddy(username.clone()))
            })),
        );
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(top)
        .child(message_list(
            "private-messages",
            &lines,
            &own_name,
            &app.chat_scroll,
            &theme,
        ))
        .child(composer(&app.inputs.chat_composer, &theme))
        .into_any_element()
}
