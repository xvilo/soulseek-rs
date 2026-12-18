//! The narrow column of section icons on the far left.

use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;
use slsk_core::api::TransferState;

use crate::app::{Section, SeekApp};
use crate::components::badge::count_badge;

pub fn section_icon(section: Section) -> IconName {
    match section {
        Section::Search => IconName::Search,
        Section::Transfers => IconName::ArrowDownUp,
        Section::Browse => IconName::FolderOpen,
        Section::Chat => IconName::MessageCircle,
        Section::Rooms => IconName::Hash,
        Section::Users => IconName::Users,
        Section::Settings => IconName::Settings,
    }
}

/// Unread chat lines for the chat sections, running transfers for Transfers.
fn badge_count(app: &SeekApp, section: Section) -> u32 {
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

pub fn rail(app: &SeekApp, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = &app.theme;
    let c = theme.colors;
    let background = c.sidebar.blend(c.border.opacity(0.5));
    let mut column = div()
        .flex()
        .flex_col()
        .items_center()
        .flex_none()
        .w(px(72.0))
        .h_full()
        .bg(background)
        // Leaves room for the macOS traffic lights over the transparent titlebar.
        .pt(px(44.0))
        .gap(px(8.0));

    for section in Section::ALL {
        let active = app.ui.section == section;
        let count = badge_count(app, section);
        if section == Section::Settings {
            column = column.child(div().flex_1()).child(
                div()
                    .w(px(32.0))
                    .h(px(2.0))
                    .rounded_full()
                    .bg(c.surface_hover),
            );
        }
        let tile = div()
            .id(("rail", section as usize))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(44.0))
            .rounded(if active { px(14.0) } else { px(22.0) })
            .bg(if active { c.accent } else { c.surface })
            .text_color(if active { c.accent_text } else { c.text_muted })
            .cursor_pointer()
            .hover(move |style| {
                if active {
                    style
                } else {
                    style
                        .bg(c.accent)
                        .text_color(c.accent_text)
                        .rounded(px(14.0))
                }
            })
            .on_click(cx.listener(move |app, _, _, cx| app.select_section(section, cx)))
            .child(Icon::new(section_icon(section)).size(px(20.0)))
            .children((count > 0).then(|| {
                div()
                    .absolute()
                    .bottom(px(-3.0))
                    .right(px(-3.0))
                    .border_2()
                    .border_color(background)
                    .rounded_full()
                    .child(count_badge(count, theme))
            }));
        let indicator = div()
            .absolute()
            .left(px(0.0))
            .w(px(4.0))
            .h(if active { px(36.0) } else { px(0.0) })
            .rounded_r(px(4.0))
            .bg(c.text);
        column = column.child(
            div()
                .relative()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .child(indicator)
                .child(tile),
        );
    }
    column.child(div().h(px(12.0)))
}

#[cfg(test)]
mod tests {
    use gpui::AssetSource;
    use gpui_kit_assets::AllAssets;

    use super::*;

    #[test]
    fn every_section_icon_is_bundled() {
        for section in Section::ALL {
            let path = section_icon(section).path();
            let svg = AllAssets.load(&path).unwrap();
            assert!(svg.is_some_and(|bytes| !bytes.is_empty()), "{path}");
        }
    }
}
