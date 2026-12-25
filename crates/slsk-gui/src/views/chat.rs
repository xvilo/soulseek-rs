//! Private messages: conversations in the sidebar, the open conversation
//! in the content pane.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_kit_assets::IconName;
use slsk_core::api::Command;
use slsk_proto::types::UserStatus;

use super::{empty_state, header, sidebar_body};
use crate::app::SeekApp;
use crate::components::badge::count_badge;
use crate::components::button::icon_button;
use crate::components::composer::composer;
use crate::components::list_item::sidebar_item;
use crate::components::messages::message_list;
use crate::components::text_field::text_field;
use crate::theme::SeekTheme;

fn known_status(app: &SeekApp, username: &str) -> Option<UserStatus> {
    app.state
        .users
        .get(username)
        .map(|presence| presence.status)
}

fn status_color(status: Option<UserStatus>, theme: &SeekTheme) -> gpui::Hsla {
    let c = theme.colors;
    match status {
        Some(UserStatus::Online) => c.success,
        Some(UserStatus::Away) => c.warning,
        Some(UserStatus::Offline) | None => c.text_muted,
    }
}

/// A presence mark before a name. Online is filled, away is half filled
/// and offline (or unknown) is an empty ring, so the state reads without
/// colour too.
pub fn presence_mark(status: Option<UserStatus>, theme: &SeekTheme) -> impl IntoElement {
    let color = status_color(status, theme);
    let size = px(8.0);
    let ring = div()
        .flex_none()
        .flex()
        .items_end()
        .size(size)
        .rounded_full()
        .border_1()
        .border_color(color)
        .overflow_hidden();
    match status {
        Some(UserStatus::Online) => ring.bg(color),
        Some(UserStatus::Away) => ring.child(div().w_full().h(px(4.0)).bg(color)),
        Some(UserStatus::Offline) | None => ring,
    }
    .ml(theme.unit * 0.5)
}

pub fn presence(app: &SeekApp, username: &str, theme: &SeekTheme) -> impl IntoElement {
    presence_mark(known_status(app, username), theme)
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
                .child(presence(app, &username, &theme))
                .child(div().flex_1().truncate().child(username.clone()))
                .children((unread > 0).then(|| count_badge(unread, &theme)))
        });
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Messages", app))
        .child(
            div()
                .px(theme.unit * 1.5)
                .pt(theme.unit * 2.0)
                .child(text_field(&app.inputs.new_chat, &theme)),
        )
        .child(sidebar_body("chats", app).children(rows))
        .into_any_element()
}

pub fn content(app: &mut SeekApp, window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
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
    let top = header("", app)
        .child(
            div()
                .id("chat-title")
                .debug_selector(|| "chat-title".into())
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.colors.text)
                .cursor_pointer()
                .hover(gpui::Styled::underline)
                .on_click(cx.listener({
                    let username = username.clone();
                    move |app, event: &ClickEvent, window, cx| {
                        app.open_user_card(&username, event.position(), window, cx);
                    }
                }))
                .child(username.clone()),
        )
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
        .child(message_list("private-messages", &lines, &own_name, app, cx))
        .child(composer(app, &app.inputs.chat_composer, window, cx))
        .into_any_element()
}
