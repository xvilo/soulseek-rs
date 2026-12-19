//! Transfers: downloads or uploads grouped by user, as a table with fixed
//! columns for progress, size, state and the actions that fit the state.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, div, px, uniform_list,
};
use gpui_kit_assets::IconName;
use slsk_core::api::{Command, Direction, Transfer, TransferId};

use super::empty_state;
use crate::app::SeekApp;
use crate::components::badge::quality_chip;
use crate::components::button::{Variant, button, icon_button};
use crate::components::deck::tone_color;
use crate::components::progress_bar::progress_bar;
use crate::model::format;
use crate::model::transfers::{
    Tone, TransferFilter, can_pause, can_resume, can_retry, groups, progress, state_label,
    state_tone,
};
use crate::platform::reveal_in_finder;
use crate::theme::SeekTheme;

/// Each column starts at its base width and takes one share of the spare
/// width up to its cap; the file name takes `FILE_SHARE` shares. Every row
/// is built the same way, so the columns line up.
const PROGRESS_WIDTH: (f32, f32) = (160.0, 260.0);
const SIZE_WIDTH: (f32, f32) = (150.0, 200.0);
const STATUS_WIDTH: (f32, f32) = (180.0, 260.0);
const FILE_SHARE: f32 = 4.0;
/// Room for the most buttons a row can have: pause, resume or retry,
/// then reveal and remove.
const ACTION_SLOTS: f32 = 3.0;

fn column((base, cap): (f32, f32)) -> gpui::Div {
    let mut column = div().w(px(base)).max_w(px(cap)).flex_shrink_0();
    column.style().flex_grow = Some(1.0);
    column
}

fn file_column() -> gpui::Div {
    let mut column = div().flex_1().min_w_0();
    column.style().flex_grow = Some(FILE_SHARE);
    column
}

fn actions_width(theme: &SeekTheme) -> Pixels {
    theme.row_height * 0.75 * ACTION_SLOTS + px(4.0)
}

#[derive(Debug, Clone)]
enum Row {
    User {
        username: String,
        count: usize,
        bytes_per_sec: u64,
    },
    Transfer(TransferId),
}

fn rows(app: &SeekApp, direction: Direction) -> Vec<Row> {
    let mut rows = Vec::new();
    for group in groups(&app.state.transfers, direction, app.ui.transfer_filter) {
        rows.push(Row::User {
            username: group.username,
            count: group.transfers.len(),
            bytes_per_sec: group.bytes_per_sec,
        });
        rows.extend(group.transfers.into_iter().map(Row::Transfer));
    }
    rows
}

/// A row of segments in one rounded box, like the macOS segmented control.
fn segmented(theme: &SeekTheme, segments: impl IntoIterator<Item = AnyElement>) -> gpui::Div {
    let c = theme.colors;
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(theme.row_height)
        .p(px(2.0))
        .rounded(theme.radius)
        .bg(c.surface)
        .border_1()
        .border_color(c.border)
        .children(segments)
}

fn segment(
    id: impl Into<gpui::ElementId>,
    title: &'static str,
    count: Option<usize>,
    selected: bool,
    theme: &SeekTheme,
) -> gpui::Stateful<gpui::Div> {
    let c = theme.colors;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(theme.unit * 1.5)
        .h_full()
        .px(theme.unit * 2.5)
        .rounded(theme.radius)
        .cursor_pointer()
        .when(selected, |segment| {
            segment
                .bg(c.surface_hover)
                .text_color(c.text)
                .font_weight(FontWeight::MEDIUM)
        })
        .when(!selected, |segment| {
            segment
                .text_color(c.text_muted)
                .hover(move |style| style.text_color(c.text))
        })
        .child(title)
        .children(count.map(|count| {
            div()
                .text_size(theme.text.small)
                .text_color(c.text_muted)
                .child(count.to_string())
        }))
}

/// Downloads and Uploads, each with its count, so the other direction's
/// activity is visible without switching.
fn direction_switch(app: &SeekApp, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = &app.theme;
    let segments = [
        (Direction::Download, "Downloads"),
        (Direction::Upload, "Uploads"),
    ]
    .map(|(direction, title)| {
        let count = app
            .state
            .transfers
            .values()
            .filter(|t| t.direction == direction)
            .count();
        segment(
            ("transfer-direction", direction as usize),
            title,
            Some(count),
            app.ui.transfer_direction == direction,
            theme,
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            app.ui.transfer_direction = direction;
            cx.notify();
        }))
        .into_any_element()
    });
    segmented(theme, segments)
}

