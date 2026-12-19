//! Browse: users whose shares were opened in the sidebar; a folder tree and
//! the selected folder's files in the content pane.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;
use slsk_core::api::RemoteFile;
use slsk_core::state::BrowseState;
use slsk_proto::types::SharedFolder;

use super::{empty_state, header, sidebar_body};
use crate::app::{MenuAction, SeekApp};
use crate::components::badge::quality_chip;
use crate::components::button::{Variant, button, icon_button};
use crate::components::list_item::{section_label, sidebar_item};
use crate::components::text_field::text_field;
use crate::model::browse::{all_paths, folder_rows};
use crate::model::format;

pub fn sidebar(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let users = app
        .state
        .browses
        .iter()
        .enumerate()
        .map(|(index, (username, browse))| {
            let selected = app.ui.browse_user.as_ref() == Some(username);
            let note = match browse {
                BrowseState::Loading => "loading".to_owned(),
                BrowseState::Loaded(folders) => format!("{} folders", folders.len()),
                BrowseState::Failed(_) => "failed".to_owned(),
            };
            let name = username.clone();
            sidebar_item(("browse-user", index), selected, &theme)
                .on_click(cx.listener(move |app, _, _, cx| app.browse_user(&name, cx)))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_color(theme.name_color(username))
                        .child(username.clone()),
                )
                .child(div().text_size(theme.text.small).child(note))
        });
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Browse", app))
        .child(
            div()
                .px(theme.unit * 1.5)
                .pt(theme.unit * 2.0)
                .child(text_field(&app.inputs.browse_user, &theme)),
        )
        .child(
            sidebar_body("browse-users", app)
                .when(!app.state.browses.is_empty(), |list| {
                    list.child(
                        section_label("Shares", &theme)
                            .debug_selector(|| "browse-shares-heading".into()),
                    )
                })
                .children(users),
        )
        .into_any_element()
}

pub fn content(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let Some(username) = app.ui.browse_user.clone() else {
        return empty_state(
            "Browse someone's shares",
            "Type a username in the sidebar, or choose Browse files on a search result.",
            app,
        );
    };
    let theme = app.theme.clone();
    let folders = match app.state.browses.get(&username) {
        Some(BrowseState::Loaded(folders)) => folders,
        Some(BrowseState::Failed(reason)) => {
            return empty_state("Couldn't open these shares", reason, app);
        }
        _ => {
            return empty_state(
                "Asking for the file list…",
                "Large shares can take a while to arrive.",
                app,
            );
        }
    };
    let expand_user = username.clone();
    let top = header(format!("{username}'s files"), app)
        .child(div().flex_1())
        .child(
            button("expand-all", "Expand all", Variant::Ghost, &theme).on_click(cx.listener(
                move |app, _, _, cx| {
                    if let Some(BrowseState::Loaded(folders)) = app.state.browses.get(&expand_user)
                    {
                        app.ui.browse_expanded = all_paths(folders);
                    }
                    cx.notify();
                },
            )),
        )
        .child(
            button("message-owner", "Message", Variant::Secondary, &theme).on_click(cx.listener({
                let username = username.clone();
                move |app, _, _, cx| app.open_chat(&username, cx)
            })),
        );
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
                .child(folder_tree(app, folders, cx))
                .child(file_list(app, &username, folders, cx)),
        )
        .into_any_element()
}

