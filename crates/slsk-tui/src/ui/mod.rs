//! Drawing. Every function here reads the `App` and paints a frame; none of
//! them change what the app does.

mod browse;
mod chat;
mod login;
mod overlay;
mod rooms;
mod search;
mod sidebar;
mod status_bar;
mod toast;
mod transfers;
mod users;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph};

use crate::app::App;
use crate::screens::Section;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(Block::new().style(app.theme.base()), area);
    if app.showing_login() {
        login::draw(frame, area, app);
    } else {
        let [body, status] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
        let [sidebar, main] =
            Layout::horizontal([Constraint::Length(sidebar::WIDTH), Constraint::Fill(1)])
                .areas(body);
        sidebar::draw(frame, sidebar, app);
        draw_section(frame, inset(main), app);
        status_bar::draw(frame, status, app);
    }
    toast::draw(frame, area, app);
    overlay::draw(frame, area, app);
}

fn draw_section(frame: &mut Frame, area: Rect, app: &mut App) {
    let area = Rect {
        y: area.y + 1,
        height: area.height.saturating_sub(1),
        ..area
    };
    match app.section {
        Section::Search => search::draw(frame, area, app),
        Section::Chat => chat::draw(frame, area, app),
        Section::Browse => browse::draw(frame, area, app),
        Section::Users => users::draw(frame, area, app),
        Section::Transfers => transfers::draw(frame, area, app),
        Section::Rooms => rooms::draw(frame, area, app),
        Section::Settings => frame.render_widget(
            Paragraph::new(Line::styled("Settings", app.theme.text())),
            area,
        ),
    }
}

/// The main pane keeps one column of air on each side, like a page margin.
fn inset(area: Rect) -> Rect {
    Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(2),
        ..area
    }
}
