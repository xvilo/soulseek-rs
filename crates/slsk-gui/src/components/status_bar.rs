//! The slim bar along the bottom: connection, port, shares and speeds.

use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, px,
};
use slsk_core::api::NoticeLevel;

use crate::app::SeekApp;
use crate::components::badge::dot;
use crate::model::format;
use crate::model::status::{connection_label, connection_tone, port_label};
use crate::model::transfers::{Tone, total_speeds};
use crate::theme::SeekTheme;

pub fn tone_color(tone: Tone, theme: &SeekTheme) -> gpui::Hsla {
    let c = theme.colors;
    match tone {
        Tone::Normal => c.text_muted,
        Tone::Active => c.accent,
        Tone::Success => c.success,
        Tone::Warning => c.warning,
        Tone::Danger => c.danger,
    }
}

pub fn status_bar(app: &SeekApp, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = &app.theme;
    let c = theme.colors;
    let state = &app.state;
    let speeds = total_speeds(&state.transfers);
    let shares = match state.shared {
        Some((folders, files)) => format!("Sharing {files} files in {folders} folders"),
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
    let item = |text: String| div().flex().items_center().gap(px(6.0)).child(text);

    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.gap * 1.5)
        .h(theme.text.small * 2.0)
        .px(theme.unit * 2.0)
        .bg(c.sidebar)
        .border_t_1()
        .border_color(c.border)
        .text_size(theme.text.small)
        .text_color(c.text_muted)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(dot(
                    tone_color(connection_tone(&state.connection), theme),
                    px(8.0),
                ))
                .child(connection_label(&state.connection)),
        )
        .child(item(port_label(&state.port)))
        .child(item(shares))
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
        .child(item(format!("↓ {}", format::speed(speeds.download))))
        .child(item(format!("↑ {}", format::speed(speeds.upload))))
}
