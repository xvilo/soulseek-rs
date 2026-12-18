//! Search: open searches in the sidebar; the query bar, filters and the
//! grouped results table in the content pane.

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px, uniform_list,
};
use gpui_component::Icon;
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName;
use slsk_core::api::{SearchId, SearchResult};

use super::{empty_state, header, sidebar_body};
use crate::app::{MenuAction, SeekApp};
use crate::components::avatar::avatar;
use crate::components::badge::dot;
use crate::components::button::{Variant, button, icon_button};
use crate::components::list_item::{section_label, sidebar_item};
use crate::components::text_field::text_field;
use crate::model::format;
use crate::model::search::{ResultRow, Sort, SortKey};
use crate::theme::SeekTheme;

const COLUMNS: [(SortKey, &str, f32); 6] = [
    (SortKey::Size, "Size", 80.0),
    (SortKey::Quality, "Quality", 150.0),
    (SortKey::User, "User", 130.0),
    (SortKey::FreeSlot, "Slot", 50.0),
    (SortKey::Queue, "Queue", 60.0),
    (SortKey::Speed, "Speed", 90.0),
];
const ACTIONS_WIDTH: f32 = 40.0;

pub fn sidebar(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let tabs = app.state.searches.iter().map(|tab| {
        let id = tab.id;
        let selected = app.ui.active_search == Some(id);
        sidebar_item(("search-tab", id.0 as usize), selected, &theme)
            .group("search-tab")
            .on_click(cx.listener(move |app, _, window, cx| app.select_search(id, window, cx)))
            .child(Icon::new(IconName::Search).size(theme.text.body))
            .child(div().flex_1().truncate().child(tab.query.clone()))
            .child(
                div()
                    .text_size(theme.text.small)
                    .text_color(theme.colors.text_muted)
                    .child(tab.results.len().to_string()),
            )
            .child(
                icon_button(("close-search", id.0 as usize), IconName::X, &theme)
                    .size(theme.row_height * 0.6)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.close_search(id, cx);
                    })),
            )
    });
    let empty = app.state.searches.is_empty().then(|| {
        div()
            .p(theme.unit * 1.5)
            .text_size(theme.text.small)
            .text_color(theme.colors.text_muted)
            .child("Searches you run appear here as tabs.")
    });
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Search", app))
        .child(
            sidebar_body("search-tabs", app)
                .child(section_label("Searches", &theme))
                .children(tabs)
                .children(empty),
        )
        .into_any_element()
}