fn folder_tree(app: &SeekApp, folders: &[SharedFolder], cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = &app.theme;
    let c = theme.colors;
    let rows = folder_rows(folders, &app.ui.browse_expanded)
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let selected = app.ui.browse_folder.as_ref() == Some(&row.path);
            let path = row.path.clone();
            let chevron = if row.has_children {
                Icon::new(if row.expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(theme.text.body)
                .into_any_element()
            } else {
                div().w(theme.text.body).into_any_element()
            };
            let item = div()
                .id(("folder", index))
                .flex()
                .flex_none()
                .items_center()
                .gap(theme.unit)
                .h(theme.row_height)
                .pl(theme.unit * 1.5 + px(14.0) * f32::from(row.depth))
                .pr(theme.unit * 1.5)
                .rounded(theme.radius)
                .cursor_pointer()
                .text_color(if selected { c.text } else { c.text_muted })
                .hover(move |style| style.bg(c.surface_hover).text_color(c.text))
                .on_click(cx.listener(move |app, _, _, cx| {
                    if !app.ui.browse_expanded.remove(&path) {
                        app.ui.browse_expanded.insert(path.clone());
                    }
                    app.ui.browse_folder = Some(path.clone());
                    cx.notify();
                }))
                .child(chevron)
                .child(
                    Icon::new(if row.expanded {
                        IconName::FolderOpen
                    } else {
                        IconName::Folder
                    })
                    .size(theme.text.body),
                )
                .child(div().truncate().child(row.name));
            if selected {
                item.bg(c.selected_row)
                    .border_l(px(3.0))
                    .border_color(c.accent)
            } else {
                item
            }
        });
    div()
        .id("folder-tree")
        .flex()
        .flex_col()
        .flex_none()
        .w(px(300.0))
        .h_full()
        .overflow_y_scroll()
        .p(theme.unit * 1.5)
        .border_r_1()
        .border_color(c.border)
        .children(rows)
        .into_any_element()
}

fn file_list(
    app: &SeekApp,
    username: &str,
    folders: &[SharedFolder],
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let theme = &app.theme;
    let c = theme.colors;
    let Some(path) = app.ui.browse_folder.clone() else {
        return empty_state("Pick a folder", "Its files show up here.", app);
    };
    let files: Vec<RemoteFile> = folders
        .iter()
        .find(|folder| folder.path == path)
        .map_or_default(|folder| {
            folder
                .files
                .iter()
                .map(|entry| RemoteFile {
                    path: format!("{}\\{}", folder.path, entry.name),
                    size: entry.size,
                    attributes: entry.attributes.clone(),
                })
                .collect()
        });
    let folder_download = MenuAction::DownloadFolder {
        username: username.to_owned(),
        folder: path.clone(),
    };
    let toolbar = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 2.0)
        .px(theme.unit * 3.0)
        .py(theme.unit * 1.5)
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .flex_1()
                .truncate()
                .text_color(c.text_muted)
                .child(path.clone()),
        )
        .child(
            button(
                "download-browsed-folder",
                "Download folder",
                Variant::Primary,
                theme,
            )
            .on_click(
                cx.listener(move |app, _, _, cx| app.run_menu_action(folder_download.clone(), cx)),
            ),
        );
    let rows = files.into_iter().enumerate().map(|(index, file)| {
        let download = MenuAction::DownloadFile {
            username: username.to_owned(),
            file: file.clone(),
        };
        let menu = vec![download.clone()];
        div()
            .id(("browse-file", index))
            .flex()
            .flex_none()
            .items_center()
            .gap(theme.unit * 2.0)
            .h(theme.row_height)
            .px(theme.unit * 3.0)
            .hover(move |style| style.bg(c.surface_hover.opacity(0.6)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                    app.open_context_menu(event.position, menu.clone(), cx);
                }),
            )
            .child(
                Icon::new(IconName::Music)
                    .size(theme.text.body)
                    .text_color(c.text_muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(file.file_name().to_owned()),
            )
            .child(
                div()
                    .w(px(130.0))
                    .flex_none()
                    .child(quality_chip(&file, theme)),
            )
            .child(
                div()
                    .w(px(56.0))
                    .flex_none()
                    .text_size(theme.text.small)
                    .text_color(c.text_muted)
                    .child(
                        file.attributes
                            .duration_secs
                            .map_or_default(format::duration),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("browse-size-{index}"))
                    .w(px(80.0))
                    .flex_none()
                    .text_size(theme.text.small)
                    .text_color(c.text_muted)
                    .child(format::size(file.size)),
            )
            .child(
                icon_button(("download-browsed", index), IconName::Download, theme).on_click(
                    cx.listener(move |app, _, _, cx| app.run_menu_action(download.clone(), cx)),
                ),
            )
    });
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(toolbar)
        .child(
            div()
                .id("browse-files")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .py(theme.unit)
                .children(rows),
        )
        .into_any_element()
}
