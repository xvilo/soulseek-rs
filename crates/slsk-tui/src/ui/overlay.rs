use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};

use crate::app::{App, Overlay};
use crate::screens::{GLOBAL_KEYS, section_keys};

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    match app.overlay {
        None => {}
        Some(Overlay::Help) => help(frame, area, app),
        Some(Overlay::ConfirmQuit) => confirm_quit(frame, area, app),
    }
}

fn confirm_quit(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let count = app.active_transfer_count();
    let running = if count == 1 {
        "1 transfer is still running.".to_owned()
    } else {
        format!("{count} transfers are still running.")
    };
    let text = vec![
        Line::styled(running, theme.text()),
        Line::styled(
            "Quit anyway?  y quit · any other key cancels",
            theme.muted(),
        ),
    ];
    let box_area = centered(area, 50, 4);
    frame.render_widget(Clear, box_area);
    frame.render_widget(
        Paragraph::new(text).centered().block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(theme.warning())
                .title(" Quit Seek ")
                .style(theme.surface()),
        ),
        box_area,
    );
}

fn help(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let key_column = 14;
    let key_line = |key: &str, description: &str| {
        Line::from(vec![
            Span::styled(format!("  {key:<key_column$}"), theme.accent()),
            Span::styled(description.to_owned(), theme.text()),
        ])
    };
    let heading = |text: &str| {
        Line::styled(
            format!("  {text}"),
            theme.muted().add_modifier(Modifier::BOLD),
        )
    };
    let mut lines = vec![Line::default(), heading("Everywhere")];
    lines.extend(
        GLOBAL_KEYS
            .iter()
            .map(|(key, description)| key_line(key, description)),
    );
    let section_keys = section_keys(app.section);
    if !section_keys.is_empty() {
        lines.push(Line::default());
        lines.push(heading(app.section.title()));
        lines.extend(
            section_keys
                .iter()
                .map(|(key, description)| key_line(key, description)),
        );
    }
    lines.push(Line::default());
    lines.push(Line::styled("  Press any key to close", theme.muted()));
    let height = u16::try_from(lines.len() + 2).unwrap_or(u16::MAX);
    let box_area = centered(area, 64, height);
    frame.render_widget(Clear, box_area);
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(theme.border())
                .title(Span::styled(
                    " Keyboard shortcuts ",
                    theme.text().add_modifier(Modifier::BOLD),
                ))
                .style(theme.surface()),
        ),
        box_area,
    );
}

pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}
