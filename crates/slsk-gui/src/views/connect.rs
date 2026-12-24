//! Drawing the Connect view: the form with the saved servers, or the server
//! a code or link offers.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, div, px,
};
use slsk_config::servers::host_of;
use slsk_core::remote::PairingLink;

use crate::components::badge::dot;
use crate::components::button::{Variant, button};
use crate::components::text_field::{labelled_field, text_field};
use crate::connect::{ConnectPanel, Scan};
use crate::theme::SeekTheme;

/// Long enough for any real name, short enough that a made-up one can't
/// push the address out of view.
const LONGEST_NAME: usize = 40;

#[cfg(target_os = "macos")]
const SCREEN_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

impl Render for ConnectPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let c = theme.colors;
        let card = match self.offered().cloned() {
            Some(link) => offer(self, &link, cx),
            None => form(self, cx),
        };
        div()
            .id("connect")
            .debug_selector(|| "connect-view".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(c.background)
            .font_family(theme.font.clone())
            .text_color(c.text)
            .text_size(theme.text.body)
            .child(
                div()
                    .window_control_area(WindowControlArea::Drag)
                    .h(px(40.0))
                    .w_full(),
            )
            .child(
                div()
                    .id("connect-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(div().my_auto().p(theme.gap).child(card)),
            )
    }
}

fn card(theme: &SeekTheme) -> Div {
    div()
        .w(px(440.0))
        .max_w_full()
        .flex()
        .flex_col()
        .gap(theme.gap * 1.6)
        .p(theme.unit * 6.0)
        .rounded(theme.radius * 1.6)
        .bg(theme.colors.chrome)
        .border_1()
        .border_color(theme.colors.border)
        .shadow_lg()
}

fn heading(title: String, theme: &SeekTheme) -> Div {
    div()
        .text_size(theme.text.title * 1.3)
        .font_weight(FontWeight::BOLD)
        .child(title)
}

fn muted(text: impl Into<String>, theme: &SeekTheme) -> Div {
    div()
        .text_size(theme.text.small)
        .text_color(theme.colors.text_muted)
        .child(text.into())
}

fn error_line(panel: &ConnectPanel) -> Option<Div> {
    let theme = &panel.theme;
    panel.error.clone().map(|error| {
        div()
            .debug_selector(|| "connect-error".into())
            .text_size(theme.text.small)
            .text_color(theme.colors.danger)
            .child(error)
    })
}

fn offer(panel: &ConnectPanel, link: &PairingLink, cx: &mut Context<ConnectPanel>) -> AnyElement {
    let theme = &panel.theme;
    let connecting = panel.is_connecting();
    card(theme)
        .debug_selector(|| "connect-offer".into())
        .child(heading(format!("Connect to {}?", shown_name(link)), theme))
        .child(
            div()
                .p(theme.unit * 2.0)
                .rounded(theme.radius)
                .bg(theme.colors.surface)
                .font_weight(FontWeight::MEDIUM)
                .child(link.shown_address().to_owned()),
        )
        .child(muted(
            "Connect only if this is your server. It will handle your Soulseek login.",
            theme,
        ))
        .children(error_line(panel))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.unit * 2.0)
                .child(
                    button("connect-refuse", "Not this one", Variant::Ghost, theme)
                        .debug_selector(|| "connect-offer-refuse".into())
                        .on_click(cx.listener(|panel, _, _, cx| panel.refuse(cx))),
                )
                .child(
                    button(
                        "connect-accept",
                        connect_label(connecting),
                        Variant::Primary,
                        theme,
                    )
                    .debug_selector(|| "connect-offer-accept".into())
                    .on_click(cx.listener(|panel, _, _, cx| panel.accept(cx))),
                ),
        )
        .into_any_element()
}

fn connect_label(connecting: bool) -> &'static str {
    if connecting {
        "Connecting…"
    } else {
        "Connect"
    }
}

fn shown_name(link: &PairingLink) -> String {
    let name: String = link
        .name
        .as_deref()
        .unwrap_or_default()
        .chars()
        .filter(|letter| !letter.is_control())
        .take(LONGEST_NAME)
        .collect();
    if name.trim().is_empty() {
        host_of(&link.url)
    } else {
        name
    }
}

