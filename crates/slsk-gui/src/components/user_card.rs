//! The card a click on a name opens: who that is, and what can be done
//! with them.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, anchored, deferred, div, img, px,
};
use slsk_core::api::Command;
use slsk_core::state::UserPresence;
use slsk_proto::types::UserStatus;

use crate::app::SeekApp;
use crate::components::button::{Variant, button};
use crate::model::chat::initials;
use crate::model::format;
use crate::theme::SeekTheme;
use crate::views::chat::presence_mark;

const WIDTH: f32 = 320.0;
const PICTURE_SIDE: f32 = 56.0;

pub fn user_card(app: &SeekApp, cx: &mut Context<SeekApp>) -> Option<impl IntoElement> {
    let card = app.ui.user_card.as_ref()?;
    let theme = &app.theme;
    let c = theme.colors;
    let username = card.username.as_str();
    let known = app.state.known_user(username);
    let is_me = app.state.own_username() == Some(username);
    let body = div()
        .id("user-card")
        .debug_selector(|| "user-card".into())
        .occlude()
        .w(px(WIDTH))
        .p(theme.unit * 3.0)
        .flex()
        .flex_col()
        .gap(theme.unit * 2.5)
        .rounded(theme.radius)
        .bg(c.surface)
        .border_1()
        .border_color(c.border)
        .shadow_lg()
        .on_mouse_down_out(cx.listener(|app, _, _, cx| app.close_user_card(cx)))
        .child(heading(app, username, known.as_ref()))
        .children(profile_text(app, username))
        .child(facts(app, username, known.as_ref()))
        .when(!is_me, |body| body.children(actions(app, username, cx)));
    Some(deferred(
        anchored()
            .position(card.position)
            .snap_to_window_with_margin(px(8.0))
            .child(body),
    ))
}

fn heading(app: &SeekApp, username: &str, known: Option<&UserPresence>) -> impl IntoElement {
    let theme = &app.theme;
    let c = theme.colors;
    let side = px(PICTURE_SIDE);
    let picture = app
        .ui
        .user_card
        .as_ref()
        .and_then(|card| card.picture.clone());
    let avatar = match picture {
        Some(picture) => img(picture)
            .size(side)
            .rounded(theme.radius)
            .into_any_element(),
        None => div()
            .size(side)
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.radius)
            .bg(theme.name_color(username).opacity(0.2))
            .text_color(theme.name_color(username))
            .text_size(theme.text.large)
            .font_weight(FontWeight::SEMIBOLD)
            .child(initials(username))
            .into_any_element(),
    };
    let status = known.map(|known| known.status);
    let mut words = vec![match status {
        Some(UserStatus::Online) => "Online",
        Some(UserStatus::Away) => "Away",
        Some(UserStatus::Offline) => "Offline",
        None => "Asking the server…",
    }];
    if known.is_some_and(|known| known.privileged) {
        words.push("privileged");
    }
    if app.state.own_username() == Some(username) {
        words.push("this is you");
    }
    div()
        .flex()
        .items_center()
        .gap(theme.unit * 2.5)
        .child(div().flex_none().child(avatar))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(theme.text.large)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.text)
                        .child(username.to_owned()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.unit * 1.5)
                        .text_size(theme.text.small)
                        .text_color(c.text_muted)
                        .child(presence_mark(status, theme))
                        .child(words.join(" · ")),
                ),
        )
}

fn profile_text(app: &SeekApp, username: &str) -> Option<AnyElement> {
    let theme = &app.theme;
    let own = app.state.own_username() == Some(username);
    let text = if own {
        app.settings().profile.description
    } else {
        app.state.user_infos.get(username)?.description.clone()
    };
    let text = text.trim().to_owned();
    (!text.is_empty()).then(|| {
        div()
            .id("user-card-text")
            .max_h(px(140.0))
            .overflow_y_scroll()
            .text_color(theme.colors.text)
            .child(text)
            .into_any_element()
    })
}

fn facts(app: &SeekApp, username: &str, known: Option<&UserPresence>) -> impl IntoElement {
    let theme = &app.theme;
    let mut rows = Vec::new();
    if let Some(stats) = known.and_then(|known| known.stats) {
        rows.push((
            "Shares",
            format!(
                "{} files in {} folders",
                format::count(stats.files),
                format::count(stats.dirs)
            ),
        ));
        rows.push(("Speed", format::speed(u64::from(stats.avg_speed))));
    }
    if app.state.own_username() != Some(username) {
        rows.push(("Uploads", uploads(app, username)));
    }
    let rooms = app.state.rooms_with(username);
    if !rooms.is_empty() {
        rows.push(("Rooms", rooms.join(", ")));
    }
    div()
        .flex()
        .flex_col()
        .gap(theme.unit)
        .text_size(theme.text.small)
        .children(
            rows.into_iter()
                .map(|(label, value)| fact(label, value, theme)),
        )
}

