//! The login screen: a centred card with username, password, a "remember"
//! switch and the state of the connection.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, Context, FontWeight, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, WindowControlArea, div,
    pulsating_between, px,
};
use gpui_component::switch::Switch;
use slsk_config::servers::host_of;
use slsk_core::api::ConnectionState;

use crate::app::SeekApp;
use crate::components::badge::dot;
use crate::components::button::{Variant, button};
use crate::components::deck::tone_color;
use crate::components::text_field::text_field;
use crate::model::status::{connection_label, connection_tone};

pub fn view(
    app: &mut SeekApp,
    _window: &mut Window,
    cx: &mut Context<SeekApp>,
) -> impl IntoElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let connecting = matches!(
        app.state.connection,
        ConnectionState::Connecting | ConnectionState::Reconnecting { .. }
    );

    let status = status_line(app);
    let elsewhere = app.state.logged_in_elsewhere.then(|| {
        div()
            .p(theme.unit * 2.0)
            .rounded(theme.radius)
            .bg(c.warning.opacity(0.15))
            .text_color(c.warning)
            .text_size(theme.text.small)
            .child("This account logged in from another place, so this session was closed. Connect again to take it back.")
    });

    let connect = button(
        "connect",
        if connecting {
            "Connecting…"
        } else {
            "Log In"
        },
        Variant::Primary,
        &theme,
    )
    .w_full()
    .h(theme.row_height * 1.2)
    .on_click(cx.listener(|app, _, window, cx| app.connect(window, cx)));

    let remember = app.ui.remember_password;
    let card = div()
        .w(px(440.0))
        .flex()
        .flex_col()
        .gap(theme.gap * 1.6)
        .p(theme.unit * 6.0)
        .rounded(theme.radius * 1.6)
        .bg(c.chrome)
        .border_1()
        .border_color(c.border)
        .shadow_lg()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(theme.unit)
                .child(
                    div()
                        .text_size(theme.text.title * 1.3)
                        .font_weight(FontWeight::BOLD)
                        .child("Welcome back!"),
                )
                .child(
                    div()
                        .text_color(c.text_muted)
                        .child("Log in to the Soulseek network"),
                ),
        )
        .child(field(
            "Username",
            text_field(&app.inputs.login_username, &theme),
            &theme,
        ))
        .child(field(
            "Password",
            text_field(&app.inputs.login_password, &theme),
            &theme,
        ))
        .child(
            Switch::new("remember-password")
                .checked(remember)
                .label("Remember password in the keychain")
                .on_click(cx.listener(|app, checked: &bool, _, cx| {
                    app.ui.remember_password = *checked;
                    cx.notify();
                })),
        )
        .child(connect)
        .child(status)
        .children(elsewhere)
        .children(unreachable(app, cx))
        .children(where_seek_runs(app, cx));

    div()
        .id("login")
        .debug_selector(|| "login-view".into())
        .size_full()
        .flex()
        .flex_col()
        .bg(c.background)
        .child(
            div()
                .window_control_area(WindowControlArea::Drag)
                .h(px(40.0))
                .w_full(),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(card),
        )
}

/// The server Seek ran on last didn't answer. Logging in here instead
/// would close the session that server may still have.
fn unreachable(app: &SeekApp, cx: &mut Context<SeekApp>) -> Option<impl IntoElement> {
    let theme = &app.theme;
    let (server, reason) = app.unreachable.clone()?;
    Some(
        div()
            .debug_selector(|| "login-unreachable".into())
            .flex()
            .flex_col()
            .items_start()
            .gap(theme.unit * 2.0)
            .p(theme.unit * 2.0)
            .rounded(theme.radius)
            .bg(theme.colors.warning.opacity(0.15))
            .text_size(theme.text.small)
            .child(reason)
            .child(
                button("retry-server", "Try again", Variant::Secondary, theme)
                    .debug_selector(|| "login-retry".into())
                    .on_click(
                        cx.listener(move |app, _, _, cx| app.switch_server(Some(&server), cx)),
                    ),
            ),
    )
}

fn where_seek_runs(app: &SeekApp, cx: &mut Context<SeekApp>) -> Option<impl IntoElement> {
    let theme = &app.theme;
    let servers = app.servers.as_ref()?;
    let current = app.current_server.as_ref().map(|url| {
        let name = servers
            .iter()
            .find(|server| server.url == *url)
            .map_or_else(|| host_of(url), |server| server.name.clone());
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(theme.unit)
            .child(
                div()
                    .text_size(theme.text.small)
                    .text_color(theme.colors.text_muted)
                    .child(format!("Seek runs on {name}.")),
            )
            .child(
                button("use-local", "Use this computer", Variant::Ghost, theme)
                    .debug_selector(|| "login-use-local".into())
                    .on_click(cx.listener(|app, _, _, cx| app.switch_server(None, cx))),
            )
    });
    Some(
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(theme.unit)
            .children(current)
            .child(
                button(
                    "open-connect",
                    "Connect to a server…",
                    Variant::Ghost,
                    theme,
                )
                .debug_selector(|| "login-connect".into())
                .on_click(cx.listener(|app, _, window, cx| app.open_connect(None, window, cx))),
            ),
    )
}

fn field(
    label: &str,
    input: impl IntoElement,
    theme: &crate::theme::SeekTheme,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.unit)
        .child(
            div()
                .text_size(theme.text.small)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.colors.text_muted)
                .child(label.to_owned()),
        )
        .child(input)
}

fn status_line(app: &SeekApp) -> AnyElement {
    let theme = &app.theme;
    let state = &app.state.connection;
    let color = tone_color(connection_tone(state), theme);
    let indicator = dot(color, px(8.0)).into_any_element();
    let pulsing = matches!(
        state,
        ConnectionState::Connecting | ConnectionState::Reconnecting { .. }
    );
    let indicator = if pulsing {
        div()
            .child(indicator)
            .with_animation(
                "connection-pulse",
                Animation::new(Duration::from_millis(1200))
                    .repeat()
                    .with_easing(pulsating_between(0.3, 1.0)),
                gpui::Styled::opacity,
            )
            .into_any_element()
    } else {
        indicator
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(theme.unit * 1.5)
        .text_size(theme.text.small)
        .text_color(theme.colors.text_muted)
        .child(indicator)
        .child(connection_label(state))
        .into_any_element()
}