fn form(panel: &ConnectPanel, cx: &mut Context<ConnectPanel>) -> AnyElement {
    let theme = &panel.theme;
    let width = px(440.0);
    card(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.unit)
                .child(heading("Connect to a server".into(), theme))
                .child(muted(
                    "Use Seek on a computer or server that runs seekd.",
                    theme,
                )),
        )
        .child(
            div()
                .debug_selector(|| "connect-address".into())
                .child(labelled_field(
                    "Address",
                    text_field(&panel.address, theme),
                    width,
                    None,
                    None,
                    theme,
                )),
        )
        .child(
            div()
                .debug_selector(|| "connect-token".into())
                .child(labelled_field(
                    "Access token",
                    text_field(&panel.token, theme),
                    width,
                    Some("The one you open the web UI with."),
                    None,
                    theme,
                )),
        )
        .children(error_line(panel))
        .child(
            button(
                "connect-submit",
                connect_label(panel.is_connecting()),
                Variant::Primary,
                theme,
            )
            .debug_selector(|| "connect-submit".into())
            .w_full()
            .on_click(cx.listener(|panel, _, window, cx| panel.submit(window, cx))),
        )
        .child(scan_section(panel, cx))
        .when(!panel.saved.is_empty(), |card| {
            card.child(saved_section(panel, cx))
        })
        .child(
            button("connect-back", "Back", Variant::Ghost, theme)
                .debug_selector(|| "connect-back".into())
                .on_click(cx.listener(|panel, _, _, cx| panel.close(cx))),
        )
        .into_any_element()
}

fn section(title: &str, theme: &SeekTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(theme.unit * 1.5)
        .pt(theme.gap * 1.2)
        .border_t_1()
        .border_color(theme.colors.border)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
}

fn scan_section(panel: &ConnectPanel, cx: &mut Context<ConnectPanel>) -> impl IntoElement {
    let theme = &panel.theme;
    let find = |label: &'static str, cx: &mut Context<ConnectPanel>| {
        button("connect-find-code", label, Variant::Secondary, theme)
            .debug_selector(|| "connect-find-code".into())
            .on_click(cx.listener(|panel, _, _, cx| panel.find_code(cx)))
    };
    let section = section("Pairing code", theme).child(muted(
        "In the web UI, open Settings → General → Pair a device and show the code.",
        theme,
    ));
    let section = match &panel.scan {
        Scan::Starting => section,
        Scan::Looking => section.child(
            div()
                .flex()
                .items_center()
                .gap(theme.unit * 1.5)
                .child(dot(theme.colors.accent, px(8.0)))
                .child("Looking for a code on screen…"),
        ),
        Scan::AsksEachTime { found_nothing } => section
            .child(find(
                if panel.is_reading_once() {
                    "Looking…"
                } else {
                    "Find code on screen"
                },
                cx,
            ))
            .when(*found_nothing, |section| {
                section.child(muted("No pairing code found on screen.", theme))
            }),
        Scan::NeedsPermission { asked: false } => {
            section
                .child(find("Find code on screen", cx))
                .child(muted(
                    "macOS will ask to let Seek record the screen. Seek looks for the code only while this view is open, and keeps no pictures.",
                    theme,
                ))
        }
        Scan::NeedsPermission { asked: true } => section
            .child(muted(
                "Allow Seek under Privacy & Security → Screen & System Audio Recording, then quit Seek and open it again.",
                theme,
            ))
            .child(screen_settings_button(theme)),
        Scan::Unavailable => {
            section.child(muted("Seek can't look at the screen on this system.", theme))
        }
        Scan::Failed { error, asked } => section
            .child(muted(format!("Couldn't look at the screen: {error}"), theme))
            .when(*asked, |section| section.child(find("Try again", cx))),
    };
    section.when(panel.sees_current, |section| {
        section.child(
            muted("The code on screen is for the server you're using.", theme)
                .debug_selector(|| "connect-already".into()),
        )
    })
}

fn screen_settings_button(theme: &SeekTheme) -> impl IntoElement {
    button(
        "connect-screen-settings",
        "Open System Settings",
        Variant::Secondary,
        theme,
    )
    .debug_selector(|| "connect-screen-settings".into())
    .on_click(|_, _, cx| {
        #[cfg(target_os = "macos")]
        cx.open_url(SCREEN_SETTINGS);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    })
}

fn saved_section(panel: &ConnectPanel, cx: &mut Context<ConnectPanel>) -> impl IntoElement {
    let theme = &panel.theme;
    let rows = panel.saved.iter().enumerate().map(|(index, server)| {
        let in_use = panel.current.as_ref() == Some(&server.url);
        let picked = server.clone();
        div()
            .flex()
            .items_center()
            .gap(theme.unit * 2.0)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(server.name.clone()))
                    .child(muted(server.url.clone(), theme).truncate()),
            )
            .child(if in_use {
                muted("In use", theme).into_any_element()
            } else {
                button(
                    ("connect-saved", index),
                    "Switch",
                    Variant::Secondary,
                    theme,
                )
                .debug_selector(move || format!("connect-saved-{index}"))
                .on_click(cx.listener(move |panel, _, _, cx| panel.pick_saved(&picked, cx)))
                .into_any_element()
            })
    });
    section("Saved servers", theme).children(rows)
}
