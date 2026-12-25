//! Chat rooms: joined rooms in the sidebar; the room's messages and member
//! list, or the list of all rooms to join, in the content pane.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;
use slsk_core::api::Command;

use super::chat::presence_mark;
use super::{empty_state, header, sidebar_body};
use crate::app::{MenuAction, SeekApp};
use crate::components::badge::count_badge;
use crate::components::button::{Variant, button, icon_button};
use crate::components::composer::composer;
use crate::components::list_item::{section_label, sidebar_item};
use crate::components::messages::message_list;
use crate::components::text_field::text_field;
use slsk_proto::types::UserStatus;

pub fn sidebar(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let browser = sidebar_item("room-browser", app.ui.show_room_browser, &theme)
        .on_click(cx.listener(|app, _, _, cx| {
            app.ui.show_room_browser = true;
            app.client.send(Command::RefreshRoomList);
            cx.notify();
        }))
        .child(Icon::new(IconName::Compass).size(theme.text.large))
        .child("Find rooms");
    let rooms: Vec<(String, u32)> = app
        .state
        .rooms
        .iter()
        .map(|(name, room)| (name.clone(), room.unread))
        .collect();
    let rows = rooms
        .into_iter()
        .enumerate()
        .map(|(index, (name, unread))| {
            let selected = !app.ui.show_room_browser && app.ui.active_room.as_ref() == Some(&name);
            let room = name.clone();
            sidebar_item(("room", index), selected, &theme)
                .on_click(cx.listener(move |app, _, _, cx| app.open_room(&room, cx)))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .when(unread > 0, |label| {
                            label
                                .text_color(theme.colors.text)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .child(name.clone()),
                )
                .children((unread > 0).then(|| count_badge(unread, &theme)))
        });
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Rooms", app))
        .child(
            sidebar_body("rooms", app)
                .pt(theme.unit * 2.0)
                .child(browser)
                .child(section_label("Joined", &theme))
                .children(rows),
        )
        .into_any_element()
}

pub fn content(app: &mut SeekApp, window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
    match app.ui.active_room.clone() {
        Some(room) if !app.ui.show_room_browser && app.state.rooms.contains_key(&room) => {
            room_view(app, &room, window, cx)
        }
        _ => room_browser(app, cx),
    }
}

fn room_browser(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let filter = app.inputs.text(&app.inputs.room_filter, cx).to_lowercase();
    let mut rooms = app.state.room_list.clone();
    rooms.retain(|room| room.name.to_lowercase().contains(filter.trim()));
    rooms.sort_by_key(|room| std::cmp::Reverse(room.user_count));
    let rows = rooms.into_iter().enumerate().map(|(index, room)| {
        let joined = app.state.rooms.contains_key(&room.name);
        let name = room.name.clone();
        div()
            .id(("room-list", index))
            .flex()
            .items_center()
            .gap(theme.unit * 2.0)
            .h(theme.row_height * 1.3)
            .px(theme.unit * 2.0)
            .rounded(theme.radius)
            .hover(move |style| style.bg(c.surface_hover.opacity(0.6)))
            .child(
                Icon::new(IconName::Hash)
                    .size(theme.text.large)
                    .text_color(c.text_muted),
            )
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::MEDIUM)
                    .child(room.name.clone()),
            )
            .child(
                div()
                    .text_size(theme.text.small)
                    .text_color(c.text_muted)
                    .child(format!("{} users", room.user_count)),
            )
            .child(if joined {
                button(("open-room", index), "Open", Variant::Secondary, &theme)
                    .on_click(cx.listener(move |app, _, _, cx| app.open_room(&name, cx)))
            } else {
                button(("join-room", index), "Join", Variant::Primary, &theme).on_click(
                    cx.listener(move |app, _, _, cx| {
                        app.client.send(Command::JoinRoom(name.clone()));
                        app.ui.active_room = Some(name.clone());
                        app.ui.show_room_browser = false;
                        cx.notify();
                    }),
                )
            })
    });
    let list = div()
        .id("room-browser-list")
        .flex()
        .flex_col()
        .flex_1()
        .overflow_y_scroll()
        .px(theme.unit * 2.0)
        .py(theme.unit)
        .children(rows);
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Find a room", app))
        .child(
            div()
                .px(theme.unit * 3.0)
                .py(theme.unit * 2.0)
                .child(text_field(&app.inputs.room_filter, &theme)),
        )
        .child(if app.state.room_list.is_empty() {
            empty_state(
                "No rooms yet",
                "The room list arrives from the server shortly after you log in.",
                app,
            )
        } else {
            list.into_any_element()
        })
        .into_any_element()
}

fn room_view(
    app: &mut SeekApp,
    room: &str,
    window: &mut Window,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let own_name = app.state.own_username().unwrap_or_default().to_owned();
    let Some(state) = app.state.rooms.get(room).cloned() else {
        return empty_state("Not in this room", "", app);
    };
    let leave_room = room.to_owned();
    let top = header(room.to_owned(), app)
        .child(
            div()
                .text_size(theme.text.small)
                .text_color(c.text_muted)
                .child(format!("{} members", state.members.len())),
        )
        .child(div().flex_1())
        .child(
            icon_button("toggle-members", IconName::Users, &theme).on_click(cx.listener(
                |app, _, _, cx| {
                    app.ui.show_members = !app.ui.show_members;
                    cx.notify();
                },
            )),
        )
        .child(
            button("leave-room", "Leave", Variant::Danger, &theme).on_click(cx.listener(
                move |app, _, _, cx| {
                    app.client.send(Command::LeaveRoom(leave_room.clone()));
                    cx.notify();
                },
            )),
        );

    let members = app.ui.show_members.then(|| {
        let mut sorted = state.members.clone();
        sorted.sort_by(|a, b| {
            (a.status == UserStatus::Offline, a.username.to_lowercase())
                .cmp(&(b.status == UserStatus::Offline, b.username.to_lowercase()))
        });
        let rows = sorted.into_iter().enumerate().map(|(index, member)| {
            let actions = vec![
                MenuAction::MessageUser(member.username.clone()),
                MenuAction::BrowseUser(member.username.clone()),
                MenuAction::AddBuddy(member.username.clone()),
                MenuAction::IgnoreUser(member.username.clone()),
            ];
            let name = member.username.clone();
            sidebar_item(("member", index), false, &theme)
                .debug_selector(move || format!("member-{index}"))
                .on_click(cx.listener(move |app, event: &ClickEvent, window, cx| {
                    app.open_user_card(&name, event.position(), window, cx);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                        app.open_context_menu(event.position, actions.clone(), cx);
                    }),
                )
                // The room's member list carries each status, which the
                // presence table may not have for everyone in the room.
                .child(presence_mark(Some(member.status), &theme))
                .child(div().flex_1().truncate().child(member.username.clone()))
        });
        div()
            .id("room-members")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(232.0))
            .h_full()
            .overflow_y_scroll()
            .bg(c.chrome)
            .px(theme.unit * 1.5)
            .child(section_label(
                &format!("Members  {}", state.members.len()),
                &theme,
            ))
            .children(rows)
    });

    div()
        .flex()
        .flex_col()
        .size_full()
        .child(top)
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(message_list(
                            "room-messages",
                            &state.messages,
                            &own_name,
                            app,
                            cx,
                        ))
                        .child(composer(app, &app.inputs.room_composer, window, cx)),
                )
                .children(members),
        )
        .into_any_element()
}
