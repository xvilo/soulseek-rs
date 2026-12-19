//! The strip across the top: the name, a tab per section, the search field
//! that works from every section, and Settings. It is also where the window
//! is dragged from.

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, WindowControlArea, div, px,
};
use gpui_component::Icon;
use gpui_component::input::Input;
use gpui_kit_assets::IconName;
use slsk_core::api::TransferState;

use crate::app::{Section, SeekApp};
use crate::components::button::icon_button;

pub const HEIGHT: f32 = 44.0;

/// The macOS traffic lights sit over the left end of the transparent
/// titlebar; elsewhere the window has its own frame.
const LEADING_SPACE: f32 = if cfg!(target_os = "macos") {
    80.0
} else {
    14.0
};

/// Unread lines for the chat sections, running transfers for Transfers.
pub fn count(app: &SeekApp, section: Section) -> u32 {
    match section {
        Section::Chat => app
            .state
            .private_chats
            .values()
            .map(|chat| chat.unread)
            .sum(),
        Section::Rooms => app.state.rooms.values().map(|room| room.unread).sum(),
        Section::Transfers => {
            let running = app
                .state
                .transfers
                .values()
                .filter(|t| matches!(t.state, TransferState::InProgress { .. }))
                .count();
            u32::try_from(running).unwrap_or(u32::MAX)
        }
        _ => 0,
    }
}

pub fn top_bar(app: &SeekApp, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = &app.theme;
    let c = theme.colors;
    let mut tabs = div()
        .flex()
        .flex_none()
        .items_center()
        .h_full()
        .gap(theme.unit * 4.0);
    for section in Section::ALL {
        if section == Section::Settings {
            continue;
        }
        // Search, Transfers and Browse are the daily work; a hairline sets
        // the social sections apart. Its negative margins cancel one gap and
        // centre it, so the spacing stays what it is between the other tabs.
        if section == Section::Chat {
            tabs = tabs.child(
                div()
                    .flex_none()
                    .w(px(1.0))
                    .h(theme.text.large)
                    .mx(-(theme.unit * 2.0))
                    .bg(c.border),
            );
        }
        tabs = tabs.child(tab(app, section, cx));
    }

    let settings_active = app.ui.section == Section::Settings;
    let settings = icon_button("settings-button", IconName::Settings, theme)
        .flex_none()
        .debug_selector(|| "section-tab-Settings".into())
        .when(settings_active, |button| button.text_color(c.accent))
        .on_click(cx.listener(|app, _, _, cx| app.select_section(Section::Settings, cx)));

    div()
        .debug_selector(|| "top-bar".into())
        .window_control_area(WindowControlArea::Drag)
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 4.0)
        .h(px(HEIGHT))
        .pl(px(LEADING_SPACE))
        .pr(theme.unit * 2.0)
        .bg(c.chrome)
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .flex_none()
                .text_size(theme.text.large)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.accent)
                .child("seek"),
        )
        .child(tabs)
        .child(div().flex_1().min_w(px(0.0)))
        .child(
            div()
                .debug_selector(|| "top-search".into())
                // Gives way first when the window narrows; the tabs don't.
                .w(px(300.0))
                .min_w(px(140.0))
                .flex_shrink(1.0)
                .text_size(theme.text.body)
                .child(
                    Input::new(&app.inputs.search_query)
                        .prefix(
                            Icon::new(IconName::Search)
                                .size(theme.text.body)
                                .text_color(c.text_muted),
                        )
                        .suffix(
                            div()
                                .text_size(theme.text.small)
                                .text_color(c.text_muted)
                                .child(if cfg!(target_os = "macos") {
                                    "⌘K"
                                } else {
                                    "Ctrl K"
                                }),
                        )
                        .bg(c.surface),
                ),
        )
        .child(settings)
}

fn tab(app: &SeekApp, section: Section, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = &app.theme;
    let c = theme.colors;
    let active = app.ui.section == section;
    let count = count(app, section);
    div()
        .id(("section-tab", section as usize))
        .debug_selector(move || format!("section-tab-{section:?}"))
        .flex()
        .items_center()
        .gap(theme.unit)
        .h_full()
        .border_b_2()
        .border_color(if active {
            c.accent
        } else {
            gpui::transparent_black()
        })
        .text_color(if active { c.text } else { c.text_muted })
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .cursor_pointer()
        .hover(move |style| style.text_color(c.text))
        .on_click(cx.listener(move |app, _, _, cx| app.select_section(section, cx)))
        .child(section.title())
        .children((count > 0).then(|| {
            div()
                .text_size(theme.text.small)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.accent)
                .child(count.to_string())
        }))
}
