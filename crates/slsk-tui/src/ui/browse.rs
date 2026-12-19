use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table};
use slsk_core::state::BrowseState;

use crate::app::App;
use crate::format;
use crate::screens::browse::{BrowseFocus, files_in};
use crate::screens::list::scroll_offset;
use crate::theme::Theme;
use crate::widgets::chrome::{self, TabLabel};
use crate::widgets::input::{self, InputLook};
use crate::widgets::text::truncate;

/// Narrower than this, the files pane shows only names and sizes.
const QUALITY_MIN_WIDTH: u16 = 56;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    let [user_row, tabs, rule, body] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    chrome::rule(frame, rule, &theme);
    let tabs = chrome::past_cursor(tabs);
    let focused = app.browse.focus == BrowseFocus::User;
    let prompt_style = if focused {
        theme.accent().add_modifier(Modifier::BOLD)
    } else {
        theme.muted()
    };
    let [prompt, user_input] =
        Layout::horizontal([Constraint::Length(3), Constraint::Fill(1)]).areas(user_row);
    frame.render_widget(Paragraph::new(Span::styled(" @ ", prompt_style)), prompt);
    let look = InputLook {
        style: theme.base(),
        placeholder: if focused {
            "Username…  Enter to browse, Esc to cancel"
        } else {
            "Press / to browse a user"
        },
        placeholder_style: theme.base().patch(theme.muted()),
        focused,
        masked: false,
    };
    input::draw(frame, user_input, &app.browse.user_input, &look);

    let names: Vec<String> = app.state.browses.keys().cloned().collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let Some(current) = app.browse.current(&name_refs).map(str::to_owned) else {
        chrome::empty(
            frame,
            body,
            "No one browsed yet",
            "Press / and enter a username, or b on a search result.",
            &theme,
        );
        return;
    };
    let labels: Vec<TabLabel> = names
        .iter()
        .map(|name| TabLabel {
            title: name.clone(),
            detail: None,
        })
        .collect();
    let active = names.iter().position(|name| *name == current).unwrap_or(0);
    frame.render_widget(
        Paragraph::new(chrome::tabs(&labels, active, !focused, &theme)),
        tabs,
    );

    let state = &app.state.browses[&current];
    match state {
        BrowseState::Loading => chrome::empty(
            frame,
            body,
            &format!("Asking {current} for their shared files…"),
            "Large shares can take a minute to arrive.",
            &theme,
        ),
        BrowseState::Failed(reason) => chrome::empty(
            frame,
            body,
            &format!("Couldn't browse {current}"),
            reason,
            &theme,
        ),
        BrowseState::Loaded(folders) => {
            let focus = app.browse.focus;
            let Some(view) = app.browse.view(&current, state) else {
                return;
            };
            let tree_width = (body.width * 2 / 5).clamp(20, 40).min(body.width);
            let [tree_area, _, files_area] = Layout::horizontal([
                Constraint::Length(tree_width),
                Constraint::Length(2),
                Constraint::Fill(1),
            ])
            .areas(body);

            let visible_nodes = view.visible();
            let height = usize::from(tree_area.height);
            let selected = view
                .tree_selected
                .min(visible_nodes.len().saturating_sub(1));
            let offset = scroll_offset(view.tree_offset, selected, height);
            let lines: Vec<Line> = visible_nodes
                .iter()
                .enumerate()
                .skip(offset)
                .take(height)
                .map(|(index, node)| {
                    let glyphs = theme.glyphs;
                    let marker = if !node.has_children {
                        "  ".to_owned()
                    } else if view.expanded.contains(&node.path) {
                        format!("{} ", glyphs.open)
                    } else {
                        format!("{} ", glyphs.closed)
                    };
                    let indent = "  ".repeat(node.depth);
                    let width = usize::from(tree_area.width).saturating_sub(indent.len() + 3);
                    let is_selected = index == selected;
                    let style = row_style(is_selected, focus == BrowseFocus::Tree, &theme);
                    Line::from(vec![
                        chrome::cursor(is_selected && focus == BrowseFocus::Tree, &theme),
                        Span::raw(indent),
                        Span::styled(marker, theme.muted()),
                        Span::styled(truncate(&node.name, width), theme.text()),
                    ])
                    .style(style)
                })
                .collect();
            let selected_path = visible_nodes.get(selected).map(|node| node.path.clone());
            frame.render_widget(Paragraph::new(lines), tree_area);
            view.tree_selected = selected;
            view.tree_offset = offset;

            let Some(path) = selected_path else {
                return;
            };
            let files = files_in(folders, &path);
            if files.is_empty() {
                chrome::empty(
                    frame,
                    files_area,
                    "No files here",
                    "Open a subfolder on the left.",
                    &theme,
                );
                return;
            }
            let visible = usize::from(files_area.height.saturating_sub(1));
            view.file_selected = view.file_selected.min(files.len() - 1);
            view.file_offset = scroll_offset(view.file_offset, view.file_selected, visible);
            let show_quality = files_area.width >= QUALITY_MIN_WIDTH;
            let rows = files
                .iter()
                .enumerate()
                .skip(view.file_offset)
                .take(visible)
                .map(|(index, file)| {
                    let on_cursor = index == view.file_selected && focus == BrowseFocus::Files;
                    let mut cells = vec![
                        Cell::from(chrome::cursor(on_cursor, &theme)),
                        Cell::from(file.name.clone()).style(theme.text()),
                        Cell::from(format::size(file.size)).style(theme.muted()),
                    ];
                    if show_quality {
                        cells.push(
                            Cell::from(format::quality(&file.attributes)).style(theme.muted()),
                        );
                    }
                    Row::new(cells).style(row_style(
                        index == view.file_selected,
                        focus == BrowseFocus::Files,
                        &theme,
                    ))
                });
            let (titles, widths) = if show_quality {
                (
                    vec!["", "File", "Size", "Quality"],
                    vec![
                        Constraint::Length(1),
                        Constraint::Fill(1),
                        Constraint::Length(9),
                        Constraint::Length(18),
                    ],
                )
            } else {
                (
                    vec!["", "File", "Size"],
                    vec![
                        Constraint::Length(1),
                        Constraint::Fill(1),
                        Constraint::Length(9),
                    ],
                )
            };
            let header = Row::new(titles).style(theme.muted().add_modifier(Modifier::BOLD));
            frame.render_widget(
                Table::new(rows, widths).header(header).column_spacing(1),
                files_area,
            );
        }
    }
}

/// The selection is filled in the focused pane and only tinted in the other.
fn row_style(selected: bool, pane_focused: bool, theme: &Theme) -> Style {
    match (selected, pane_focused) {
        (true, true) => theme.selected(),
        (true, false) => theme.hover(),
        (false, _) => Style::new(),
    }
}
