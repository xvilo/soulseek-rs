//! A chat log, newest at the bottom, with wrapped lines aligned under the
//! start of the message text.

use std::collections::VecDeque;

use chrono::FixedOffset;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use slsk_core::api::{ChatLine, Gap};
use slsk_core::chat_content::ChatContent;
use slsk_core::chat_log::{LogItem, with_gaps};
use unicode_width::UnicodeWidthStr;

use crate::format;
use crate::theme::Theme;
use crate::widgets::text::wrap;

pub fn draw(
    frame: &mut Frame,
    area: Rect,
    messages: &VecDeque<ChatLine>,
    gaps: &VecDeque<Gap>,
    scroll: usize,
    utc_offset: FixedOffset,
    theme: &Theme,
) {
    let width = usize::from(area.width);
    let mut lines: Vec<Line> = Vec::new();
    for item in with_gaps(messages, gaps) {
        let message = match item {
            LogItem::Line(_, message) => message,
            LogItem::Missing(missing) => {
                let note = missing.text(|time| format::date_time(time, utc_offset));
                for text in wrap(&note, width) {
                    lines.push(Line::styled(text, theme.warning()));
                }
                for _ in 0..theme.row_gap {
                    lines.push(Line::default());
                }
                continue;
            }
        };
        let content = message.content();
        let action = matches!(content, Some(ChatContent::Action(_)));
        let said = match content {
            Some(ChatContent::Action(text) | ChatContent::Activity(text)) => text,
            Some(ChatContent::Reaction { to, emoji }) => {
                format!("reacted {emoji} to a message from {to}")
            }
            _ => message.plain_text(),
        };
        let gap = if action { " " } else { "  " };
        let time = format::clock_time(message.time, utc_offset);
        let indent = time.width() + 2 + message.username.width() + gap.len();
        let text_width = width.saturating_sub(indent).max(10);
        for (index, text) in wrap(&said, text_width).into_iter().enumerate() {
            if index == 0 {
                lines.push(Line::from(vec![
                    Span::styled(format!("{time}  "), theme.muted()),
                    Span::styled(message.username.clone(), theme.username(&message.username)),
                    Span::raw(gap),
                    Span::styled(text, theme.text()),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::raw(" ".repeat(indent)),
                    Span::styled(text, theme.text()),
                ]));
            }
        }
        for _ in 0..theme.row_gap {
            lines.push(Line::default());
        }
    }
    let height = usize::from(area.height);
    let end = lines
        .len()
        .saturating_sub(scroll)
        .max(height.min(lines.len()));
    let start = end.saturating_sub(height);
    let shown: Vec<Line> = lines.drain(start..end).collect();
    let top_padding = height.saturating_sub(shown.len());
    let shown_area = Rect {
        y: area.y + u16::try_from(top_padding).unwrap_or(0),
        height: area
            .height
            .saturating_sub(u16::try_from(top_padding).unwrap_or(0)),
        ..area
    };
    frame.render_widget(Paragraph::new(shown), shown_area);
}
