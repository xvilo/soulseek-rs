use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use slsk_config::settings::Settings;
use slsk_core::api::PortCheck;

use crate::app::App;
use crate::format;
use crate::screens::list::scroll_offset;
use crate::screens::settings::{Item, Kind, ServerList, items};
use crate::theme::Theme;
use crate::widgets::chrome;
use crate::widgets::input::{self, InputLook};
use crate::widgets::text::truncate;

/// The label column; values start after it. Narrower on small screens.
fn label_width(area_width: u16) -> usize {
    if area_width < 80 { 24 } else { 32 }
}

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    let [body, _, hint] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let Some(settings) = app.state.settings.clone() else {
        chrome::empty(frame, body, "Loading settings…", "", &theme);
        return;
    };
    let items = items(
        &settings,
        app.settings.settings_elsewhere,
        app.settings.servers.as_ref(),
    );
    let label_width = label_width(body.width);
    let value_width = usize::from(body.width).saturating_sub(label_width + 2);

    let mut lines: Vec<Line> = Vec::new();
    let mut selected_line = 0;
    let mut editing_line = None;
    let mut group = "";
    for (index, item) in items.iter().enumerate() {
        if item.group() != group {
            if !group.is_empty() {
                lines.push(Line::default());
            }
            group = item.group();
            lines.push(Line::styled(
                group.to_owned(),
                theme.accent().add_modifier(Modifier::BOLD),
            ));
        }
        let selected = index == app.settings.selected.min(items.len() - 1);
        if selected {
            selected_line = lines.len();
            if app.settings.editing.is_some() {
                editing_line = Some(lines.len());
            }
        }
        let value = if *item == Item::CheckPort {
            last_check(app)
        } else {
            item.value(&settings, &app.themes, app.settings.servers.as_ref())
        };
        lines.push(row(
            *item,
            selected,
            &settings,
            app.settings.servers.as_ref(),
            &truncate(&value, value_width),
            label_width,
            &theme,
        ));
        if selected && let Some(error) = &app.settings.error {
            lines.push(Line::styled(
                format!("  {}{error}", " ".repeat(label_width)),
                theme.danger(),
            ));
        }
    }

    let screen = &mut app.settings;
    let height = usize::from(body.height);
    let last_needed_line = selected_line + usize::from(screen.error.is_some());
    screen.offset = scroll_offset(screen.offset, last_needed_line, height);
    let shown: Vec<Line> = lines.into_iter().skip(screen.offset).take(height).collect();
    frame.render_widget(Paragraph::new(shown), body);

    if let (Some(line), Some(field)) = (editing_line, &screen.editing)
        && line >= screen.offset
        && line < screen.offset + height
    {
        let x = body.x + u16::try_from(label_width + 2).unwrap_or(0);
        let field_area = Rect {
            x,
            y: body.y + u16::try_from(line - screen.offset).unwrap_or(0),
            width: body.right().saturating_sub(x).min(60),
            height: 1,
        };
        let look = InputLook {
            style: theme.surface(),
            placeholder: "",
            placeholder_style: theme.muted(),
            focused: true,
            masked: false,
        };
        input::draw(frame, field_area, field, &look);
    }

    let item = items[screen.selected.min(items.len() - 1)];
    frame.render_widget(
        Paragraph::new(Line::styled(
            hint_for(item, screen.editing.is_some()),
            theme.muted(),
        )),
        hint,
    );
}

fn last_check(app: &App) -> String {
    let at = |time| format::clock_time(time, app.utc_offset);
    match &app.state.port_check {
        None => "Not checked".into(),
        Some(PortCheck::Checking) => "Checking…".into(),
        Some(PortCheck::Open { port, checked_at }) => {
            format!("Port {port} is open, checked at {}", at(*checked_at))
        }
        Some(PortCheck::Closed { port, checked_at }) => {
            format!("Port {port} is closed, checked at {}", at(*checked_at))
        }
        Some(PortCheck::Failed { reason }) => reason.clone(),
    }
}

fn row(
    item: Item,
    selected: bool,
    settings: &Settings,
    servers: Option<&ServerList>,
    value: &str,
    label_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected {
        Span::styled(
            format!("{} ", theme.glyphs.cursor),
            theme.accent().add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("  ")
    };
    let label = truncate(&item.label(settings, servers), label_width - 2);
    let label_style = match item.kind() {
        Kind::Disabled => theme.muted(),
        Kind::Button if matches!(item, Item::Rescan | Item::CheckPort) => theme.accent(),
        _ if selected => theme.text().add_modifier(Modifier::BOLD),
        _ => theme.text(),
    };
    let value_span = match item.kind() {
        Kind::Switch if value == "On" => Span::styled("● On", theme.success()),
        Kind::Switch => Span::styled("○ Off", theme.muted()),
        Kind::Choice => Span::styled(format!("‹ {value} ›"), theme.text()),
        Kind::Text => Span::styled(value.to_owned(), theme.text()),
        Kind::Button | Kind::Disabled => Span::styled(value.to_owned(), theme.muted()),
    };
    let line = Line::from(vec![
        marker,
        Span::styled(format!("{label:<label_width$}"), label_style),
        value_span,
    ]);
    if selected {
        line.style(theme.hover())
    } else {
        line
    }
}

fn hint_for(item: Item, editing: bool) -> &'static str {
    if editing {
        return "Enter to save · Esc to cancel";
    }
    match (item, item.kind()) {
        (Item::Accent, _) => "Enter to edit · leave it empty to use the theme's accent",
        (Item::Username, _) => "Enter to edit · used the next time you log in",
        (Item::AddShare, _) => "Enter, then type a folder path such as ~/Music",
        (Item::Rescan, _) => "Enter to scan the shared folders again",
        (Item::CheckPort, _) => "Enter to check whether other users can reach the listen port",
        (Item::SharedFolder(_), _) => "x to stop sharing this folder",
        (Item::ThisComputer, _) => "Enter to restart Seek on this computer",
        (Item::Server(_), _) => "Enter to restart Seek attached to this server · x to forget it",
        (Item::AddServer, _) => "Enter, then type an address and access token, or a pairing link",
        (Item::UploadLimit | Item::DownloadLimit, _) => {
            "Enter to edit · leave it empty for no limit"
        }
        (_, Kind::Text) => "Enter to edit",
        (_, Kind::Switch) => "Space to switch on or off",
        (_, Kind::Choice) => "← → to choose",
        (_, Kind::Disabled) => {
            "The terminal sets its own font size; this only affects the desktop app"
        }
        (_, Kind::Button) => "",
    }
}
