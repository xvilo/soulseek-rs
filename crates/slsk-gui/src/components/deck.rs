//! The deck along the bottom: who you are and whether peers can reach you,
//! live speeds with their trace over the last minute, and the transfer
//! that is moving fastest. Clicking the transfer side opens Transfers.

use gpui::prelude::FluentBuilder;
use gpui::{
    Bounds, Context, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder, Pixels,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, px, relative,
};
use slsk_core::api::{Direction, NoticeLevel};
use slsk_core::throughput::Speeds;

use crate::app::{Section, SeekApp};
use crate::components::badge::dot;
use crate::model::format;
use crate::model::status::{connection_label, connection_tone, port_label};
use crate::model::transfers::{Tone, leading_transfer, progress, sparkline};
use crate::theme::SeekTheme;

pub const HEIGHT: f32 = 32.0;
/// One sample a second, the last minute.
const TRACE_SAMPLES: usize = 60;
const TRACE_HEIGHT: f32 = 14.0;
const TRACE_WIDTH: f32 = 140.0;
const NARROW_TRACE_WIDTH: f32 = 96.0;
const LINE_WIDTH: f32 = 1.5;
/// Below this window width the deck leaves out the share count and draws
/// narrower traces, so the speeds and the transfer keep their room.
const WIDE: f32 = 1100.0;

pub fn tone_color(tone: Tone, theme: &SeekTheme) -> Hsla {
    let c = theme.colors;
    match tone {
        Tone::Normal => c.text_muted,
        Tone::Active => c.accent,
        Tone::Success => c.success,
        Tone::Warning => c.warning,
        Tone::Danger => c.danger,
    }
}

pub fn deck(app: &SeekApp, width: Pixels, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let wide = width >= px(WIDE);
    let theme = &app.theme;
    let c = theme.colors;
    let state = &app.state;
    let speeds = Speeds::of(&state.transfers);
    let downloads = app.throughput.downloads();
    let uploads = app.throughput.uploads();
    let shares = match state.shared {
        Some((_, files)) => format!("{files} files shared"),
        None => "Shares not scanned".to_owned(),
    };
    let latest_problem = state
        .notices
        .iter()
        .enumerate()
        .rev()
        .find(|(index, notice)| {
            *index >= app.ui.dismissed_notices && notice.level != NoticeLevel::Info
        })
        .map(|(_, notice)| notice.text.clone());

    // The left side gives way when space runs out; the speeds and the
    // transfer on the right keep their size.
    let status = div()
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .items_center()
        .gap(theme.unit * 4.0)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(dot(
                    tone_color(connection_tone(&state.connection), theme),
                    px(8.0),
                ))
                .child(
                    div()
                        .text_color(c.text)
                        .child(connection_label(&state.connection)),
                ),
        )
        .child(
            div()
                .flex_none()
                .child(port_label(&state.port, state.port_check.as_ref())),
        )
        .when(wide, |status| status.child(div().flex_none().child(shares)))
        .children(latest_problem.map(|text| {
            div()
                .id("latest-notice")
                .min_w_0()
                .truncate()
                .text_color(c.warning)
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.ui.dismissed_notices = app.state.notices.len();
                    cx.notify();
                }))
                .child(format!("{text}  ✕"))
        }));

    div()
        .debug_selector(|| "deck".into())
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 4.0)
        .h(px(HEIGHT))
        .px(theme.unit * 3.0)
        .bg(c.chrome)
        .border_t_1()
        .border_color(c.border)
        .text_size(theme.text.small)
        .text_color(c.text_muted)
        .font_features(SeekTheme::tabular_figures())
        .child(status)
        .child(speed(
            "↓",
            speeds.download,
            &downloads,
            c.accent,
            "trace-down",
            wide,
            theme,
        ))
        .child(speed(
            "↑",
            speeds.upload,
            &uploads,
            c.upload,
            "trace-up",
            wide,
            theme,
        ))
        .child(now_moving(app, wide, cx))
}

