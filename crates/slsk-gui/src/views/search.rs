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

use super::empty_state;
use crate::app::{MenuAction, SeekApp};
use crate::components::badge::{dot, quality_chip};
use crate::components::button::{Variant, button, icon_button};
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

/// Room for two row buttons: browse and message on a user's row.
fn actions_width(theme: &SeekTheme) -> gpui::Pixels {
    theme.row_height * 0.75 * 2.0 + px(4.0)
}

/// The open searches as tabs, each with its live result count, and the
/// filter toggle at the right end.
fn tabs_row(app: &SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = &app.theme;
    let c = theme.colors;
    let tabs = app.state.searches.iter().map(|tab| {
        let id = tab.id;
        let selected = app.ui.active_search == Some(id);
        div()
            .id(("search-tab", id.0 as usize))
            .flex()
            .items_center()
            .gap(theme.unit * 1.5)
            .h_full()
            .px(theme.unit * 1.5)
            .border_b_2()
            .border_color(if selected {
                c.accent
            } else {
                gpui::transparent_black()
            })
            .text_color(if selected { c.text } else { c.text_muted })
            .cursor_pointer()
            .hover(move |style| style.text_color(c.text))
            .on_click(cx.listener(move |app, _, window, cx| app.select_search(id, window, cx)))
            .child(div().max_w(px(220.0)).truncate().child(tab.query.clone()))
            .child(
                div()
                    .text_size(theme.text.small)
                    .text_color(c.text_muted)
                    .font_features(SeekTheme::tabular_figures())
                    .child(tab.results.len().to_string()),
            )
            .child(
                icon_button(("close-search", id.0 as usize), IconName::X, theme)
                    .size(theme.row_height * 0.55)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.close_search(id, cx);
                    })),
            )
    });
    let filters_on = app.ui.show_filters;
    div()
        .debug_selector(|| "search-tabs".into())
        .id("search-tabs")
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit)
        .h(px(super::HEADER_HEIGHT))
        .px(theme.unit * 2.0)
        .border_b_1()
        .border_color(c.border)
        .overflow_x_scroll()
        .children(tabs)
        .child(div().flex_1())
        .child(
            button(
                "toggle-filters",
                "Filters",
                if filters_on {
                    Variant::Secondary
                } else {
                    Variant::Ghost
                },
                theme,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.ui.show_filters = !app.ui.show_filters;
                cx.notify();
            })),
        )
        .into_any_element()
}

pub fn content(app: &mut SeekApp, _window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let filters_on = app.ui.show_filters;
    let Some(id) = app.ui.active_search else {
        return div()
            .flex()
            .flex_col()
            .size_full()
            .child(empty_state(
                "Find music on Soulseek",
                "Type in the search field at the top and press Enter. Results arrive as other users answer, grouped by user and folder.",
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
        .child(tabs_row(app, cx))
        .children(filter_bar)
        .child(summary)
        .child(column_headers(view.sort, id, &theme, cx))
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
        .bg(theme.colors.chrome)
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
                .debug_selector(move || format!("search-header-{label}"))
                .w(px(width))
                .flex_none()
                .child(header_cell(key, label)),
        );
    }
    row.child(div().w(actions_width(theme)).flex_none())
        .into_any_element()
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
    // A uniform list sizes its items to their content unless told to fill.
    div()
        .id(("result", index))
        .w_full()
        .font_family(theme.table_font.clone())
        .font_features(SeekTheme::tabular_figures())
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
        .bg(c.surface.opacity(0.5))
        .border_t_1()
        .border_color(c.border)
        .on_mouse_down(
            MouseButton::Right,
            on_right_click(user_actions(username), cx),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(theme.unit * 2.0)
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.name_color(username))
                        .child(username.to_owned()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(theme.text.small)
                        .text_color(c.text_muted)
                        .child(format!("{file_count} files")),
                ),
        )
        .child(column(COLUMNS[0].2))
        .child(column(COLUMNS[1].2))
        .child(column(COLUMNS[2].2))
        .child(column(COLUMNS[3].2).child(slot_dot(slot_free, theme)))
        .child(muted_cell(COLUMNS[4].2, queue_length.to_string(), theme))
        .child(
            muted_cell(COLUMNS[5].2, format::speed(u64::from(avg_speed)), theme)
                .debug_selector(move || format!("result-speed-{index}")),
        )
        .child(
            column_of(actions_width(theme))
                .flex()
                .justify_end()
                .gap(px(4.0))
                .child(
                    icon_button(("browse-user", index), IconName::FolderOpen, theme).on_click(
                        cx.listener(move |app, _, _, cx| app.browse_user(&browse_name, cx)),
                    ),
                )
                .child(
                    icon_button(("message-user", index), IconName::MessageCircle, theme).on_click(
                        cx.listener(move |app, _, _, cx| app.open_chat(&message_name, cx)),
                    ),
                ),
        )
        .into_any_element()
}

fn column_of(width: gpui::Pixels) -> gpui::Div {
    div().w(width).flex_none()
}

fn column(width: f32) -> gpui::Div {
    column_of(px(width))
}

fn muted_cell(width: f32, text: String, theme: &SeekTheme) -> gpui::Div {
    column(width)
        .truncate()
        .text_size(theme.text.small)
        .text_color(theme.colors.text_muted)
        .child(text)
}

fn slot_dot(slot_free: bool, theme: &SeekTheme) -> impl IntoElement {
    let c = theme.colors;
    dot(if slot_free { c.success } else { c.warning }, px(8.0))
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
    let name = result.username.clone();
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
        .child(
            muted_cell(COLUMNS[0].2, format::size(result.file.size), theme)
                .debug_selector(move || format!("result-size-{index}")),
        )
        .child(column(COLUMNS[1].2).child(quality_chip(&result.file, theme)))
        .child(muted_cell(COLUMNS[2].2, name.clone(), theme).text_color(theme.name_color(&name)))
        .child(column(COLUMNS[3].2).child(slot_dot(result.slot_free, theme)))
        .child(muted_cell(
            COLUMNS[4].2,
            result.queue_length.to_string(),
            theme,
        ))
        .child(muted_cell(
            COLUMNS[5].2,
            format::speed(u64::from(result.avg_speed)),
            theme,
        ))
        .child(column_of(actions_width(theme)).flex().justify_end().child(
            icon_button(("download-file", index), IconName::Download, theme).on_click(
                cx.listener(move |app, _, _, cx| app.run_menu_action(download.clone(), cx)),
            ),
        ))
        .into_any_element()
}
