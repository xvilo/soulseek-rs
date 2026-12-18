//! Transfers: downloads or uploads grouped by user, with progress, speed,
//! state and the actions that make sense for each state.

use std::rc::Rc;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, uniform_list,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;
use slsk_core::api::{Command, Direction, Transfer, TransferId};

use super::{empty_state, header, sidebar_body};
use crate::app::SeekApp;
use crate::components::avatar::avatar;
use crate::components::button::{Variant, button, icon_button};
use crate::components::list_item::{section_label, sidebar_item};
use crate::components::progress_bar::progress_bar;
use crate::components::status_bar::tone_color;
use crate::model::format;
use crate::model::transfers::{
    Tone, can_pause, can_resume, can_retry, groups, progress, state_label, state_tone, total_speeds,
};
use crate::platform::reveal_in_finder;
use crate::theme::SeekTheme;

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
    for group in groups(&app.state.transfers, direction) {
        rows.push(Row::User {
            username: group.username,
            count: group.transfers.len(),
            bytes_per_sec: group.bytes_per_sec,
        });
        rows.extend(group.transfers.into_iter().map(Row::Transfer));
    }
    rows
}

fn direction_title(direction: Direction) -> &'static str {
    match direction {
        Direction::Download => "Downloads",
        Direction::Upload => "Uploads",
    }
}

pub fn sidebar(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let speeds = total_speeds(&app.state.transfers);
    let items = [
        (Direction::Download, IconName::Download, speeds.download),
        (Direction::Upload, IconName::Upload, speeds.upload),
    ]
    .map(|(direction, icon, speed)| {
        let count = app
            .state
            .transfers
            .values()
            .filter(|t| t.direction == direction)
            .count();
        sidebar_item(
            ("transfer-direction", direction as usize),
            app.ui.transfer_direction == direction,
            &theme,
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            app.ui.transfer_direction = direction;
            cx.notify();
        }))
        .child(Icon::new(icon).size(theme.text.large))
        .child(div().flex_1().child(direction_title(direction)))
        .child(
            div()
                .text_size(theme.text.small)
                .text_color(theme.colors.text_muted)
                .child(if speed > 0 {
                    format::speed(speed)
                } else {
                    count.to_string()
                }),
        )
    });
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Transfers", app))
        .child(
            sidebar_body("transfer-sections", app)
                .child(section_label("Queues", &theme))
                .children(items),
        )
        .into_any_element()
}

pub fn content(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let direction = app.ui.transfer_direction;
    let rows = Rc::new(rows(app, direction));
    let top = header(direction_title(direction), app)
        .child(div().flex_1())
        .child(
            button(
                "clear-finished",
                "Clear finished",
                Variant::Secondary,
                &theme,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.client.send(Command::ClearFinishedTransfers);
                cx.notify();
            })),
        );
    let body = if rows.is_empty() {
        empty_state(
            match direction {
                Direction::Download => "Nothing downloading",
                Direction::Upload => "Nobody is downloading from you",
            },
            match direction {
                Direction::Download => {
                    "Download a file or folder from search results or a user's shares and it shows up here."
                }
                Direction::Upload => {
                    "When other users download from your shares, their transfers show up here."
                }
            },
            app,
        )
    } else {
        let count = rows.len();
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
        .py(theme.unit)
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

fn row(app: &SeekApp, row: &Row, index: usize, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = &app.theme;
    let base = div()
        .id(("transfer-row", index))
        .flex()
        .items_center()
        .gap(theme.unit * 2.0)
        .h(theme.row_height * 1.5)
        .px(theme.unit * 3.0);
    match row {
        Row::User {
            username,
            count,
            bytes_per_sec,
        } => base
            .child(avatar(username, theme.row_height * 0.8))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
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
            Some(transfer) => transfer_row(base, transfer, theme, cx),
            None => base.into_any_element(),
        },
    }
}

fn transfer_row(
    base: gpui::Stateful<gpui::Div>,
    transfer: &Transfer,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let c = theme.colors;
    let id = transfer.id;
    let tone = state_tone(&transfer.state);
    let bar_color = match tone {
        Tone::Normal | Tone::Active => c.accent,
        other => tone_color(other, theme),
    };
    let done = format!(
        "{} of {}",
        format::size(transfer.bytes_done),
        format::size(transfer.file.size)
    );
    let mut actions = div().flex().flex_none().items_center().gap(px(2.0));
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
    let local_path = transfer.local_path.clone();
    actions = actions
        .child(
            icon_button(("reveal", id.0), IconName::FolderSearch, theme)
                .on_click(move |_, _, cx| reveal_in_finder(&local_path, cx)),
        )
        .child(icon_button(("remove", id.0), IconName::X, theme).on_click(
            cx.listener(move |app, _, _, _| app.client.send(Command::RemoveTransfer(id))),
        ));

    base.pl(theme.unit * 6.0)
        .hover(move |style| style.bg(c.surface_hover.opacity(0.5)))
        .child(
            Icon::new(IconName::Music)
                .size(theme.text.body)
                .text_color(c.text_muted),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(5.0))
                .child(div().truncate().child(transfer.file.file_name().to_owned()))
                .child(progress_bar(progress(transfer), bar_color, theme)),
        )
        .child(
            div()
                .w(px(150.0))
                .flex_none()
                .text_size(theme.text.small)
                .text_color(c.text_muted)
                .child(done),
        )
        .child(
            div()
                .w(px(150.0))
                .flex_none()
                .truncate()
                .text_size(theme.text.small)
                .text_color(tone_color(tone, theme))
                .child(state_label(&transfer.state)),
        )
        .child(actions)
        .into_any_element()
}