/// What only the user's own client can tell.
fn uploads(app: &SeekApp, username: &str) -> String {
    if let Some(info) = app.state.user_infos.get(username) {
        return format!(
            "{} slots, {}, {} queued",
            info.upload_slots,
            if info.slots_free { "free" } else { "all busy" },
            format::count(info.queue_size)
        );
    }
    let gave_up = app
        .ui
        .user_card
        .as_ref()
        .is_some_and(|card| card.waited_long);
    if gave_up || app.state.user_info_failures.contains_key(username) {
        "Didn't answer".into()
    } else {
        "Asking them…".into()
    }
}

fn fact(label: &'static str, value: String, theme: &SeekTheme) -> impl IntoElement {
    let c = theme.colors;
    div()
        .flex()
        .gap(theme.unit * 2.0)
        .child(
            div()
                .w(px(64.0))
                .flex_none()
                .text_color(c.text_muted)
                .child(label),
        )
        .child(div().flex_1().min_w_0().text_color(c.text).child(value))
}

fn actions(app: &SeekApp, username: &str, cx: &mut Context<SeekApp>) -> Vec<AnyElement> {
    let theme = &app.theme;
    let users = app.settings().users;
    let listed = |list: &[String]| list.iter().any(|user| user == username);
    if app
        .ui
        .user_card
        .as_ref()
        .is_some_and(|card| card.confirm_ban)
    {
        let name = username.to_owned();
        return vec![
            div()
                .text_color(theme.colors.text)
                .child(format!(
                    "Ban {username}? They can't browse or download from you anymore."
                ))
                .into_any_element(),
            div()
                .flex()
                .gap(theme.unit * 2.0)
                .child(
                    button("user-card-ban-confirm", "Ban", Variant::Danger, theme)
                        .debug_selector(|| "user-card-ban-confirm".into())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.client.send(Command::BanUser(name.clone()));
                            app.close_user_card(cx);
                        })),
                )
                .child(
                    button("user-card-ban-cancel", "Cancel", Variant::Ghost, theme).on_click(
                        cx.listener(|app, _, _, cx| {
                            if let Some(card) = &mut app.ui.user_card {
                                card.confirm_ban = false;
                            }
                            cx.notify();
                        }),
                    ),
                )
                .into_any_element(),
        ];
    }
    let (message, browse) = (username.to_owned(), username.to_owned());
    let main = div()
        .flex()
        .gap(theme.unit * 2.0)
        .child(
            button("user-card-message", "Message", Variant::Primary, theme)
                .flex_1()
                .debug_selector(|| "user-card-message".into())
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.close_user_card(cx);
                    app.open_chat(&message, cx);
                })),
        )
        .child(
            button("user-card-browse", "Browse files", Variant::Ghost, theme)
                .flex_1()
                .border_1()
                .border_color(theme.colors.border)
                .debug_selector(|| "user-card-browse".into())
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.close_user_card(cx);
                    app.browse_user(&browse, cx);
                })),
        );
    let toggle = |id: &'static str, label: &'static str, command: Command| {
        button(id, label, Variant::Ghost, theme)
            .px(theme.unit * 1.5)
            .debug_selector(move || id.into())
            .on_click(cx.listener(move |app, _, _, cx| {
                app.client.send(command.clone());
                cx.notify();
            }))
    };
    let name = username.to_owned();
    let buddy = if listed(&users.buddies) {
        toggle(
            "user-card-buddy",
            "Remove buddy",
            Command::RemoveBuddy(name),
        )
    } else {
        toggle("user-card-buddy", "Add buddy", Command::AddBuddy(name))
    };
    let name = username.to_owned();
    let ignore = if listed(&users.ignored) {
        toggle(
            "user-card-ignore",
            "Stop ignoring",
            Command::UnignoreUser(name),
        )
    } else {
        toggle("user-card-ignore", "Ignore", Command::IgnoreUser(name))
    };
    let ban = if listed(&users.banned) {
        toggle(
            "user-card-ban",
            "Unban",
            Command::UnbanUser(username.to_owned()),
        )
    } else {
        button("user-card-ban", "Ban", Variant::Ghost, theme)
            .px(theme.unit * 1.5)
            .debug_selector(|| "user-card-ban".into())
            .on_click(cx.listener(|app, _, _, cx| {
                if let Some(card) = &mut app.ui.user_card {
                    card.confirm_ban = true;
                }
                cx.notify();
            }))
    };
    vec![
        main.into_any_element(),
        div()
            .flex()
            .flex_wrap()
            .gap(theme.unit)
            .child(buddy)
            .child(ignore)
            .child(ban)
            .into_any_element(),
    ]
}