fn state_filter(app: &SeekApp, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = &app.theme;
    let segments = TransferFilter::ALL
        .into_iter()
        .enumerate()
        .map(|(index, filter)| {
            segment(
                ("transfer-filter", index),
                filter.title(),
                None,
                app.ui.transfer_filter == filter,
                theme,
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                app.ui.transfer_filter = filter;
                cx.notify();
            }))
            .into_any_element()
        });
    segmented(theme, segments)
}

fn empty_message(direction: Direction, filter: TransferFilter) -> (&'static str, &'static str) {
    match (filter, direction) {
        (TransferFilter::All, Direction::Download) => (
            "Nothing downloading",
            "Download a file or folder from search results or a user's shares and it shows up here.",
        ),
        (TransferFilter::All, Direction::Upload) => (
            "Nobody is downloading from you",
            "When other users download from your shares, their transfers show up here.",
        ),
        _ => (
            "No transfers in this list",
            "Choose All to see every transfer.",
        ),
    }
}

pub fn content(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let direction = app.ui.transfer_direction;
    let rows = Rc::new(rows(app, direction));
    let top = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 3.0)
        .h(px(super::HEADER_HEIGHT + 8.0))
        .px(theme.unit * 3.0)
        .border_b_1()
        .border_color(theme.colors.border)
        .child(direction_switch(app, cx))
        .child(state_filter(app, cx))
        .child(div().flex_1())
        .child(
            button(
                "clear-finished",
                "Clear finished",
                Variant::Secondary,
                &theme,
            )
            .debug_selector(|| "clear-finished".into())
            .on_click(cx.listener(|app, _, _, cx| {
                app.client.send(Command::ClearFinishedTransfers);
                cx.notify();
            })),
        );
    let body = if rows.is_empty() {
        let (title, detail) = empty_message(direction, app.ui.transfer_filter);
        empty_state(title, detail, app)
    } else {
        let count = rows.len();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(column_headers(&theme))
            .child(
                uniform_list(
                    "transfers",
                    count,
                    cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|index| row(app, &rows[index], index, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .py(theme.unit),
            )
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(top)
        .child(body)
        .into_any_element()
}

fn column_headers(theme: &SeekTheme) -> impl IntoElement {
    let c = theme.colors;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 3.0)
        .h(theme.row_height * 0.85)
        .pl(theme.unit * 6.0)
        .pr(theme.unit * 3.0)
        .border_b_1()
        .border_color(c.border)
        .text_size(theme.text.small)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c.text_muted)
        .child(file_column().child("File"))
        .child(column(PROGRESS_WIDTH).child("Progress"))
        .child(column(SIZE_WIDTH).child("Size"))
        .child(column(STATUS_WIDTH).child("Status"))
        .child(div().w(actions_width(theme)).flex_none())
}

fn row(app: &SeekApp, row: &Row, index: usize, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = &app.theme;
    // A uniform list sizes its items to their content unless told to fill,
    // and gives every item the first one's height.
    let base = div()
        .id(("transfer-row", index))
        .w_full()
        .flex()
        .items_center()
        .gap(theme.unit * 3.0)
        .h(theme.row_height)
        .px(theme.unit * 3.0)
        .font_features(SeekTheme::tabular_figures());
    match row {
        Row::User {
            username,
            count,
            bytes_per_sec,
        } => base
            .when(index > 0, |row| {
                row.border_t_1()
                    .border_color(theme.colors.border.opacity(0.6))
            })
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.name_color(username))
                    .child(username.clone()),
            )
            .child(
                div()
                    .text_size(theme.text.small)
                    .text_color(theme.colors.text_muted)
                    .child(if *count == 1 {
                        "1 file".to_owned()
                    } else {
                        format!("{count} files")
                    }),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(theme.text.small)
                    .text_color(theme.colors.text_muted)
                    .child(if *bytes_per_sec > 0 {
                        format::speed(*bytes_per_sec)
                    } else {
                        String::new()
                    }),
            )
            .into_any_element(),
        Row::Transfer(id) => match app.state.transfers.get(id) {
            Some(transfer) => transfer_row(base, transfer, theme, app.remote, cx),
            None => base.into_any_element(),
        },
    }
}

