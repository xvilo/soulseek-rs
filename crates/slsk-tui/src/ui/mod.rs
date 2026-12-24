//! Drawing. Every function here reads the `App` and paints a frame; none of
//! them change what the app does.

mod browse;
mod chat;
mod connect;
mod deck;
mod login;
mod overlay;
mod rooms;
mod search;
mod settings;
pub(crate) mod tabs;
mod toast;
mod transfers;
mod users;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::{Block, BorderType};
use slsk_config::settings::Borders;

use crate::app::App;
use crate::screens::Section;
use crate::widgets::chrome;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(Block::new().style(app.theme.base()), area);
    if let Some(form) = &app.connect {
        connect::draw(frame, area, app, form);
    } else if app.showing_login() {
        login::draw(frame, area, app);
    } else {
        app.screen_width = area.width;
        let [top, body, rule, bottom] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(u16::from(app.theme.borders == Borders::Rules)),
            Constraint::Length(1),
        ])
        .areas(area);
        tabs::draw(frame, top, app);
        let body = if app.theme.borders == Borders::Boxes {
            let block = Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(app.theme.border());
            let inner = block.inner(body);
            frame.render_widget(block, body);
            inner
        } else {
            body
        };
        draw_section(frame, inset(body), app);
        chrome::rule(frame, rule, &app.theme);
        deck::draw(frame, bottom, app);
    }
    toast::draw(frame, area, app);
    overlay::draw(frame, area, app);
}

fn draw_section(frame: &mut Frame, area: Rect, app: &mut App) {
    match app.section {
        Section::Search => search::draw(frame, area, app),
        Section::Chat => chat::draw(frame, area, app),
        Section::Browse => browse::draw(frame, area, app),
        Section::Users => users::draw(frame, area, app),
        Section::Transfers => transfers::draw(frame, area, app),
        Section::Rooms => rooms::draw(frame, area, app),
        Section::Settings => settings::draw(frame, area, app),
    }
}

/// One column of air on the right; the left column holds the cursor mark.
fn inset(area: Rect) -> Rect {
    Rect {
        width: area.width.saturating_sub(1),
        ..area
    }
}
