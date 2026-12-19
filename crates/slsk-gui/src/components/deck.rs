//! The deck along the bottom: who you are and whether peers can reach you,
//! live speeds with their trace over the last minute, and the transfer
//! that is moving fastest. Clicking the transfer side opens Transfers.

use gpui::{
    Context, Hsla, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px, relative,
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
/// One bar a second, the last 40 seconds.
const TRACE_BARS: usize = 40;
const TRACE_HEIGHT: f32 = 14.0;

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

pub fn deck(app: &SeekApp, cx: &mut Context<SeekApp>) -> impl IntoElement {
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
        .child(port_label(&state.port))
        .child(shares)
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
        }))
        .child(div().flex_1())
        .child(speed(
            "↓",
            speeds.download,
            &downloads,
            peak,
            c.accent,
            "trace-down",
            theme,
        ))
        .child(speed(
            "↑",
            speeds.upload,
            &uploads,
            peak,
            c.upload,
            "trace-up",
            theme,
        ))
        .child(now_moving(app, cx))
}

fn speed(
    arrow: &str,
    bytes_per_sec: u64,
    samples: &[u64],
    peak: u64,
    color: Hsla,
    selector: &'static str,
    theme: &SeekTheme,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(theme.unit * 1.5)
        .child(
            div()
                .w(px(84.0))
                .text_color(theme.colors.text)
                .child(format!("{arrow} {}", format::speed(bytes_per_sec))),
        )
        .child(trace(samples, peak, color, selector, theme))
}

/// One thin bar per second. Idle seconds still draw a hairline, so the
/// trace keeps its shape and reads as a timeline.
fn trace(
    samples: &[u64],
    peak: u64,
    color: Hsla,
    selector: &'static str,
    theme: &SeekTheme,
) -> impl IntoElement {
    let bars = trace_heights(samples, peak, TRACE_BARS)
        .into_iter()
        .map(|height| {
            let (bar_height, bar_color) = if height > 0.0 {
                (relative(height.max(0.12)), color)
            } else {
                (relative(0.08), theme.colors.border)
            };
            div().w(px(2.0)).h(bar_height).bg(bar_color)
        });
    div()
        .debug_selector(move || selector.into())
        .flex()
        .items_end()
        .gap(px(1.0))
        .h(px(TRACE_HEIGHT))
        .children(bars)
}

fn now_moving(app: &SeekApp, cx: &mut Context<SeekApp>) -> impl IntoElement {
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
                        .max_w(px(200.0))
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