fn actions(
    transfer: &Transfer,
    theme: &SeekTheme,
    remote: bool,
    cx: &mut Context<SeekApp>,
) -> gpui::Div {
    let id = transfer.id;
    let mut actions = div()
        .flex()
        .flex_none()
        .justify_end()
        .items_center()
        .gap(px(2.0))
        .w(actions_width(theme));
    if can_pause(&transfer.state) {
        actions = actions.child(
            icon_button(("pause", id.0), IconName::Pause, theme).on_click(
                cx.listener(move |app, _, _, _| app.client.send(Command::PauseTransfer(id))),
            ),
        );
    }
    if can_resume(&transfer.state) {
        actions = actions.child(
            icon_button(("resume", id.0), IconName::Play, theme).on_click(
                cx.listener(move |app, _, _, _| app.client.send(Command::ResumeTransfer(id))),
            ),
        );
    }
    if can_retry(&transfer.state) {
        actions = actions.child(
            icon_button(("retry", id.0), IconName::RotateCw, theme).on_click(
                cx.listener(move |app, _, _, _| app.client.send(Command::RetryTransfer(id))),
            ),
        );
    }
    if !remote {
        let local_path = transfer.local_path.clone();
        actions = actions.child(
            icon_button(("reveal", id.0), IconName::FolderSearch, theme)
                .on_click(move |_, _, cx| reveal_in_finder(&local_path, cx)),
        );
    }
    actions.child(
        icon_button(("remove", id.0), IconName::X, theme).on_click(
            cx.listener(move |app, _, _, _| app.client.send(Command::RemoveTransfer(id))),
        ),
    )
}

fn transfer_row(
    base: gpui::Stateful<gpui::Div>,
    transfer: &Transfer,
    theme: &SeekTheme,
    remote: bool,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let c = theme.colors;
    let id = transfer.id;
    let tone = state_tone(&transfer.state);
    let direction_color = match transfer.direction {
        Direction::Download => c.accent,
        Direction::Upload => c.upload,
    };
    let bar_color = match tone {
        Tone::Normal | Tone::Active => direction_color,
        other => tone_color(other, theme),
    };
    let fraction = progress(transfer);
    let small_muted = |width| {
        column(width)
            .text_size(theme.text.small)
            .text_color(c.text_muted)
    };

    base.pl(theme.unit * 6.0)
        .debug_selector(move || format!("transfer-row-{}", id.0))
        .hover(move |style| style.bg(c.surface_hover.opacity(0.5)))
        .child(
            file_column()
                .debug_selector(move || format!("transfer-file-{}", id.0))
                .flex()
                .items_center()
                .gap(theme.unit * 1.5)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(transfer.file.file_name().to_owned()),
                )
                .child(quality_chip(&transfer.file, theme)),
        )
        .child(
            column(PROGRESS_WIDTH)
                .debug_selector(move || format!("transfer-progress-{}", id.0))
                .flex()
                .items_center()
                .gap(theme.unit * 2.0)
                .child(
                    div()
                        .flex_1()
                        .child(progress_bar(fraction, bar_color, theme)),
                )
                .child(
                    div()
                        .w(px(36.0))
                        .flex_none()
                        .text_right()
                        .text_size(theme.text.small)
                        .text_color(c.text_muted)
                        .child(format!("{:.0}%", fraction * 100.0)),
                ),
        )
        .child(
            small_muted(SIZE_WIDTH)
                .debug_selector(move || format!("transfer-size-{}", id.0))
                .child(format::size_of(transfer.bytes_done, transfer.file.size)),
        )
        .child(
            small_muted(STATUS_WIDTH)
                .truncate()
                .text_color(tone_color(tone, theme))
                .child(state_label(&transfer.state)),
        )
        .child(
            actions(transfer, theme, remote, cx)
                .debug_selector(move || format!("transfer-actions-{}", id.0)),
        )
        .into_any_element()
}