#[allow(clippy::too_many_arguments, reason = "plain values, named at the call")]
fn speed(
    arrow: &str,
    bytes_per_sec: u64,
    samples: &[u64],
    color: Hsla,
    selector: &'static str,
    wide: bool,
    theme: &SeekTheme,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.unit * 1.5)
        .child(
            div()
                .w(px(76.0))
                .text_color(theme.colors.text)
                .child(format!("{arrow} {}", format::speed(bytes_per_sec))),
        )
        .child(trace(samples, color, selector, wide))
}

/// The last minute as a line over a faint fill. It is
/// drawn once per frame from the samples, so nothing in it animates.
fn trace(samples: &[u64], color: Hsla, selector: &'static str, wide: bool) -> impl IntoElement {
    let heights = sparkline(samples, TRACE_SAMPLES);
    let width = if wide {
        TRACE_WIDTH
    } else {
        NARROW_TRACE_WIDTH
    };
    div()
        .debug_selector(move || selector.into())
        .flex_none()
        .w(px(width))
        .h(px(TRACE_HEIGHT))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| paint_sparkline(&heights, bounds, color, window),
            )
            .size_full(),
        )
}

#[allow(clippy::cast_precision_loss, reason = "at most sixty points")]
fn paint_sparkline(heights: &[f32], bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    // Until two samples exist there is no line to draw, so a short history
    // shows as level at its only value, or idle.
    let level = [heights.first().copied().unwrap_or(0.0); 2];
    let heights = if heights.len() < 2 {
        &level[..]
    } else {
        heights
    };
    let step = bounds.size.width / (heights.len() - 1) as f32;
    // Keeps the whole line inside the box, so it stays visible at zero.
    let line_room = bounds.size.height - px(LINE_WIDTH);
    let points: Vec<_> = heights
        .iter()
        .enumerate()
        .map(|(index, height)| {
            point(
                bounds.left() + step * index as f32,
                bounds.bottom() - px(LINE_WIDTH / 2.0) - line_room * *height,
            )
        })
        .collect();

    let mut area = PathBuilder::fill();
    area.move_to(point(bounds.left(), bounds.bottom()));
    for &corner in &points {
        area.line_to(corner);
    }
    area.line_to(point(bounds.right(), bounds.bottom()));
    area.close();
    if let Ok(path) = area.build() {
        window.paint_path(path, color.opacity(0.18));
    }

    let mut line = PathBuilder::stroke(px(LINE_WIDTH));
    line.move_to(points[0]);
    for &corner in &points[1..] {
        line.line_to(corner);
    }
    if let Ok(path) = line.build() {
        window.paint_path(path, color);
    }
}

fn now_moving(app: &SeekApp, wide: bool, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = &app.theme;
    let c = theme.colors;
    let content = match leading_transfer(&app.state.transfers) {
        None => div().child("Nothing moving"),
        Some((transfer, others)) => {
            let fill = match transfer.direction {
                Direction::Download => c.accent,
                Direction::Upload => c.upload,
            };
            div()
                .flex()
                .items_center()
                .gap(theme.unit * 1.5)
                .child(
                    div()
                        .max_w(if wide { px(200.0) } else { px(120.0) })
                        .truncate()
                        .text_color(c.text)
                        .child(transfer.file.file_name().to_owned()),
                )
                .child(
                    div()
                        .w(px(56.0))
                        .h(px(3.0))
                        .bg(c.surface_hover)
                        .child(div().h_full().w(relative(progress(transfer))).bg(fill)),
                )
                .children((others > 0).then(|| format!("+{others}")))
        }
    };
    div()
        .id("deck-now-moving")
        .debug_selector(|| "deck-now-moving".into())
        .flex()
        .flex_none()
        .items_center()
        .pl(theme.unit * 3.0)
        .border_l_1()
        .border_color(c.border)
        .h_full()
        .cursor_pointer()
        .hover(move |style| style.text_color(c.text))
        .on_click(cx.listener(|app, _, _, cx| app.select_section(Section::Transfers, cx)))
        .child(content)
}
