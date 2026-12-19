use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, HighlightSpacing, Paragraph, Row, Table, TableState};
use slsk_core::api::{Direction, Transfer, TransferState};

use crate::app::App;
use crate::format;
use crate::screens::list::scroll_offset;
use crate::screens::transfers::{TransferRow, rows};
use crate::theme::Theme;
use crate::widgets::chrome::{self, TabLabel};
use crate::widgets::progress;
use crate::widgets::text::truncate;

const WIDE: u16 = 100;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    let [tabs, rule, table] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    chrome::rule(frame, rule, &theme);
    let tabs = chrome::past_cursor(tabs);

    let count = |direction: Direction| {
        app.state
            .transfers
            .values()
            .filter(|transfer| transfer.direction == direction)
            .count()
    };
    let labels = [
        TabLabel {
            title: "Downloads".into(),
            detail: Some(count(Direction::Download).to_string()),
        },
        TabLabel {
            title: "Uploads".into(),
            detail: Some(count(Direction::Upload).to_string()),
        },
    ];
    let direction = app.transfers.direction;
    let active = usize::from(direction == Direction::Upload);
    frame.render_widget(
        Paragraph::new(chrome::tabs(&labels, active, true, &theme)),
        tabs,
    );

    let rows = rows(&app.state, direction);
    if rows.is_empty() {
        let (title, hint) = match direction {
            Direction::Download => ("No downloads", "Download files from Search or Browse."),
            Direction::Upload => (
                "No uploads",
                "Uploads appear when others download from your shares.",
            ),
        };
        chrome::empty(frame, table, title, hint, &theme);
        return;
    }

    let wide = table.width >= WIDE;
    let bar_width = if wide { 16 } else { 10 };
    let line_height = 1 + theme.row_gap;
    let visible = usize::from(table.height.saturating_sub(1) / line_height);
    let screen = &mut app.transfers;
    screen.follow_selection(&rows);
    screen.offset = scroll_offset(screen.offset, screen.selected, visible);

    let table_rows: Vec<Row> = rows
        .iter()
        .skip(screen.offset)
        .take(visible)
        .map(|row| {
            let cells = match row {
                TransferRow::User {
                    username,
                    transfers,
                } => {
                    let transfers: Vec<&Transfer> = transfers
                        .iter()
                        .map(|id| &app.state.transfers[id])
                        .collect();
                    user_cells(username, &transfers, bar_width, wide, &theme)
                }
                TransferRow::Transfer(id) => {
                    transfer_cells(&app.state.transfers[id], bar_width, wide, &theme)
                }
            };
            Row::new(cells).bottom_margin(theme.row_gap)
        })
        .collect();

    let progress_width = u16::try_from(bar_width + 5).unwrap_or(u16::MAX);
    let (headers, widths): (Vec<&str>, Vec<Constraint>) = if wide {
        (
            vec!["File", "Progress", "Size", "Speed", "Status"],
            vec![
                Constraint::Fill(1),
                Constraint::Length(progress_width),
                Constraint::Length(19),
                Constraint::Length(11),
                Constraint::Length(28),
            ],
        )
    } else {
        (
            vec!["File", "Progress", "Status"],
            vec![
                Constraint::Fill(1),
                Constraint::Length(progress_width),
                Constraint::Length(14),
            ],
        )
    };
    let header = Row::new(headers).style(theme.muted());
    let mut state = TableState::new().with_selected(screen.selected.checked_sub(screen.offset));
    frame.render_stateful_widget(
        Table::new(table_rows, widths)
            .header(header)
            .column_spacing(1)
            .row_highlight_style(theme.selected())
            .highlight_symbol(chrome::cursor(true, &theme))
            .highlight_spacing(HighlightSpacing::Always),
        table,
        &mut state,
    );
}