pub fn content(app: &mut SeekApp, _window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let filters_on = app.ui.show_filters;
    let query_bar = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 2.0)
        .h(px(super::HEADER_HEIGHT))
        .px(theme.unit * 3.0)
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .flex_1()
                .child(text_field(&app.inputs.search_query, &theme)),
        )
        .child(
            button("run-search", "Search", Variant::Primary, &theme)
                .on_click(cx.listener(|app, _, window, cx| app.start_search(window, cx))),
        )
        .child(
            button(
                "toggle-filters",
                "Filters",
                if filters_on {
                    Variant::Secondary
                } else {
                    Variant::Ghost
                },
                &theme,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.ui.show_filters = !app.ui.show_filters;
                cx.notify();
            })),
        );

    let Some(id) = app.ui.active_search else {
        return div()
            .flex()
            .flex_col()
            .size_full()
            .child(query_bar)
            .child(empty_state(
                "Find music on Soulseek",
                "Type what you're looking for and press Enter. Results arrive as other users answer, grouped by user and folder.",
                app,
            ))
            .into_any_element();
    };

    let view = app.ui.search_views.entry(id).or_default().clone();
    let result_count = app
        .state
        .searches
        .iter()
        .find(|tab| tab.id == id)
        .map_or(0, |tab| tab.results.len());
    let shown_files = view
        .rows
        .iter()
        .filter(|row| matches!(row, ResultRow::File(_)))
        .count();

    let filter_bar = if filters_on {
        Some(filter_bar(app, id, view.filters.free_slot_only, cx))
    } else {
        None
    };
    let summary = div()
        .px(theme.unit * 3.0)
        .py(theme.unit)
        .text_size(theme.text.small)
        .text_color(c.text_muted)
        .child(if shown_files == result_count {
            format!("{result_count} files")
        } else {
            format!("{shown_files} of {result_count} files match the filters")
        });

    let body = if view.rows.is_empty() {
        empty_state(
            if result_count == 0 {
                "Waiting for results"
            } else {
                "Nothing matches the filters"
            },
            if result_count == 0 {
                "Other users answer within a few seconds. Results keep arriving for a while."
            } else {
                "Loosen a filter to see more files."
            },
            app,
        )
    } else {
        uniform_list(
            "search-results",
            view.rows.len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _window, cx| {
                range
                    .map(|index| result_row(app, id, index, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .size_full()
        .child(query_bar)
        .children(filter_bar)
        .child(column_headers(view.sort, id, &theme, cx))
        .child(summary)
        .child(body)
        .into_any_element()
}

fn filter_bar(
    app: &SeekApp,
    id: SearchId,
    free_slot_only: bool,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let theme = &app.theme;
    let labelled = |label: &str, input| {
        div()
            .flex()
            .items_center()
            .gap(theme.unit)
            .child(
                div()
                    .text_size(theme.text.small)
                    .text_color(theme.colors.text_muted)
                    .child(label.to_owned()),
            )
            .child(div().w(px(90.0)).child(text_field(input, theme)))
    };
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap(theme.gap)
        .px(theme.unit * 3.0)
        .py(theme.unit * 1.5)
        .bg(theme.colors.sidebar)
        .border_b_1()
        .border_color(theme.colors.border)
        .child(labelled("Bitrate ≥", &app.inputs.filter_min_bitrate))
        .child(labelled("Size ≥", &app.inputs.filter_min_size))
        .child(labelled("Size ≤", &app.inputs.filter_max_size))
        .child(labelled("Types", &app.inputs.filter_extensions))
        .child(
            Switch::new("free-slot-only")
                .checked(free_slot_only)
                .label("Free slot only")
                .on_click(cx.listener(move |app, checked: &bool, _, cx| {
                    let view = app.ui.search_views.entry(id).or_default();
                    view.filters.free_slot_only = *checked;
                    app.refresh_search_rows(id);
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn column_headers(
    sort: Sort,
    id: SearchId,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let c = theme.colors;
    let header_cell = |key: SortKey, label: &str| {
        let arrow = if sort.key == key {
            if sort.descending { " ↓" } else { " ↑" }
        } else {
            ""
        };
        div()
            .id(("sort", key as usize))
            .cursor_pointer()
            .truncate()
            .text_color(if sort.key == key {
                c.text
            } else {
                c.text_muted
            })
            .hover(move |style| style.text_color(c.text))
            .on_click(cx.listener(move |app, _, _, cx| {
                let view = app.ui.search_views.entry(id).or_default();
                view.sort = if view.sort.key == key {
                    Sort {
                        key,
                        descending: !view.sort.descending,
                    }
                } else {
                    Sort {
                        key,
                        descending: matches!(
                            key,
                            SortKey::Size | SortKey::Quality | SortKey::Speed | SortKey::FreeSlot
                        ),
                    }
                };
                app.refresh_search_rows(id);
                cx.notify();
            }))
            .child(format!("{label}{arrow}"))
    };
    let mut row = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 2.0)
        .h(theme.row_height * 0.85)
        .px(theme.unit * 3.0)
        .border_b_1()
        .border_color(c.border)
        .text_size(theme.text.small)
        .font_weight(FontWeight::SEMIBOLD)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(header_cell(SortKey::File, "File")),
        );
    for (key, label, width) in COLUMNS {
        row = row.child(
            div()
                .w(px(width))
                .flex_none()
                .child(header_cell(key, label)),
        );
    }
    row.child(div().w(px(ACTIONS_WIDTH))).into_any_element()
}

fn result_row(
    app: &mut SeekApp,
    id: SearchId,
    index: usize,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let theme = app.theme.clone();
    let Some(row) = app
        .ui
        .search_views
        .get(&id)
        .and_then(|view| view.rows.get(index))
        .cloned()
    else {
        return div().into_any_element();
    };
    let Some(tab) = app.state.searches.iter().find(|tab| tab.id == id) else {
        return div().into_any_element();
    };
    match row {
        ResultRow::User {
            username,
            file_count,
            slot_free,
            avg_speed,
            queue_length,
        } => user_row(
            &username,
            file_count,
            slot_free,
            avg_speed,
            queue_length,
            index,
            &theme,
            cx,
        ),
        ResultRow::Folder {
            username,
            folder,
            file_count,
        } => folder_row(&username, &folder, file_count, index, &theme, cx),
        ResultRow::File(result_index) => {
            let result = tab.results[result_index].clone();
            file_row(&result, index, &theme, cx)
        }
    }
}

fn base_row(index: usize, theme: &SeekTheme) -> gpui::Stateful<gpui::Div> {
    let c = theme.colors;
    div()
        .id(("result", index))
        .flex()
        .items_center()
        .gap(theme.unit * 2.0)
        .h(theme.row_height)
        .px(theme.unit * 3.0)
        .hover(move |style| style.bg(c.surface_hover.opacity(0.6)))
}

fn on_right_click(
    actions: Vec<MenuAction>,
    cx: &mut Context<SeekApp>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |app, event: &MouseDownEvent, _, cx| {
        app.open_context_menu(event.position, actions.clone(), cx);
    })
}

fn user_actions(username: &str) -> Vec<MenuAction> {
    vec![
        MenuAction::BrowseUser(username.to_owned()),
        MenuAction::MessageUser(username.to_owned()),
        MenuAction::AddBuddy(username.to_owned()),
        MenuAction::IgnoreUser(username.to_owned()),
    ]
}

#[allow(
    clippy::too_many_arguments,
    reason = "one argument per column of the row"
)]
fn user_row(
    username: &str,
    file_count: usize,
    slot_free: bool,
    avg_speed: u32,
    queue_length: u32,
    index: usize,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let c = theme.colors;
    let browse_name = username.to_owned();
    let message_name = username.to_owned();
    base_row(index, theme)
        .mt(theme.unit)
        .bg(c.surface.opacity(0.5))
        .rounded(theme.radius)
        .mx(theme.unit * 1.5)
        .on_mouse_down(
            MouseButton::Right,
            on_right_click(user_actions(username), cx),
        )
        .child(avatar(username, theme.row_height * 0.7))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(username.to_owned()),
        )
        .child(
            div()
                .text_size(theme.text.small)
                .text_color(c.text_muted)
                .child(format!("{file_count} files")),
        )
        .child(div().flex_1())
        .child(dot(if slot_free { c.success } else { c.warning }, px(8.0)))
        .child(
            div()
                .text_size(theme.text.small)
                .text_color(c.text_muted)
                .child(format!(
                    "{} · queue {queue_length}",
                    format::speed(u64::from(avg_speed))
                )),
        )
        .child(
            icon_button(("browse-user", index), IconName::FolderOpen, theme)
                .on_click(cx.listener(move |app, _, _, cx| app.browse_user(&browse_name, cx))),
        )
        .child(
            icon_button(("message-user", index), IconName::MessageCircle, theme)
                .on_click(cx.listener(move |app, _, _, cx| app.open_chat(&message_name, cx))),
        )
        .into_any_element()
}

fn folder_row(
    username: &str,
    folder: &str,
    file_count: usize,
    index: usize,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let c = theme.colors;
    let download = MenuAction::DownloadFolder {
        username: username.to_owned(),
        folder: folder.to_owned(),
    };
    let mut actions = vec![download.clone()];
    actions.extend(user_actions(username));
    base_row(index, theme)
        .pl(theme.unit * 6.0)
        .on_mouse_down(MouseButton::Right, on_right_click(actions, cx))
        .child(
            Icon::new(IconName::Folder)
                .size(theme.text.body)
                .text_color(c.text_muted),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c.text_muted)
                .child(folder.to_owned()),
        )
        .child(
            div()
                .text_size(theme.text.small)
                .text_color(c.text_muted)
                .child(format!("{file_count} files")),
        )
        .child(
            button(
                ("download-folder", index),
                "Download folder",
                Variant::Ghost,
                theme,
            )
            .text_size(theme.text.small)
            .on_click(cx.listener(move |app, _, _, cx| app.run_menu_action(download.clone(), cx))),
        )
        .into_any_element()
}

fn file_row(
    result: &SearchResult,
    index: usize,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let c = theme.colors;
    let download = MenuAction::DownloadFile {
        username: result.username.clone(),
        file: result.file.clone(),
    };
    let mut actions = vec![
        download.clone(),
        MenuAction::DownloadFolder {
            username: result.username.clone(),
            folder: result.file.folder().to_owned(),
        },
    ];
    actions.extend(user_actions(&result.username));
    let cell = |width: f32, text: String| {
        div()
            .w(px(width))
            .flex_none()
            .truncate()
            .text_size(theme.text.small)
            .text_color(c.text_muted)
            .child(text)
    };
    base_row(index, theme)
        .pl(theme.unit * 9.0)
        .on_mouse_down(MouseButton::Right, on_right_click(actions, cx))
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
                .child(result.file.file_name().to_owned()),
        )
        .child(cell(COLUMNS[0].2, format::size(result.file.size)))
        .child(cell(COLUMNS[1].2, format::quality(&result.file.attributes)))
        .child(cell(COLUMNS[2].2, result.username.clone()))
        .child(div().w(px(COLUMNS[3].2)).flex_none().child(dot(
            if result.slot_free {
                c.success
            } else {
                c.warning
            },
            px(8.0),
        )))
        .child(cell(COLUMNS[4].2, result.queue_length.to_string()))
        .child(cell(
            COLUMNS[5].2,
            format::speed(u64::from(result.avg_speed)),
        ))
        .child(div().w(px(ACTIONS_WIDTH)).flex_none().child(
            icon_button(("download-file", index), IconName::Download, theme).on_click(
                cx.listener(move |app, _, _, cx| app.run_menu_action(download.clone(), cx)),
            ),
        ))
        .into_any_element()
}
