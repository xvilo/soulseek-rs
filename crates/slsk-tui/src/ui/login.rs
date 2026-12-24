use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};
use slsk_core::api::ConnectionState;

use crate::app::App;
use crate::screens::login::LoginFocus;
use crate::widgets::input::{self, InputLook};
use crate::widgets::text_field::TextField;

const CARD_WIDTH: u16 = 52;
const CARD_HEIGHT: u16 = 19;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let card = centered(area, CARD_WIDTH, CARD_HEIGHT);
    frame.render_widget(Block::new().style(theme.surface()), card);
    let inner = Rect {
        x: card.x + 3,
        y: card.y + 1,
        width: card.width.saturating_sub(6),
        height: card.height.saturating_sub(2),
    };
    let [
        title,
        subtitle,
        _,
        user_label,
        user_field,
        _,
        pass_label,
        pass_field,
        _,
        remember,
        _,
        button,
        _,
        server,
        status,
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
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(2),
    ])
    .areas(inner);

    frame.render_widget(
        Paragraph::new(Line::styled(
            "Seek",
            theme.accent().add_modifier(Modifier::BOLD),
        ))
        .centered(),
        title,
    );
    frame.render_widget(
        Paragraph::new(Line::styled(
            "Log in to the Soulseek network",
            theme.muted(),
        ))
        .centered(),
        subtitle,
    );

    let form = &app.login;
    label(frame, user_label, "Username", app);
    field(
        frame,
        user_field,
        &form.username,
        false,
        form.focus == LoginFocus::Username,
        app,
    );
    label(frame, pass_label, "Password", app);
    field(
        frame,
        pass_field,
        &form.password,
        true,
        form.focus == LoginFocus::Password,
        app,
    );

    let check = if form.remember { "[x]" } else { "[ ]" };
    let remember_style = if form.focus == LoginFocus::Remember {
        theme.accent().add_modifier(Modifier::BOLD)
    } else {
        theme.text()
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(check, remember_style),
            Span::styled(" Remember password", remember_style),
        ])),
        remember,
    );

    let button_style = if form.focus == LoginFocus::Connect {
        theme.on_accent()
    } else {
        theme.hover().patch(theme.text())
    };
    let button_area = centered(button, 14, 1);
    frame.render_widget(
        Paragraph::new("Log in").centered().style(button_style),
        button_area,
    );

    let server_style = if form.focus == LoginFocus::Server {
        theme.accent().add_modifier(Modifier::BOLD)
    } else {
        theme.muted()
    };
    frame.render_widget(
        Paragraph::new(Line::styled("Connect to a server…", server_style)).centered(),
        server,
    );

    let below_card = Rect {
        y: card.bottom() + 1,
        height: 1,
        ..card
    };
    if below_card.bottom() <= area.bottom() {
        frame.render_widget(
            Paragraph::new(Line::styled(
                "Tab moves between fields · Ctrl+C to quit",
                theme.muted(),
            ))
            .centered(),
            below_card,
        );
    }

    if let Some((text, style)) = status_line(app) {
        frame.render_widget(
            Paragraph::new(Line::styled(text, style))
                .centered()
                .wrap(Wrap { trim: true }),
            status,
        );
    }
}

fn status_line(app: &App) -> Option<(String, Style)> {
    let theme = &app.theme;
    if let Some(error) = &app.login.error {
        return Some((error.clone(), theme.danger()));
    }
    if app.state.logged_in_elsewhere {
        return Some((
            "Your account logged in from somewhere else.".into(),
            theme.warning(),
        ));
    }
    match &app.state.connection {
        ConnectionState::Connecting => Some(("Connecting…".into(), theme.muted())),
        ConnectionState::Reconnecting {
            retry_in_secs,
            reason,
        } => Some((
            format!("{reason}. Retrying in {retry_in_secs} s."),
            theme.warning(),
        )),
        ConnectionState::Disconnected {
            reason: Some(reason),
        } => Some((reason.clone(), theme.danger())),
        ConnectionState::Disconnected { reason: None } => app.unreachable.as_ref().map(|name| {
            (
                format!("{name} can't be reached, so Seek runs on this computer."),
                theme.warning(),
            )
        }),
        ConnectionState::LoggedIn { .. } => None,
    }
}

pub(super) fn label(frame: &mut Frame, area: Rect, text: &str, app: &App) {
    frame.render_widget(Paragraph::new(Line::styled(text, app.theme.muted())), area);
}

pub(super) fn field(
    frame: &mut Frame,
    area: Rect,
    field: &TextField,
    masked: bool,
    focused: bool,
    app: &App,
) {
    let theme = &app.theme;
    let style = if focused {
        theme.base().patch(theme.text())
    } else {
        theme.hover().patch(theme.text())
    };
    let look = InputLook {
        style,
        placeholder: "",
        placeholder_style: theme.muted(),
        focused,
        masked,
    };
    input::draw(frame, area, field, &look);
}

pub(super) fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}
