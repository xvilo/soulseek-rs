//! The screens. `root` picks between the login screen and the main layout:
//! a rail of sections, a sidebar whose contents depend on the section, the
//! section's content, and the status bar.

pub mod browse;
pub mod chat;
pub mod login;
pub mod rooms;
pub mod search;
pub mod settings;
pub mod transfers;
pub mod users;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, div, px,
};

use crate::app::{Section, SeekApp};
use crate::components::context_menu::context_menu;
use crate::components::rail::rail;
use crate::components::status_bar::status_bar;

pub const SIDEBAR_WIDTH: f32 = 248.0;
/// Height of the strip at the top of every column, which also sits under the
/// transparent macOS titlebar and drags the window.
pub const HEADER_HEIGHT: f32 = 48.0;

pub fn root(app: &mut SeekApp, window: &mut Window, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = app.theme.clone();
    let body = if app.shows_main_layout() {
        main_layout(app, window, cx).into_any_element()
    } else {
        login::view(app, window, cx).into_any_element()
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.colors.background)
        .text_color(theme.colors.text)
        .text_size(theme.text.body)
        .child(body)
        .children(context_menu(app, cx))
}

fn main_layout(
    app: &mut SeekApp,
    window: &mut Window,
    cx: &mut Context<SeekApp>,
) -> impl IntoElement {
    let theme = app.theme.clone();
    let (sidebar, content) = match app.ui.section {
        Section::Search => (search::sidebar(app, cx), search::content(app, window, cx)),
        Section::Transfers => (transfers::sidebar(app, cx), transfers::content(app, cx)),
        Section::Browse => (browse::sidebar(app, cx), browse::content(app, cx)),
        Section::Chat => (chat::sidebar(app, cx), chat::content(app, cx)),
        Section::Rooms => (rooms::sidebar(app, cx), rooms::content(app, cx)),
        Section::Users => (users::sidebar(app, cx), users::content(app, cx)),
        Section::Settings => (
            settings::sidebar(app, cx),
            settings::content(app, window, cx),
        ),
    };
    div()
        .debug_selector(|| "main-layout".into())
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(rail(app, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(SIDEBAR_WIDTH))
                        .h_full()
                        .bg(theme.colors.sidebar)
                        .child(sidebar),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(theme.colors.background)
                        .child(content),
                ),
        )
        .child(status_bar(app, cx))
}

/// The top strip of a column: a title and optional controls on the right.
pub fn header(title: impl Into<gpui::SharedString>, app: &SeekApp) -> gpui::Div {
    let theme = &app.theme;
    div()
        .window_control_area(WindowControlArea::Drag)
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 2.0)
        .h(px(HEADER_HEIGHT))
        .px(theme.unit * 3.0)
        .border_b_1()
        .border_color(theme.colors.border)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.colors.text)
                .truncate()
                .child(title.into()),
        )
}

/// A calm placeholder for an empty pane.
pub fn empty_state(title: &str, detail: &str, app: &SeekApp) -> AnyElement {
    let theme = &app.theme;
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(theme.unit * 2.0)
        .p(theme.unit * 6.0)
        .child(
            div()
                .text_size(theme.text.title)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.colors.text)
                .child(title.to_owned()),
        )
        .child(
            div()
                .max_w(px(420.0))
                .text_color(theme.colors.text_muted)
                .text_center()
                .child(detail.to_owned()),
        )
        .into_any_element()
}

/// A scrolling column for the sidebar, below its header.
pub fn sidebar_body(id: &'static str, app: &SeekApp) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(app.theme.unit * 1.5)
        .pb(app.theme.unit * 2.0)
        .gap(px(2.0))
}
