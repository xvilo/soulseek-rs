use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};
use slsk_core::api::NoticeLevel;
use unicode_width::UnicodeWidthStr;

use crate::app::App;

const MAX_WIDTH: u16 = 60;

/// The latest notice, in the top-right corner, until it times out.
pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let Some(toast) = &app.toast else {
        return;
    };
    let theme = &app.theme;
    let (label, label_style) = match toast.notice.level {
        NoticeLevel::Info => ("Info", theme.accent()),
        NoticeLevel::Warning => ("Warning", theme.warning()),
        NoticeLevel::Error => ("Error", theme.danger()),
    };
    let text_width =
        u16::try_from(toast.notice.text.width() + label.len() + 6).unwrap_or(MAX_WIDTH);
    let width = text_width.min(MAX_WIDTH).min(area.width);
    let height = if text_width > width { 2 } else { 1 };
    let toast_area = Rect {
        x: area.right().saturating_sub(width + 1),
        y: area.y + 1,
        width,
        height,
    };
    frame.render_widget(Clear, toast_area);
    let line = Line::from(vec![
        Span::styled(format!(" ▎{label}  "), label_style),
        Span::styled(toast.notice.text.clone(), theme.text()),
    ]);
    frame.render_widget(
        Paragraph::new(line)
            .wrap(Wrap { trim: true })
            .style(theme.surface()),
        toast_area,
    );
}
