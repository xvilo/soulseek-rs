//! The screens. `root` picks between the login screen and the main layout:
//! the top bar with the section tabs and search, the section itself (with a
//! list pane on the left where the section is a list and its detail), and
//! the deck along the bottom.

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
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::actions::{
    About, CheckForUpdates, FocusSearch, MAIN_CONTEXT, OpenSettings, ShowBrowse, ShowMessages,
    ShowRooms, ShowSearch, ShowTransfers, ShowUsers,
};
use crate::app::{Section, SeekApp, SettingsPage};
use crate::components::context_menu::context_menu;
use crate::components::deck::deck;
use crate::components::top_bar::top_bar;

pub const SIDEBAR_WIDTH: f32 = 240.0;
/// Height of the title strip at the top of a pane.
pub const HEADER_HEIGHT: f32 = 40.0;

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
        .font_family(theme.font.clone())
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
    let (pane, content) = match app.ui.section {
        Section::Search => (None, search::content(app, window, cx)),
        Section::Transfers => (None, transfers::content(app, cx)),
        Section::Browse => (Some(browse::sidebar(app, cx)), browse::content(app, cx)),
        Section::Chat => (Some(chat::sidebar(app, cx)), chat::content(app, cx)),
        Section::Rooms => (Some(rooms::sidebar(app, cx)), rooms::content(app, cx)),
        Section::Users => (Some(users::sidebar(app, cx)), users::content(app, cx)),
        Section::Settings => (
            Some(settings::sidebar(app, cx)),
            settings::content(app, window, cx),
        ),
    };
    let pane = pane.map(|pane| {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .bg(theme.colors.chrome)
            .border_r_1()
            .border_color(theme.colors.border)
            .child(pane)
    });
    div()
        .debug_selector(|| "main-layout".into())
        .id("main-layout")
        .key_context(MAIN_CONTEXT)
        .track_focus(&app.focus_handle)
        .on_action(cx.listener(|app, _: &FocusSearch, window, cx| app.focus_search(window, cx)))
        .on_action(cx.listener(|app, _: &OpenSettings, _, cx| {
            app.select_section(Section::Settings, cx);
        }))
        .on_action(cx.listener(|app, _: &About, _, cx| {
            app.open_settings(SettingsPage::Account, cx);
        }))
        .on_action(cx.listener(|app, _: &CheckForUpdates, _, cx| {
            app.open_settings(SettingsPage::Account, cx);
            app.check_for_update_now(cx);
        }))
        .on_action(cx.listener(|app, _: &ShowSearch, _, cx| {
            app.select_section(Section::Search, cx);
        }))
        .on_action(cx.listener(|app, _: &ShowTransfers, _, cx| {
            app.select_section(Section::Transfers, cx);
        }))
        .on_action(cx.listener(|app, _: &ShowBrowse, _, cx| {
            app.select_section(Section::Browse, cx);
        }))
        .on_action(cx.listener(|app, _: &ShowMessages, _, cx| {
            app.select_section(Section::Chat, cx);
        }))
        .on_action(cx.listener(|app, _: &ShowRooms, _, cx| {
            app.select_section(Section::Rooms, cx);
        }))
        .on_action(cx.listener(|app, _: &ShowUsers, _, cx| {
            app.select_section(Section::Users, cx);
        }))
        .size_full()
        .flex()
        .flex_col()
        .child(top_bar(app, cx))
        .child(
            div().flex().flex_1().min_h_0().children(pane).child(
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
        .child(deck(app, window.viewport_size().width, cx))
}

/// The top strip of a column: a title and optional controls on the right.
pub fn header(title: impl Into<gpui::SharedString>, app: &SeekApp) -> gpui::Div {
    let theme = &app.theme;
    div()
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
