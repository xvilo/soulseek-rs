//! The bottom line: who you are, your port, live speeds with their trace
//! over the last minute, and the keys that matter on this screen.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use slsk_core::api::{ConnectionState, PortCheck, PortStatus};
use slsk_core::throughput::Speeds;
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::format;
use crate::screens::Section;
use crate::widgets::sparkline;

const WIDE: u16 = 120;

/// Pieces of the deck, kept in screen order. When space runs out, the ones
/// with the highest `drop_first` go first.
struct Piece {
    drop_first: u8,
    spans: Vec<Span<'static>>,
}

impl Piece {
    fn width(&self) -> usize {
        self.spans.iter().map(|span| span.content.width()).sum()
    }
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let trace_width = if area.width >= WIDE { 16 } else { 8 };
    let speeds = Speeds::of(&app.state.transfers);
    let downloads = app.throughput.downloads();
    let uploads = app.throughput.uploads();
    let peak = downloads.iter().chain(&uploads).copied().max().unwrap_or(0);
    let glyphs = theme.glyphs;

    let mut down = vec![Span::styled(
        format!("   {} {}", glyphs.down, format::speed(speeds.download)),
        theme.text(),
    )];
    let mut up = vec![Span::styled(
        format!("   {} {}", glyphs.up, format::speed(speeds.upload)),
        theme.text(),
    )];
    let mut down_trace = vec![Span::raw(" ")];
    down_trace.extend(sparkline::spans(
        &downloads,
        trace_width,
        peak,
        theme.accent(),
        theme,
    ));
    let mut up_trace = vec![Span::raw(" ")];
    up_trace.extend(sparkline::spans(
        &uploads,
        trace_width,
        peak,
        theme.upload(),
        theme,
    ));
    down.extend(down_trace);
    up.extend(up_trace);

    // The shares count is the least urgent; below the wide layout the
    // space goes to key hints instead.
    let shares = if area.width >= WIDE {
        shares(app)
    } else {
        Vec::new()
    };
    let pieces = vec![
        Piece {
            drop_first: 0,
            spans: connection(app),
        },
        Piece {
            drop_first: 3,
            spans: port(app),
        },
        Piece {
            drop_first: 5,
            spans: shares,
        },
        Piece {
            drop_first: 1,
            spans: down,
        },
        Piece {
            drop_first: 2,
            spans: up,
        },
    ];
    let line = fit(pieces, usize::from(area.width), |room| hints(app, room));
    frame.render_widget(Paragraph::new(line).style(theme.chrome()), area);
}

/// Drops pieces until the rest fit, then fills what is left with as many
/// key hints as fit, against the right edge.
fn fit(
    mut pieces: Vec<Piece>,
    width: usize,
    hints: impl FnOnce(usize) -> Vec<Span<'static>>,
) -> Line<'static> {
    while pieces.iter().map(Piece::width).sum::<usize>() > width {
        let Some(index) = pieces
            .iter()
            .enumerate()
            .max_by_key(|(_, piece)| piece.drop_first)
            .map(|(index, _)| index)
        else {
            break;
        };
        pieces.remove(index);
    }
    let used: usize = pieces.iter().map(Piece::width).sum();
    let hints = hints(width.saturating_sub(used));
    let hints_width: usize = hints.iter().map(|span| span.content.width()).sum();
    let mut spans: Vec<Span> = pieces.into_iter().flat_map(|piece| piece.spans).collect();
    spans.push(Span::raw(
        " ".repeat(width.saturating_sub(used + hints_width)),
    ));
    spans.extend(hints);
    Line::from(spans)
}

fn connection(app: &App) -> Vec<Span<'static>> {
    let theme = &app.theme;
    let dot = theme.glyphs.dot;
    let (dot_style, text): (Style, String) = match &app.state.connection {
        ConnectionState::LoggedIn { username, .. } => (theme.success(), username.clone()),
        ConnectionState::Connecting => (theme.warning(), "Connecting…".into()),
        ConnectionState::Reconnecting {
            retry_in_secs,
            reason,
        } => (
            theme.warning(),
            format!("{reason}, retrying in {retry_in_secs} s"),
        ),
        ConnectionState::Disconnected { reason } => (
            theme.danger(),
            reason.as_ref().map_or_else(
                || "Offline".to_owned(),
                |reason| format!("Offline: {reason}"),
            ),
        ),
    };
    vec![
        Span::styled(format!(" {dot} "), dot_style),
        Span::styled(text, theme.text()),
    ]
}

fn port(app: &App) -> Vec<Span<'static>> {
    let theme = &app.theme;
    let listen_port = app
        .state
        .settings
        .as_ref()
        .map_or(slsk_config::settings::DEFAULT_LISTEN_PORT, |s| {
            s.network.listen_port
        });
    let checked = match &app.state.port_check {
        Some(PortCheck::Checking) => Some((format!(":{listen_port}"), theme.muted())),
        Some(PortCheck::Open { port, .. }) => Some((format!(":{port} open"), theme.success())),
        Some(PortCheck::Closed { port, .. }) => Some((format!(":{port} closed"), theme.danger())),
        Some(PortCheck::Failed { .. }) | None => None,
    };
    let (text, style) = checked.unwrap_or_else(|| match &app.state.port {
        PortStatus::Unknown => (format!(":{listen_port}"), theme.muted()),
        PortStatus::Mapped { external_port } => (format!(":{external_port} open"), theme.success()),
        PortStatus::Unmapped => (format!(":{listen_port} not mapped"), theme.warning()),
        PortStatus::Failed { .. } => (format!(":{listen_port} closed"), theme.danger()),
    });
    vec![Span::styled(format!(" {text}"), style)]
}

fn shares(app: &App) -> Vec<Span<'static>> {
    let text = match app.state.shared {
        Some((_, files)) => format!("  {} files shared", format::thousands(files)),
        None => "  shares not scanned".into(),
    };
    vec![Span::styled(text, app.theme.muted())]
}

/// The keys used most on each screen, as many as fit in `room` columns;
/// `?` lists them all.
fn hints(app: &App, room: usize) -> Vec<Span<'static>> {
    let keys: &[(&str, &str)] = match app.section {
        Section::Search => &[("/", "search"), ("Enter", "get"), ("b", "browse")],
        Section::Transfers => &[("p", "pause"), ("r", "retry"), ("x", "remove")],
        Section::Browse => &[("/", "user"), ("Enter", "get"), ("Tab", "pane")],
        Section::Chat => &[("Enter", "write"), ("n", "new")],
        Section::Rooms => &[("Enter", "write"), ("j", "join")],
        Section::Users => &[("a", "add"), ("Enter", "message")],
        Section::Settings => &[("Enter", "edit"), ("← →", "choose")],
    };
    let theme = &app.theme;
    let mut spans = Vec::new();
    let mut used = 0;
    for (key, action) in keys {
        let width = 2 + key.width() + 1 + action.width();
        if used + width + 1 > room {
            break;
        }
        used += width;
        spans.push(Span::styled(format!("  {key}"), theme.text()));
        spans.push(Span::styled(format!(" {action}"), theme.muted()));
    }
    if !spans.is_empty() {
        spans.push(Span::raw(" "));
    }
    spans
}
