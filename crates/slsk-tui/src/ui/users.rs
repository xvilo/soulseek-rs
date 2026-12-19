use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table};
use slsk_proto::types::UserStatus;

use crate::app::App;
use crate::format;
use crate::screens::list::scroll_offset;
use crate::screens::users::UserList;
use crate::ui::chat::{status_glyph, status_style};
use crate::widgets::chrome::{self, TabLabel};
use crate::widgets::input::{self, InputLook};

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let [tabs, rule, adding, table] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(if app.users.adding.is_some() { 2 } else { 0 }),
        Constraint::Fill(1),
    ])
    .areas(area);
    chrome::rule(frame, rule, theme);
    let tabs = chrome::past_cursor(tabs);

    let users = app
        .state
        .settings
        .as_ref()
        .map_or_else(Default::default, |settings| settings.users.clone());
    let labels: Vec<TabLabel> = UserList::ALL
        .iter()
        .map(|list| TabLabel {
            title: list.title().into(),
            detail: Some(list.names(&users).len().to_string()),
        })
        .collect();
    let active = UserList::ALL
        .iter()
        .position(|list| *list == app.users.list)
        .unwrap_or(0);
    frame.render_widget(
        Paragraph::new(chrome::tabs(&labels, active, true, theme)),
        tabs,
    );

    if let Some(field) = &app.users.adding {
        let placeholder = match app.users.list {
            UserList::Buddies => "Username to add as a buddy…",
            UserList::Banned => "Username to ban…",
            UserList::Ignored => "Username to ignore…",
        };
        let look = InputLook {
            style: theme.surface(),
            placeholder,
            placeholder_style: theme.surface().patch(theme.muted()),
            focused: true,
            masked: false,
        };
        input::draw(
            frame,
            Rect {
                height: 1,
                ..adding
            },
            field,
            &look,
        );
    }

    let names = app.users.list.names(&users);
    if names.is_empty() {
        let (title, hint) = match app.users.list {
            UserList::Buddies => (
                "No buddies yet",
                "Press a to add someone you want to keep track of.",
            ),
            UserList::Banned => ("No one is banned", "Banned users can't download from you."),
            UserList::Ignored => (
                "No one is ignored",
                "You won't see messages from ignored users.",
            ),
        };
        chrome::empty(frame, table, title, hint, theme);
        return;
    }

    let buddies = app.users.list == UserList::Buddies;
    let visible = usize::from(table.height.saturating_sub(1) / (1 + theme.row_gap));
    let offset = scroll_offset(0, app.users.selected, visible);
    let rows = names
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible)
        .map(|(index, name)| {
            let presence = app.state.users.get(name);
            let status = presence.map(|presence| presence.status);
            let name_cell = Cell::from(Line::from(vec![
                Span::styled(
                    format!("{} ", status_glyph(theme, status)),
                    status_style(theme, status),
                ),
                Span::styled(name.clone(), theme.text()),
                Span::styled(
                    if presence.is_some_and(|presence| presence.privileged) {
                        "  ★"
                    } else {
                        ""
                    },
                    theme.warning(),
                ),
            ]));
            let status_text = match status {
                Some(UserStatus::Online) => "Online",
                Some(UserStatus::Away) => "Away",
                Some(UserStatus::Offline) => "Offline",
                None => "Unknown",
            };
            let shared = presence.and_then(|presence| presence.stats);
            let style = if index == app.users.selected {
                theme.selected()
            } else {
                Style::new()
            };
            let mut cells = vec![
                Cell::from(chrome::cursor(index == app.users.selected, theme)),
                name_cell,
            ];
            if buddies {
                cells.push(Cell::from(status_text).style(status_style(theme, status)));
                cells.push(
                    Cell::from(shared.map_or_else(String::new, |stats| {
                        format!("{} files", format::thousands(stats.files))
                    }))
                    .style(theme.muted()),
                );
                cells.push(
                    Cell::from(shared.map_or_else(String::new, |stats| {
                        format::speed(u64::from(stats.avg_speed))
                    }))
                    .style(theme.muted()),
                );
            }
            Row::new(cells).style(style).bottom_margin(theme.row_gap)
        });
    let (header_row, widths) = if buddies {
        (
            Row::new(vec!["", "User", "Status", "Shared", "Speed"]),
            vec![
                Constraint::Length(1),
                Constraint::Fill(1),
                Constraint::Length(9),
                Constraint::Length(16),
                Constraint::Length(11),
            ],
        )
    } else {
        (
            Row::new(vec!["", "User"]),
            vec![Constraint::Length(1), Constraint::Fill(1)],
        )
    };
    frame.render_widget(
        Table::new(rows, widths)
            .header(header_row.style(theme.muted()))
            .column_spacing(1),
        table,
    );
}
