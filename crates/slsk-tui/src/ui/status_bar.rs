use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use slsk_core::api::{ConnectionState, Direction, PortStatus, TransferState};
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::format;

/// Connection state on the left, transfer speeds on the right. When the
/// terminal is narrow, the shares count goes first, then the port.
pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let (down, up) = speeds(app);
    let right = vec![
        Span::styled("↓ ", theme.success()),
        Span::styled(format::speed(down), theme.text()),
        Span::raw("  "),
        Span::styled("↑ ", theme.accent()),
        Span::styled(format::speed(up), theme.text()),
        Span::raw(" "),
    ];
    let (connection, connection_style) = connection(app);
    let (port, port_style) = port(app);
    let optional = [
        Span::styled(port, port_style),
        Span::styled(shares(app), theme.muted()),
    ];
    let mut left = vec![Span::raw(" "), Span::styled(connection, connection_style)];
    let width = usize::from(area.width);
    for segment in optional {
        let used = spans_width(&left) + spans_width(&right);
        if used + SEPARATOR.width() + segment.content.width() + 1 > width {
            break;
        }
        left.push(Span::styled(SEPARATOR, theme.border()));
        left.push(segment);
    }
    let used = spans_width(&left) + spans_width(&right);
    left.push(Span::raw(" ".repeat(width.saturating_sub(used))));
    left.extend(right);
    frame.render_widget(
        Paragraph::new(Line::from(left)).style(theme.surface()),
        area,
    );
}

const SEPARATOR: &str = "  │  ";

fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|span| span.content.width()).sum()
}

fn connection(app: &App) -> (String, Style) {
    let theme = &app.theme;
    match &app.state.connection {
        ConnectionState::LoggedIn { username, .. } => {
            (format!("● Online as {username}"), theme.success())
        }
        ConnectionState::Connecting => ("● Connecting…".into(), theme.warning()),
        ConnectionState::Reconnecting {
            retry_in_secs,
            reason,
        } => (
            format!("● {reason}, retrying in {retry_in_secs} s"),
            theme.warning(),
        ),
        ConnectionState::Disconnected { reason } => (
            format!(
                "● Offline{}",
                reason
                    .as_ref()
                    .map_or_else(String::new, |reason| format!(": {reason}"))
            ),
            theme.danger(),
        ),
    }
}

fn port(app: &App) -> (String, Style) {
    let theme = &app.theme;
    let listen_port = app
        .state
        .settings
        .as_ref()
        .map_or(slsk_config::settings::DEFAULT_LISTEN_PORT, |s| {
            s.network.listen_port
        });
    match &app.state.port {
        PortStatus::Unknown => (format!("Port {listen_port}"), theme.muted()),
        PortStatus::Mapped { external_port } => {
            (format!("Port {external_port} open"), theme.success())
        }
        PortStatus::Unmapped => (format!("Port {listen_port} not mapped"), theme.warning()),
        PortStatus::Failed { .. } => (format!("Port {listen_port} closed"), theme.danger()),
    }
}

fn shares(app: &App) -> String {
    match app.state.shared {
        Some((folders, files)) => format!(
            "{} folders · {} files shared",
            format::thousands(folders),
            format::thousands(files)
        ),
        None => "Shares not scanned".into(),
    }
}

fn speeds(app: &App) -> (u64, u64) {
    let mut down = 0;
    let mut up = 0;
    for transfer in app.state.transfers.values() {
        if let TransferState::InProgress { bytes_per_sec } = transfer.state {
            match transfer.direction {
                Direction::Download => down += bytes_per_sec,
                Direction::Upload => up += bytes_per_sec,
            }
        }
    }
    (down, up)
}
