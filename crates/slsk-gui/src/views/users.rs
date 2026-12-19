//! Users: buddies with their online state, and the banned and ignored
//! lists. All three live in settings; the engine changes them.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;
use slsk_core::api::Command;

use super::chat::presence;
use super::{empty_state, header, sidebar_body};
use crate::app::{SeekApp, UsersTab};
use crate::components::button::{Variant, button, icon_button};
use crate::components::list_item::{section_label, sidebar_item};
use crate::components::text_field::text_field;

fn tab_title(tab: UsersTab) -> &'static str {
    match tab {
        UsersTab::Buddies => "Buddies",
        UsersTab::Banned => "Banned",
        UsersTab::Ignored => "Ignored",
    }
}

fn tab_icon(tab: UsersTab) -> IconName {
    match tab {
        UsersTab::Buddies => IconName::Users,
        UsersTab::Banned => IconName::Ban,
        UsersTab::Ignored => IconName::EyeOff,
    }
}

fn names(app: &SeekApp, tab: UsersTab) -> Vec<String> {
    let users = app.settings().users;
    match tab {
        UsersTab::Buddies => users.buddies,
        UsersTab::Banned => users.banned,
        UsersTab::Ignored => users.ignored,
    }
}

fn remove_command(tab: UsersTab, username: String) -> Command {
    match tab {
        UsersTab::Buddies => Command::RemoveBuddy(username),
        UsersTab::Banned => Command::UnbanUser(username),
        UsersTab::Ignored => Command::UnignoreUser(username),
    }
}

pub fn sidebar(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let tabs = [UsersTab::Buddies, UsersTab::Banned, UsersTab::Ignored].map(|tab| {
        let count = names(app, tab).len();
        sidebar_item(("users-tab", tab as usize), app.ui.users_tab == tab, &theme)
            .on_click(cx.listener(move |app, _, _, cx| {
                app.ui.users_tab = tab;
                cx.notify();
            }))
            .child(Icon::new(tab_icon(tab)).size(theme.text.large))
            .child(div().flex_1().child(tab_title(tab)))
            .child(div().text_size(theme.text.small).child(count.to_string()))
    });
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Users", app))
        .child(
            sidebar_body("user-lists", app)
                .child(section_label("Lists", &theme))
                .children(tabs),
        )
        .into_any_element()
}

pub fn content(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let tab = app.ui.users_tab;
    let add_bar = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 2.0)
        .px(theme.unit * 3.0)
        .py(theme.unit * 2.0)
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .flex_1()
                .child(text_field(&app.inputs.add_user, &theme)),
        )
        .child(
            button("add-buddy", "Add buddy", Variant::Primary, &theme).on_click(cx.listener(
                |app, _, window, cx| {
                    let user = app.inputs.take(&app.inputs.add_user.clone(), window, cx);
                    if !user.is_empty() {
                        app.client.send(Command::AddBuddy(user));
                    }
                },
            )),
        )
        .child(
            button("ignore-user", "Ignore", Variant::Secondary, &theme).on_click(cx.listener(
                |app, _, window, cx| {
                    let user = app.inputs.take(&app.inputs.add_user.clone(), window, cx);
                    if !user.is_empty() {
                        app.client.send(Command::IgnoreUser(user));
                    }
                },
            )),
        )
        .child(
            button("ban-user", "Ban", Variant::Danger, &theme).on_click(cx.listener(
                |app, _, window, cx| {
                    let user = app.inputs.take(&app.inputs.add_user.clone(), window, cx);
                    if !user.is_empty() {
                        app.client.send(Command::BanUser(user));
                    }
                },
            )),
        );

    let list = names(app, tab);
    let body = if list.is_empty() {
        empty_state(
            match tab {
                UsersTab::Buddies => "No buddies yet",
                UsersTab::Banned => "Nobody is banned",
                UsersTab::Ignored => "Nobody is ignored",
            },
            match tab {
                UsersTab::Buddies => "Add people you trade with often to see when they're online.",
                UsersTab::Banned => "Banned users can't download from your shares.",
                UsersTab::Ignored => "Messages from ignored users are hidden.",
            },
            app,
        )
    } else {
        let rows = list.into_iter().enumerate().map(|(index, username)| {
            let status = match app.state.users.get(&username).map(|p| p.status) {
                Some(slsk_proto::types::UserStatus::Online) => "Online",
                Some(slsk_proto::types::UserStatus::Away) => "Away",
                Some(slsk_proto::types::UserStatus::Offline) => "Offline",
                None => "Status unknown",
            };
            let (message, browse, remove) = (username.clone(), username.clone(), username.clone());
            div()
                .id(("user-row", index))
                .flex()
                .items_center()
                .gap(theme.unit * 2.0)
                .h(theme.row_height * 1.4)
                .px(theme.unit * 2.0)
                .rounded(theme.radius)
                .hover(move |style| style.bg(c.surface_hover.opacity(0.6)))
                .child(presence(app, &username, &theme))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .child(
                            div()
                                .text_color(theme.name_color(&username))
                                .child(username.clone()),
                        )
                        .child(
                            div()
                                .text_size(theme.text.small)
                                .text_color(c.text_muted)
                                .child(status),
                        ),
                )
                .child(
                    icon_button(("user-message", index), IconName::MessageCircle, &theme)
                        .on_click(cx.listener(move |app, _, _, cx| app.open_chat(&message, cx))),
                )
                .child(
                    icon_button(("user-browse", index), IconName::FolderOpen, &theme)
                        .on_click(cx.listener(move |app, _, _, cx| app.browse_user(&browse, cx))),
                )
                .child(
                    icon_button(("user-remove", index), IconName::X, &theme).on_click(cx.listener(
                        move |app, _, _, _| app.client.send(remove_command(tab, remove.clone())),
                    )),
                )
        });
        div()
            .id("user-list")
            .flex()
            .flex_col()
            .flex_1()
            .overflow_y_scroll()
            .p(theme.unit * 2.0)
            .children(rows)
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header(tab_title(tab), app))
        .child(add_bar)
        .child(body)
        .into_any_element()
}
