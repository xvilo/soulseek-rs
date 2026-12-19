//! The top line: the app name, one tab per section and the help key. The
//! same layout answers mouse clicks, so what you see is what you click.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::screens::Section;

pub const ROW: u16 = 0;
const BRAND: &str = " seek  ";
const HELP: &str = "? keys ";
const GAP: usize = 2;

struct Tab {
    section: Section,
    x: usize,
    title: String,
    badge: Option<String>,
}

impl Tab {
    fn width(&self) -> usize {
        self.title.width() + self.badge.as_ref().map_or(0, |badge| 1 + badge.width())
    }
}

/// Full titles when they fit; otherwise numbers, with the current section
/// still named so you know where you are.
fn tabs(app: &App, width: u16) -> Vec<Tab> {
    let full = place(app, false);
    let used = full.last().map_or(0, |tab| tab.x + tab.width()) + GAP + HELP.width();
    if used <= usize::from(width) {
        full
    } else {
        place(app, true)
    }
}

fn place(app: &App, compact: bool) -> Vec<Tab> {
    let mut x = BRAND.width();
    let mut placed = Vec::with_capacity(Section::ALL.len());
    for section in Section::ALL {
        let title = if compact && section != app.section {
            section.number().to_string()
        } else if compact {
            format!("{} {}", section.number(), section.title())
        } else {
            section.title().to_owned()
        };
        let tab = Tab {
            section,
            x,
            title,
            badge: app.badge(section).map(|count| count.to_string()),
        };
        x += tab.width() + GAP;
        placed.push(tab);
    }
    placed
}

/// The section whose tab covers `column`, for mouse clicks on the top line.
#[must_use]
pub fn section_at(app: &App, column: u16) -> Option<Section> {
    let column = usize::from(column);
    tabs(app, app.screen_width)
        .into_iter()
        .find(|tab| (tab.x..tab.x + tab.width()).contains(&column))
        .map(|tab| tab.section)
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let mut spans = vec![Span::styled(
        BRAND,
        theme.accent().add_modifier(Modifier::BOLD),
    )];
    let mut used = BRAND.width();
    for tab in tabs(app, area.width) {
        let style = if tab.section == app.section {
            theme
                .accent()
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            theme.muted()
        };
        spans.push(Span::styled(tab.title.clone(), style));
        if let Some(badge) = &tab.badge {
            spans.push(Span::styled(format!(" {badge}"), theme.accent()));
        }
        spans.push(Span::raw(" ".repeat(GAP)));
        used = tab.x + tab.width() + GAP;
    }
    let room = usize::from(area.width).saturating_sub(used);
    if room >= HELP.width() {
        spans.push(Span::raw(" ".repeat(room - HELP.width())));
        spans.push(Span::styled(HELP, theme.muted()));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(theme.chrome()),
        area,
    );
}
