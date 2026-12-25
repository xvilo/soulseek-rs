use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use slsk_proto::types::UserStatus;
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::screens::chat::ChatFocus;
use crate::theme::Theme;
use crate::widgets::chrome;
use crate::widgets::input::{self, InputLook};
use crate::widgets::messages;
use crate::widgets::text::truncate;

/// The conversation list gets narrower on small screens so messages keep
/// room to breathe.
#[must_use]
pub fn list_width(area_width: u16) -> u16 {
    if area_width < 80 { 16 } else { 24 }
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let body = area;

    let list_width = list_width(area.width);
    let names: Vec<&str> = app.state.private_chats.keys().map(String::as_str).collect();
    let current = app.chat.current(&names);
    let [list, _, conversation] = Layout::horizontal([
        Constraint::Length(list_width),
        Constraint::Length(2),
        Constraint::Fill(1),
    ])
    .areas(body);

    let [list_items, list_input] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(list);
    let rows: Vec<Line> = names
        .iter()
        .map(|name| {
            let unread = app.state.private_chats[*name].unread;
            let selected = Some(*name) == current;
            let focused = selected && app.chat.focus == ChatFocus::List;
            person_row(app, name, unread, selected, focused, list_width)
        })
        .collect();
    frame.render_widget(Paragraph::new(rows), list_items);

    if app.chat.focus == ChatFocus::NewConversation {
        let look = InputLook {
            style: theme.surface(),
            placeholder: "Username…",
            placeholder_style: theme.surface().patch(theme.muted()),
            focused: true,
            masked: false,
        };
        input::draw(frame, list_input, &app.chat.new_conversation, &look);
    } else {
        frame.render_widget(
            Paragraph::new(Line::styled(" n  new chat", theme.muted())),
            list_input,
        );
    }

    let Some(current) = current else {
        chrome::empty(
            frame,
            conversation,
            "No conversations",
            "Press n to message someone, or m on a search result.",
            theme,
        );
        return;
    };
    let [title, _, log, _, message] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(conversation);
    let status = status_text(app, current);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                current.to_owned(),
                theme.text().add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("   {status}"), theme.muted()),
        ])),
        title,
    );
    messages::draw(
        frame,
        log,
        &app.state.private_chats[current].messages,
        &app.state.gaps,
        app.chat.scroll,
        app.utc_offset,
        theme,
    );
    let placeholder = format!("Message {current}");
    let look = InputLook {
        style: theme.surface(),
        placeholder: &placeholder,
        placeholder_style: theme.surface().patch(theme.muted()),
        focused: app.chat.focus == ChatFocus::Message,
        masked: false,
    };
    input::draw(frame, message, &app.chat.message, &look);
}

/// A row in a list of people or rooms: status dot, name, unread badge.
pub fn person_row(
    app: &App,
    name: &str,
    unread: u32,
    selected: bool,
    focused: bool,
    width: u16,
) -> Line<'static> {
    let theme = &app.theme;
    let status = app.state.users.get(name).map(|user| user.status);
    let dot = Span::styled(
        format!("{} ", status_glyph(theme, status)),
        status_style(theme, status),
    );
    list_row(theme, dot, name, unread, selected, focused, width)
}

pub fn list_row(
    theme: &Theme,
    prefix: Span<'static>,
    name: &str,
    unread: u32,
    selected: bool,
    focused: bool,
    width: u16,
) -> Line<'static> {
    let badge = if unread > 0 {
        format!(" {unread}")
    } else {
        String::new()
    };
    let name_width = usize::from(width).saturating_sub(4 + badge.width());
    let name = truncate(name, name_width);
    let padding = usize::from(width)
        .saturating_sub(1 + prefix.content.width() + name.width() + badge.width() + 1);
    let name_style = if unread > 0 || selected {
        theme.text().add_modifier(Modifier::BOLD)
    } else {
        theme.muted()
    };
    let row_style = if focused {
        theme.selected()
    } else if selected {
        theme.hover()
    } else {
        Style::new()
    };
    Line::from(vec![
        chrome::cursor(focused, theme),
        prefix,
        Span::styled(name, name_style),
        Span::raw(" ".repeat(padding)),
        Span::styled(badge, theme.accent().add_modifier(Modifier::BOLD)),
        Span::raw(" "),
    ])
    .style(row_style)
}

/// Each status has its own shape, so it reads without the colour.
pub fn status_glyph(theme: &Theme, status: Option<UserStatus>) -> &'static str {
    let glyphs = theme.glyphs;
    match status {
        Some(UserStatus::Online) => glyphs.dot,
        Some(UserStatus::Away) => glyphs.away,
        Some(UserStatus::Offline) | None => glyphs.offline,
    }
}

pub fn status_style(theme: &Theme, status: Option<UserStatus>) -> Style {
    match status {
        Some(UserStatus::Online) => theme.success(),
        Some(UserStatus::Away) => theme.warning(),
        Some(UserStatus::Offline) | None => theme.muted(),
    }
}

fn status_text(app: &App, name: &str) -> &'static str {
    match app.state.users.get(name).map(|user| user.status) {
        Some(UserStatus::Online) => "Online",
        Some(UserStatus::Away) => "Away",
        Some(UserStatus::Offline) => "Offline",
        None => "",
    }
}