fn user_cells(
    username: &str,
    transfers: &[&Transfer],
    bar_width: usize,
    wide: bool,
    theme: &Theme,
) -> Vec<Cell<'static>> {
    let total: u64 = transfers.iter().map(|t| t.file.size).sum();
    let done: u64 = transfers.iter().map(|t| t.bytes_done).sum();
    let speed: u64 = transfers.iter().map(|t| current_speed(t)).sum();
    let files = if transfers.len() == 1 {
        "1 file".to_owned()
    } else {
        format!("{} files", transfers.len())
    };
    let name = Cell::from(Line::from(vec![
        Span::styled(format!("{} ", theme.glyphs.open), theme.muted()),
        Span::styled(username.to_owned(), theme.username(username)),
        Span::styled(format!("  {files}"), theme.muted()),
    ]));
    let direction = transfers
        .first()
        .map_or(Direction::Download, |t| t.direction);
    let bar = Cell::from(progress::bar(
        format::percent(done, total),
        bar_width,
        direction_style(direction, theme),
        theme,
    ));
    if wide {
        vec![
            name,
            bar,
            Cell::from(format!("{} / {}", format::size(done), format::size(total)))
                .style(theme.muted()),
            Cell::from(if speed > 0 {
                format::speed(speed)
            } else {
                String::new()
            })
            .style(theme.muted()),
            Cell::from(""),
        ]
    } else {
        vec![name, bar, Cell::from("")]
    }
}

fn transfer_cells(
    transfer: &Transfer,
    bar_width: usize,
    wide: bool,
    theme: &Theme,
) -> Vec<Cell<'static>> {
    let (status, status_style) = status(&transfer.state, transfer.direction, theme);
    let fill = match transfer.state {
        TransferState::Completed => theme.success(),
        TransferState::Failed { .. } => theme.danger(),
        TransferState::Paused | TransferState::Queued { .. } => theme.muted(),
        TransferState::Connecting | TransferState::InProgress { .. } => {
            direction_style(transfer.direction, theme)
        }
    };
    let name = Cell::from(format!("    {}", transfer.file.file_name())).style(theme.text());
    let bar = Cell::from(progress::bar(
        format::percent(transfer.bytes_done, transfer.file.size),
        bar_width,
        fill,
        theme,
    ));
    if wide {
        let speed = current_speed(transfer);
        vec![
            name,
            bar,
            Cell::from(format!(
                "{} / {}",
                format::size(transfer.bytes_done),
                format::size(transfer.file.size)
            ))
            .style(theme.muted()),
            Cell::from(if speed > 0 {
                format::speed(speed)
            } else {
                String::new()
            })
            .style(theme.text()),
            Cell::from(truncate(&status, 28)).style(status_style),
        ]
    } else {
        vec![
            name,
            bar,
            Cell::from(truncate(&status, 14)).style(status_style),
        ]
    }
}

/// Downloads take the accent, uploads their own colour, as in the deck.
fn direction_style(direction: Direction, theme: &Theme) -> Style {
    match direction {
        Direction::Download => theme.accent(),
        Direction::Upload => theme.upload(),
    }
}

fn current_speed(transfer: &Transfer) -> u64 {
    match transfer.state {
        TransferState::InProgress { bytes_per_sec } => bytes_per_sec,
        _ => 0,
    }
}

fn status(state: &TransferState, direction: Direction, theme: &Theme) -> (String, Style) {
    match state {
        TransferState::Queued { place: Some(place) } => {
            (format!("Queued, #{place}"), theme.warning())
        }
        TransferState::Queued { place: None } => ("Queued".into(), theme.warning()),
        TransferState::Connecting => ("Connecting…".into(), theme.muted()),
        TransferState::InProgress { .. } => match direction {
            Direction::Download => (format!("{} Downloading", theme.glyphs.down), theme.accent()),
            Direction::Upload => (format!("{} Uploading", theme.glyphs.up), theme.upload()),
        },
        TransferState::Paused => (format!("{} Paused", theme.glyphs.paused), theme.muted()),
        TransferState::Completed => ("Done".into(), theme.success()),
        TransferState::Failed { reason } => {
            (format!("{} {reason}", theme.glyphs.failed), theme.danger())
        }
    }
}
