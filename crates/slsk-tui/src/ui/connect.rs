use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use super::login::{centered, field, label};
use crate::app::App;
use crate::screens::connect::{ConnectFocus, ConnectForm, Place};

const CARD_WIDTH: u16 = 64;
/// Everything but the saved places.
const FORM_HEIGHT: u16 = 15;

pub fn draw(frame: &mut Frame, area: Rect, app: &App, form: &ConnectForm) {
    let theme = &app.theme;
    let places = u16::try_from(form.places.len()).unwrap_or(u16::MAX);
    // The heading above the places, and the line below them.
    let extra = if places == 0 {
        0
    } else {
        places.saturating_add(2)
    };
    let card = centered(area, CARD_WIDTH, FORM_HEIGHT.saturating_add(extra));
    frame.render_widget(Block::new().style(theme.surface()), card);
    let inner = Rect {
        x: card.x + 3,
        y: card.y + 1,
        width: card.width.saturating_sub(6),
        height: card.height.saturating_sub(2),
    };
    let [
        title,
        _,
        address_label,
        address,
        _,
        token_label,
        token,
        _,
        button,
        status,
        rest,
        hint,
    ] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    frame.render_widget(
        Paragraph::new(Line::styled(
            "Connect to a server",
            theme.accent().add_modifier(Modifier::BOLD),
        ))
        .centered(),
        title,
    );
    label(frame, address_label, "Address or pairing link", app);
    field(
        frame,
        address,
        &form.address,
        false,
        form.focus == ConnectFocus::Address,
        app,
    );
    label(frame, token_label, "Access token", app);
    field(
        frame,
        token,
        &form.token,
        true,
        form.focus == ConnectFocus::Token,
        app,
    );
    let style = if form.focus == ConnectFocus::Connect {
        theme.on_accent()
    } else {
        theme.hover().patch(theme.text())
    };
    frame.render_widget(
        Paragraph::new("Connect").centered().style(style),
        centered(button, 14, 1),
    );

    let message = match (&form.error, &form.trying) {
        (Some(error), _) => Line::styled(error.clone(), theme.danger()),
        (None, Some(_)) => Line::styled("Connecting…", theme.muted()),
        (None, None) => Line::default(),
    };
    frame.render_widget(
        Paragraph::new(message).centered().wrap(Wrap { trim: true }),
        status,
    );
    draw_places(frame, rest, app, form);
    frame.render_widget(
        Paragraph::new(Line::styled(
            "Tab moves · Enter chooses · Esc goes back",
            theme.muted(),
        ))
        .centered(),
        hint,
    );
}

/// Scrolls so the chosen place is in view in a short terminal.
fn draw_places(frame: &mut Frame, area: Rect, app: &App, form: &ConnectForm) {
    if form.places.is_empty() || area.height < 2 {
        return;
    }
    let theme = &app.theme;
    let chosen = match form.focus {
        ConnectFocus::Place(index) => Some(index),
        _ => None,
    };
    let visible = usize::from(area.height) - 1;
    let skipped = chosen.map_or(0, |index| (index + 1).saturating_sub(visible));
    let rows = form
        .places
        .iter()
        .enumerate()
        .skip(skipped)
        .take(visible)
        .map(|(index, place)| {
            let (name, url) = match place {
                Place::ThisComputer => ("This computer", ""),
                Place::Server(server) => (server.name.as_str(), server.url.as_str()),
            };
            let style = if chosen == Some(index) {
                theme.accent().add_modifier(Modifier::BOLD)
            } else {
                theme.text()
            };
            Line::from(vec![
                Span::styled(name.to_owned(), style),
                Span::styled(format!("  {url}"), theme.muted()),
            ])
        });
    let mut lines = vec![Line::styled("Or run Seek on", theme.muted())];
    lines.extend(rows);
    frame.render_widget(Paragraph::new(lines), area);
}
