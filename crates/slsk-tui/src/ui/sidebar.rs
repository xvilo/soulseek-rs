use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use slsk_core::api::ConnectionState;
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::screens::Section;

pub const WIDTH: u16 = 22;
/// Below a blank line, the app name and another blank line.
const FIRST_ITEM_ROW: u16 = 3;

/// The section drawn on screen row `row`, for mouse clicks.
#[must_use]
pub fn section_at(row: u16, row_gap: u16) -> Option<Section> {
    let offset = row.checked_sub(FIRST_ITEM_ROW)?;
    let line_height = 1 + row_gap;
    if offset % line_height != 0 {
        return None;
    }
    Section::ALL.get(usize::from(offset / line_height)).copied()
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    frame.render_widget(Block::new().style(theme.sidebar()), area);
    let [_, title, _, items, user] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(FIRST_ITEM_ROW - 2),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .areas(area);

    frame.render_widget(
        Paragraph::new(Line::styled(
            "  Seek",
            theme.accent().add_modifier(Modifier::BOLD),
        )),
        title,
    );

    let rows = Layout::vertical([Constraint::Length(1 + theme.row_gap); 7]).split(items);
    for (section, row) in Section::ALL.into_iter().zip(rows.iter()) {
        let line_area = Rect { height: 1, ..*row };
        frame.render_widget(item(app, section, area.width), line_area);
    }

    frame.render_widget(Paragraph::new(user_panel(app)), user);
}

fn item(app: &App, section: Section, width: u16) -> Paragraph<'static> {
    let theme = &app.theme;
    let selected = app.section == section;
    let marker = if selected {
        Span::styled("▎", theme.accent())
    } else {
        Span::raw(" ")
    };
    let title_style = if selected {
        theme.text().add_modifier(Modifier::BOLD)
    } else {
        theme.muted()
    };
    let title = format!(" {}", section.title());
    let badge = app
        .badge(section)
        .map_or_else(String::new, |count| format!(" {count} "));
    let key = format!("F{} ", section.number());
    let used = 1 + title.width() + badge.width() + key.width();
    let padding = " ".repeat(usize::from(width).saturating_sub(used + 1));
    let line = Line::from(vec![
        marker,
        Span::styled(title, title_style),
        Span::raw(padding),
        Span::styled(badge, theme.on_accent()),
        Span::raw(" "),
        Span::styled(key, theme.muted()),
    ]);
    let style = if selected {
        theme.selected()
    } else {
        theme.sidebar()
    };
    Paragraph::new(line).style(style)
}

fn user_panel(app: &App) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let (dot_style, name, status) = match &app.state.connection {
        ConnectionState::LoggedIn { username, .. } => {
            (theme.success(), username.clone(), "Online".to_owned())
        }
        ConnectionState::Reconnecting { retry_in_secs, .. } => (
            theme.warning(),
            app.login.username.value().to_owned(),
            format!("Reconnecting in {retry_in_secs} s"),
        ),
        ConnectionState::Connecting => (
            theme.warning(),
            app.login.username.value().to_owned(),
            "Connecting…".to_owned(),
        ),
        ConnectionState::Disconnected { .. } => (
            theme.danger(),
            app.login.username.value().to_owned(),
            "Offline".to_owned(),
        ),
    };
    vec![
        Line::from(vec![
            Span::styled("  ● ", dot_style),
            Span::styled(name, theme.text().add_modifier(Modifier::BOLD)),
        ]),
        Line::styled(format!("    {status}"), theme.muted()),
    ]
}
