use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table};

use crate::app::App;
use crate::format::thousands;
use crate::screens::list::scroll_offset;
use crate::screens::rooms::{RoomsFocus, directory, sorted_member_names};
use crate::ui::chat::{list_row, list_width, person_row};
use crate::widgets::chrome;
use crate::widgets::input::{self, InputLook};
use crate::widgets::messages;

const MEMBERS_WIDTH: u16 = 22;
/// Below this width the member list is hidden to leave room for messages.
const MEMBERS_MIN_TOTAL: u16 = 100;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let [header, _, body] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    chrome::header(frame, header, "Rooms", "Public chat rooms", theme);

    let list_width = list_width(area.width);
    let names: Vec<&str> = app.state.rooms.keys().map(String::as_str).collect();
    let current = app.rooms.current(&names);
    let show_members = area.width >= MEMBERS_MIN_TOTAL && current.is_some();
    let members_width = if show_members { MEMBERS_WIDTH } else { 0 };
    let [list, _, center, _, members] = Layout::horizontal([
        Constraint::Length(list_width),
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(if show_members { 2 } else { 0 }),
        Constraint::Length(members_width),
    ])
    .areas(body);

    let focus = app.rooms.focus;
    let [list_items, list_hint] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(list);
    let mut rows: Vec<Line> = vec![Line::styled(
        " JOINED",
        theme.muted().add_modifier(Modifier::BOLD),
    )];
    if names.is_empty() {
        rows.push(Line::styled(" none yet", theme.muted()));
    }
    for name in &names {
        let room = &app.state.rooms[*name];
        let selected = Some(*name) == current && focus != RoomsFocus::Directory;
        rows.push(list_row(
            theme,
            Span::styled("# ", theme.muted()),
            name,
            room.unread,
            selected,
            selected && focus == RoomsFocus::List,
            list_width,
        ));
    }
    frame.render_widget(Paragraph::new(rows), list_items);
    frame.render_widget(
        Paragraph::new(Line::styled(" j  join a room", theme.muted())),
        list_hint,
    );

    if focus == RoomsFocus::Directory || current.is_none() {
        draw_directory(frame, center, app);
        return;
    }
    let Some(current) = current else {
        return;
    };
    let room = &app.state.rooms[current];
    let [title, _, log, _, message] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(center);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!("#{current}"),
                theme.text().add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("   {} members", room.members.len()), theme.muted()),
        ])),
        title,
    );
    messages::draw(
        frame,
        log,
        &room.messages,
        app.rooms.scroll,
        app.utc_offset,
        theme,
    );
    let placeholder = format!("Message #{current}");
    let look = InputLook {
        style: theme.surface(),
        placeholder: &placeholder,
        placeholder_style: theme.surface().patch(theme.muted()),
        focused: focus == RoomsFocus::Message,
        masked: false,
    };
    input::draw(frame, message, &app.rooms.message, &look);

    if show_members {
        let names = sorted_member_names(&room.members);
        let mut rows = vec![Line::styled(
            format!(" MEMBERS — {}", room.members.len()),
            theme.muted().add_modifier(Modifier::BOLD),
        )];
        let visible = usize::from(members.height.saturating_sub(1));
        let offset = scroll_offset(0, app.rooms.member_selected, visible);
        for (index, name) in names.iter().enumerate().skip(offset).take(visible) {
            let selected = focus == RoomsFocus::Members && index == app.rooms.member_selected;
            rows.push(person_row(app, name, 0, selected, selected, MEMBERS_WIDTH));
        }
        frame.render_widget(Paragraph::new(rows), members);
    }
}

fn draw_directory(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let [title, _, filter, _, table] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(
        Paragraph::new(Line::styled(
            "Join a room",
            theme.text().add_modifier(Modifier::BOLD),
        )),
        title,
    );
    let look = InputLook {
        style: theme.surface(),
        placeholder: "Filter rooms…",
        placeholder_style: theme.surface().patch(theme.muted()),
        focused: app.rooms.focus == RoomsFocus::Directory,
        masked: false,
    };
    input::draw(frame, filter, &app.rooms.directory_filter, &look);

    let shown = directory(&app.state.room_list, app.rooms.directory_filter.value());
    if shown.is_empty() {
        let (title, hint) = if app.state.room_list.is_empty() {
            ("No room list yet", "Press Ctrl+R to ask the server for it.")
        } else {
            ("No rooms match", "Try a shorter filter.")
        };
        chrome::empty(frame, table, title, hint, theme);
        return;
    }
    let visible = usize::from(table.height.saturating_sub(1));
    let offset = scroll_offset(0, app.rooms.directory_selected, visible);
    let rows = shown
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible)
        .map(|(index, room)| {
            let style = if index == app.rooms.directory_selected {
                theme.selected()
            } else {
                Style::new()
            };
            Row::new(vec![
                Cell::from(format!("# {}", room.name)).style(theme.text()),
                Cell::from(thousands(room.user_count)).style(theme.muted()),
                Cell::from(if room.private { "private" } else { "" }).style(theme.muted()),
            ])
            .style(style)
        });
    let header = Row::new(vec!["Room", "Users", ""]).style(theme.muted());
    frame.render_widget(
        Table::new(
            rows,
            [
                Constraint::Fill(1),
                Constraint::Length(8),
                Constraint::Length(8),
            ],
        )
        .header(header)
        .column_spacing(1),
        table,
    );
}
