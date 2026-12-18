use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row as TableRow, Table};
use slsk_core::api::SearchResult;
use slsk_core::state::SearchTab;
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::format;
use crate::screens::list::scroll_offset;
use crate::screens::search::results::Row;
use crate::screens::search::{FilterField, SearchFocus, TabView};
use crate::theme::Theme;
use crate::widgets::chrome::{self, TabLabel};
use crate::widgets::input::{self, InputLook};
use crate::widgets::text::{truncate, truncate_start};
use crate::widgets::text_field::TextField;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App) {
    let [header, _, query, _, tabs, filters, _, table] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    let theme = app.theme.clone();
    chrome::header(
        frame,
        header,
        "Search",
        "Find files shared by other users",
        &theme,
    );
    draw_query(frame, query, app);

    let state = &app.state;
    let screen = &mut app.search;
    if state.searches.is_empty() {
        chrome::empty(
            frame,
            table,
            "No searches yet",
            "Press / and type what you're looking for.",
            &theme,
        );
        return;
    }
    let labels: Vec<TabLabel> = state
        .searches
        .iter()
        .map(|tab| TabLabel {
            title: truncate(&tab.query, 24),
            detail: Some(tab.results.len().to_string()),
        })
        .collect();
    let focus = screen.focus;
    let filter_field = screen.filter_field;
    let active = screen.active;
    frame.render_widget(
        Paragraph::new(chrome::tabs(
            &labels,
            active,
            focus == SearchFocus::Results,
            &theme,
        )),
        tabs,
    );
    let Some((tab, view)) = screen.active_tab(state) else {
        return;
    };
    draw_filters(frame, filters, view, tab, focus, filter_field, &theme);
    draw_results(frame, table, tab, view, &theme);
}

fn draw_query(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let focused = app.search.focus == SearchFocus::Query;
    let look = InputLook {
        style: theme.surface(),
        placeholder: if focused {
            "Search the network…  Enter to search, Esc to cancel"
        } else {
            "Press / to search"
        },
        placeholder_style: theme.surface().patch(theme.muted()),
        focused,
        masked: false,
    };
    input::draw(frame, area, &app.search.query, &look);
}

