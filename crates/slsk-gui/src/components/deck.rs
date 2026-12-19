//! The deck along the bottom: who you are and whether peers can reach you,
//! live speeds with their trace over the last minute, and the transfer
//! that is moving fastest. Clicking the transfer side opens Transfers.

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, div, px, relative,
};
use slsk_core::api::{Direction, NoticeLevel};
use slsk_core::throughput::Speeds;

use crate::app::{Section, SeekApp};
use crate::components::badge::dot;
use crate::model::format;
use crate::model::status::{connection_label, connection_tone, port_label};
use crate::model::transfers::{Tone, leading_transfer, progress, trace_heights};
use crate::theme::SeekTheme;

pub const HEIGHT: f32 = 32.0;
/// One bar a second, the last minute.
const TRACE_BARS: usize = 60;
const TRACE_HEIGHT: f32 = 14.0;
/// Below this window width the deck leaves out the share count and draws
/// thinner traces, so the speeds and the transfer keep their room.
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
    let peak = downloads.iter().chain(&uploads).copied().max().unwrap_or(0);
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
        .child(div().flex_none().child(port_label(&state.port)))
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
            peak,
            c.accent,
            "trace-down",
            wide,
            theme,
        ))
        .child(speed(
            "↑",
            speeds.upload,
            &uploads,
            peak,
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
    peak: u64,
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
        .child(trace(samples, peak, color, selector, wide, theme))
}

/// One thin bar per second. Idle seconds still draw a hairline, so the
/// trace keeps its shape and reads as a timeline.
fn trace(
    samples: &[u64],
    peak: u64,
    color: Hsla,
    selector: &'static str,
    wide: bool,
    theme: &SeekTheme,
) -> impl IntoElement {
    let bar_width = if wide { px(2.0) } else { px(1.0) };
    let bars = trace_heights(samples, peak, TRACE_BARS)
        .into_iter()
        .map(|height| {
            let (bar_height, bar_color) = if height > 0.0 {
                (relative(height.max(0.12)), color)
            } else {
                (relative(0.08), theme.colors.border)
            };
            div().w(bar_width).h(bar_height).bg(bar_color)
        });
    div()
        .debug_selector(move || selector.into())
        .flex()
        .items_end()
        .gap(px(1.0))
        .h(px(TRACE_HEIGHT))
        .children(bars)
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