/// One line: the filter fields as small inputs, then the sort and count.
fn draw_filters(
    frame: &mut Frame,
    area: Rect,
    view: &TabView,
    tab: &SearchTab,
    focus: SearchFocus,
    focused_field: FilterField,
    theme: &Theme,
) {
    let editing = focus == SearchFocus::Filters;
    let mut spans: Vec<Span> = Vec::new();
    let mut cursor = None;
    let mut field = |spans: &mut Vec<Span<'static>>,
                     label: &str,
                     input: &TextField,
                     width: usize,
                     which: FilterField,
                     suffix: &str| {
        spans.push(Span::styled(label.to_owned(), theme.muted()));
        let x = spans.iter().map(|span| span.content.width()).sum::<usize>();
        let is_focused = editing && focused_field == which;
        let style = if is_focused {
            theme.base().patch(theme.text())
        } else {
            theme.surface()
        };
        let value = truncate(input.value(), width);
        spans.push(Span::styled(format!("{value:<width$}"), style));
        if is_focused {
            cursor = Some(x + input.cursor().min(width));
        }
        spans.push(Span::styled(suffix.to_owned(), theme.muted()));
    };
    let compact = area.width < 110;
    let labels = if compact {
        ["≥", "kbps ", "", "–", "MB ", ".", " ", "free"]
    } else {
        [
            "Bitrate ≥ ",
            " kbps   ",
            "Size ",
            "–",
            " MB   ",
            "Type ",
            "   ",
            "Free slot",
        ]
    };
    field(
        &mut spans,
        labels[0],
        &view.inputs.min_bitrate,
        4,
        FilterField::MinBitrate,
        labels[1],
    );
    field(
        &mut spans,
        labels[2],
        &view.inputs.min_size,
        5,
        FilterField::MinSize,
        labels[3],
    );
    field(
        &mut spans,
        "",
        &view.inputs.max_size,
        5,
        FilterField::MaxSize,
        labels[4],
    );
    field(
        &mut spans,
        labels[5],
        &view.inputs.extensions,
        8,
        FilterField::Extensions,
        labels[6],
    );

    let free_slot_style = if editing && focused_field == FilterField::FreeSlot {
        theme.accent().add_modifier(Modifier::BOLD)
    } else if view.filters.free_slot_only {
        theme.text()
    } else {
        theme.muted()
    };
    let check = if view.filters.free_slot_only {
        "[x]"
    } else {
        "[ ]"
    };
    spans.push(Span::styled(
        format!("{check} {}", labels[7]),
        free_slot_style,
    ));

    let shown = view
        .rows()
        .iter()
        .filter(|row| matches!(row, Row::File(_)))
        .count();
    let arrow = if view.sort.reversed { "↑" } else { "↓" };
    let right = if compact {
        format!(
            "{} {arrow}  {shown}/{}",
            view.sort.key.label(),
            tab.results.len()
        )
    } else {
        format!(
            "Sort: {} {arrow}   {shown} of {} files",
            view.sort.key.label(),
            tab.results.len()
        )
    };
    let used: usize = spans.iter().map(|span| span.content.width()).sum();
    let gap = usize::from(area.width).saturating_sub(used + right.width());
    if gap >= 2 {
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(Span::styled(right, theme.muted()));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    if let Some(x) = cursor {
        let x = u16::try_from(x).unwrap_or(u16::MAX);
        if x < area.width {
            frame.set_cursor_position(Position::new(area.x + x, area.y));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    File,
    Size,
    Quality,
    User,
    Slot,
    Queue,
    Speed,
}

impl Column {
    fn title(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Size => "Size",
            Self::Quality => "Quality",
            Self::User => "User",
            Self::Slot => "Slot",
            Self::Queue => "Queue",
            Self::Speed => "Speed",
        }
    }

    fn width(self) -> u16 {
        match self {
            Self::File => 0,
            Self::Size => 9,
            Self::Quality => 18,
            Self::User => 14,
            Self::Slot => 5,
            Self::Queue => 6,
            Self::Speed => 11,
        }
    }
}

const MIN_FILE_WIDTH: u16 = 24;

/// Columns are dropped from the end of this list when space runs out.
const OPTIONAL_COLUMNS: [Column; 6] = [
    Column::Size,
    Column::Speed,
    Column::Slot,
    Column::Quality,
    Column::Queue,
    Column::User,
];

fn columns_for(width: u16) -> Vec<Column> {
    let mut chosen = Vec::new();
    let mut used = MIN_FILE_WIDTH;
    for column in OPTIONAL_COLUMNS {
        let needed = column.width() + 1;
        if used + needed <= width {
            used += needed;
            chosen.push(column);
        }
    }
    let mut columns = vec![Column::File];
    columns.extend(
        [
            Column::Size,
            Column::Quality,
            Column::User,
            Column::Slot,
            Column::Queue,
            Column::Speed,
        ]
        .into_iter()
        .filter(|column| chosen.contains(column)),
    );
    columns
}

fn draw_results(frame: &mut Frame, area: Rect, tab: &SearchTab, view: &mut TabView, theme: &Theme) {
    if view.rows().is_empty() {
        let (title, hint) = if tab.results.is_empty() {
            (
                "Waiting for results…",
                "Results appear as other users answer.",
            )
        } else {
            ("Nothing matches the filters", "Press f to change them.")
        };
        chrome::empty(frame, area, title, hint, theme);
        return;
    }
    let columns = columns_for(area.width);
    let fixed: u16 = columns.iter().map(|column| column.width() + 1).sum();
    let file_width = usize::from(area.width.saturating_sub(fixed));

    let line_height = 1 + theme.row_gap;
    let visible = usize::from(area.height.saturating_sub(1) / line_height);
    view.offset = scroll_offset(view.offset, view.selected, visible);

    let rows: Vec<TableRow> = view
        .rows()
        .iter()
        .enumerate()
        .skip(view.offset)
        .take(visible)
        .map(|(index, row)| {
            let style = if index == view.selected {
                theme.selected()
            } else {
                Style::new()
            };
            table_row(row, &tab.results, &columns, file_width, theme)
                .style(style)
                .bottom_margin(theme.row_gap)
        })
        .collect();

    let header = TableRow::new(
        columns
            .iter()
            .map(|column| Cell::from(column.title()).style(theme.muted())),
    );
    let widths = columns.iter().map(|column| match column {
        Column::File => Constraint::Fill(1),
        other => Constraint::Length(other.width()),
    });
    frame.render_widget(
        Table::new(rows, widths).header(header).column_spacing(1),
        area,
    );
}

fn table_row<'a>(
    row: &Row,
    results: &'a [SearchResult],
    columns: &[Column],
    file_width: usize,
    theme: &Theme,
) -> TableRow<'a> {
    let cells = columns.iter().map(|column| match row {
        Row::Folder {
            first,
            file_count,
            total_size,
        } => folder_cell(
            *column,
            &results[*first],
            *file_count,
            *total_size,
            file_width,
            theme,
        ),
        Row::File(index) => file_cell(*column, &results[*index], file_width, theme),
    });
    TableRow::new(cells.collect::<Vec<_>>())
}

fn folder_cell(
    column: Column,
    first: &SearchResult,
    file_count: usize,
    total_size: u64,
    file_width: usize,
    theme: &Theme,
) -> Cell<'static> {
    match column {
        Column::File => {
            let name_width = first.username.width();
            let folder = truncate_start(
                first.file.folder(),
                file_width.saturating_sub(name_width + 4),
            );
            Cell::from(Line::from(vec![
                Span::styled("▾ ", theme.muted()),
                Span::styled(
                    truncate(&first.username, file_width.saturating_sub(2)),
                    theme.username(&first.username),
                ),
                Span::styled(format!("  {folder}"), theme.muted()),
            ]))
        }
        Column::Size => Cell::from(format::size(total_size)).style(theme.muted()),
        Column::Quality => {
            let files = if file_count == 1 {
                "1 file".to_owned()
            } else {
                format!("{file_count} files")
            };
            Cell::from(files).style(theme.muted())
        }
        Column::User => Cell::from(""),
        Column::Slot => {
            if first.slot_free {
                Cell::from("free").style(theme.success())
            } else {
                Cell::from("busy").style(theme.warning())
            }
        }
        Column::Queue => Cell::from(first.queue_length.to_string()).style(theme.muted()),
        Column::Speed => Cell::from(format::speed(u64::from(first.avg_speed))).style(theme.muted()),
    }
}

fn file_cell(
    column: Column,
    result: &SearchResult,
    file_width: usize,
    theme: &Theme,
) -> Cell<'static> {
    match column {
        Column::File => Cell::from(format!(
            "    {}",
            truncate(result.file.file_name(), file_width.saturating_sub(4))
        ))
        .style(theme.text()),
        Column::Size => Cell::from(format::size(result.file.size)).style(theme.text()),
        Column::Quality => Cell::from(format::quality(&result.file.attributes)).style(theme.text()),
        Column::User => Cell::from(truncate(&result.username, 14)).style(theme.muted()),
        Column::Slot | Column::Queue | Column::Speed => Cell::from(""),
    }
}
