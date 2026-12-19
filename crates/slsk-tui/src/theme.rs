//! Turns the resolved theme tokens into ratatui styles.

use ratatui::style::{Color as TermColor, Modifier, Style};
use slsk_config::resolved::ResolvedTheme;
use slsk_config::settings::{Borders, Glyphs as GlyphSet, TerminalColors};
use slsk_config::theme::{Color, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    TrueColor,
    Ansi256,
    /// The terminal's own 16 colours and default background.
    Ansi16,
}

impl ColorMode {
    /// Terminals announce 24-bit colour through `COLORTERM`; anything else
    /// gets the 256-colour palette.
    #[must_use]
    pub fn detect(colorterm: Option<&str>) -> Self {
        match colorterm {
            Some("truecolor" | "24bit") => Self::TrueColor,
            _ => Self::Ansi256,
        }
    }

    /// The setting wins; `auto` keeps what the terminal announced.
    #[must_use]
    pub fn choose(setting: TerminalColors, detected: Self) -> Self {
        match setting {
            TerminalColors::Auto => detected,
            TerminalColors::Truecolor => Self::TrueColor,
            TerminalColors::Ansi256 => Self::Ansi256,
            TerminalColors::Terminal => Self::Ansi16,
        }
    }
}

/// The characters the UI draws with, so terminals with poor Unicode fonts
/// can fall back to plain ASCII.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyphs {
    /// Marks the row the cursor is on, so focus shows without colour.
    pub cursor: &'static str,
    pub open: &'static str,
    pub closed: &'static str,
    pub rule: &'static str,
    pub dot: &'static str,
    pub away: &'static str,
    pub offline: &'static str,
    pub down: &'static str,
    pub up: &'static str,
    pub failed: &'static str,
    pub paused: &'static str,
    /// Bar fills from one eighth to full.
    pub bar: [&'static str; 8],
    pub track: &'static str,
    /// Sparkline levels from lowest to highest.
    pub spark: [&'static str; 8],
}

impl Glyphs {
    pub const UNICODE: Self = Self {
        cursor: "▌",
        open: "▾",
        closed: "▸",
        rule: "─",
        dot: "●",
        away: "◐",
        offline: "○",
        down: "↓",
        up: "↑",
        failed: "✕",
        paused: "‖",
        bar: ["▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"],
        track: "▁",
        spark: ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"],
    };

    pub const ASCII: Self = Self {
        cursor: ">",
        open: "-",
        closed: "+",
        rule: "-",
        dot: "*",
        away: "~",
        offline: "o",
        down: "v",
        up: "^",
        failed: "x",
        paused: "=",
        bar: ["#", "#", "#", "#", "#", "#", "#", "#"],
        track: ".",
        spark: ["_", "_", ".", ".", "-", "-", "=", "#"],
    };

    #[must_use]
    pub fn of(set: GlyphSet) -> Self {
        match set {
            GlyphSet::Unicode => Self::UNICODE,
            GlyphSet::Ascii => Self::ASCII,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    palette: Palette,
    mode: ColorMode,
    pub row_gap: u16,
    pub reduce_motion: bool,
    pub glyphs: Glyphs,
    pub borders: Borders,
}

impl Theme {
    #[must_use]
    pub fn new(resolved: &ResolvedTheme, mode: ColorMode) -> Self {
        Self {
            palette: resolved.palette,
            mode,
            row_gap: resolved.spacing.row_gap_lines(),
            reduce_motion: resolved.reduce_motion,
            glyphs: Glyphs::of(resolved.terminal.glyphs),
            borders: resolved.terminal.borders,
        }
    }

    #[must_use]
    pub fn color(&self, color: Color) -> TermColor {
        match self.mode {
            ColorMode::TrueColor => TermColor::Rgb(color.r, color.g, color.b),
            ColorMode::Ansi256 => TermColor::Indexed(color.to_ansi256()),
            ColorMode::Ansi16 => ansi16(color),
        }
    }

    fn fg(&self, color: Color) -> Style {
        Style::new().fg(self.color(color))
    }

    fn bg(&self, color: Color) -> Style {
        if self.mode == ColorMode::Ansi16 {
            Style::new()
        } else {
            Style::new().bg(self.color(color))
        }
    }

    #[must_use]
    pub fn base(&self) -> Style {
        self.text().patch(self.bg(self.palette.background))
    }

    /// The top bar and the deck.
    #[must_use]
    pub fn chrome(&self) -> Style {
        self.text().patch(self.bg(self.palette.chrome))
    }

    #[must_use]
    pub fn surface(&self) -> Style {
        self.text().patch(self.bg(self.palette.surface))
    }

    #[must_use]
    pub fn text(&self) -> Style {
        if self.mode == ColorMode::Ansi16 {
            Style::new().fg(TermColor::Reset)
        } else {
            self.fg(self.palette.text)
        }
    }

    #[must_use]
    pub fn muted(&self) -> Style {
        if self.mode == ColorMode::Ansi16 {
            Style::new().fg(TermColor::DarkGray)
        } else {
            self.fg(self.palette.text_muted)
        }
    }

    #[must_use]
    pub fn border(&self) -> Style {
        if self.mode == ColorMode::Ansi16 {
            Style::new().fg(TermColor::DarkGray)
        } else {
            self.fg(self.palette.border)
        }
    }

    #[must_use]
    pub fn accent(&self) -> Style {
        self.fg(self.palette.accent)
    }

    #[must_use]
    pub fn upload(&self) -> Style {
        self.fg(self.palette.upload)
    }

    /// Text drawn on an accent-coloured block: the focused tab, badges.
    #[must_use]
    pub fn on_accent(&self) -> Style {
        let text = if self.mode == ColorMode::Ansi16 {
            TermColor::Black
        } else {
            self.color(self.palette.accent_text)
        };
        Style::new()
            .fg(text)
            .bg(self.color(self.palette.accent))
            .add_modifier(Modifier::BOLD)
    }

    /// Sixteen-colour terminals have no spare grey for the selection, so it
    /// is drawn reversed there.
    #[must_use]
    pub fn selected(&self) -> Style {
        if self.mode == ColorMode::Ansi16 {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            self.fg(self.palette.text)
                .bg(self.color(self.palette.selection))
        }
    }

    #[must_use]
    pub fn hover(&self) -> Style {
        self.bg(self.palette.surface_hover)
    }

    #[must_use]
    pub fn success(&self) -> Style {
        self.fg(self.palette.success)
    }

    #[must_use]
    pub fn warning(&self) -> Style {
        self.fg(self.palette.warning)
    }

    #[must_use]
    pub fn danger(&self) -> Style {
        self.fg(self.palette.danger)
    }

    /// A stable colour per username, so the same person always looks the
    /// same in chat. Only tokens that read well on the background are used.
    #[must_use]
    pub fn username(&self, name: &str) -> Style {
        let choices = [
            self.palette.accent,
            self.palette.success,
            self.palette.warning,
            self.palette.danger,
            self.palette.text,
        ];
        let hash = name.bytes().fold(0usize, |hash, byte| {
            hash.wrapping_mul(31).wrapping_add(usize::from(byte))
        });
        self.fg(choices[hash % choices.len()])
            .add_modifier(Modifier::BOLD)
    }
}

/// The nearest of the six ANSI hues, or the terminal's default for greys.
/// Matching by hue keeps an amber accent yellow and a teal one cyan in any
/// terminal scheme.
fn ansi16(color: Color) -> TermColor {
    let (red, green, blue) = (i16::from(color.r), i16::from(color.g), i16::from(color.b));
    let max = red.max(green).max(blue);
    let chroma = max - red.min(green).min(blue);
    if chroma < 48 {
        return TermColor::Reset;
    }
    let sector = if max == red {
        f32::from(green - blue) / f32::from(chroma)
    } else if max == green {
        f32::from(blue - red) / f32::from(chroma) + 2.0
    } else {
        f32::from(red - green) / f32::from(chroma) + 4.0
    };
    let hue = (sector * 60.0).rem_euclid(360.0);
    let hues = [
        (0.0, TermColor::Red),
        (60.0, TermColor::Yellow),
        (120.0, TermColor::Green),
        (180.0, TermColor::Cyan),
        (240.0, TermColor::Blue),
        (300.0, TermColor::Magenta),
        (360.0, TermColor::Red),
    ];
    hues.iter()
        .min_by(|(a, _), (b, _)| (a - hue).abs().total_cmp(&(b - hue).abs()))
        .map_or(TermColor::Reset, |(_, color)| *color)
}

#[cfg(test)]
mod tests {
    use slsk_config::settings::{Appearance, Density, Terminal};
    use slsk_config::theme::ThemeLibrary;

    use super::*;

    fn resolved(appearance: &Appearance) -> ResolvedTheme {
        let dir = tempfile::tempdir().unwrap();
        let (library, _) = ThemeLibrary::load(dir.path());
        ResolvedTheme::resolve(&library, appearance)
    }

    #[test]
    fn colorterm_decides_the_mode() {
        assert_eq!(ColorMode::detect(Some("truecolor")), ColorMode::TrueColor);
        assert_eq!(ColorMode::detect(Some("24bit")), ColorMode::TrueColor);
        assert_eq!(ColorMode::detect(Some("")), ColorMode::Ansi256);
        assert_eq!(ColorMode::detect(None), ColorMode::Ansi256);
    }

    #[test]
    fn the_colour_setting_overrides_detection() {
        let detected = ColorMode::Ansi256;
        let cases = [
            (TerminalColors::Auto, ColorMode::Ansi256),
            (TerminalColors::Truecolor, ColorMode::TrueColor),
            (TerminalColors::Ansi256, ColorMode::Ansi256),
            (TerminalColors::Terminal, ColorMode::Ansi16),
        ];
        for (setting, expected) in cases {
            assert_eq!(ColorMode::choose(setting, detected), expected);
        }
    }

    #[test]
    fn ansi16_keeps_the_terminal_background_and_matches_hues() {
        let resolved = resolved(&Appearance::default());
        let theme = Theme::new(&resolved, ColorMode::Ansi16);
        assert_eq!(theme.base().bg, None);
        assert_eq!(theme.chrome().bg, None);
        assert_eq!(theme.text().fg, Some(TermColor::Reset));
        assert_eq!(theme.accent().fg, Some(TermColor::Yellow));
        assert_eq!(theme.upload().fg, Some(TermColor::Cyan));
        assert_eq!(theme.success().fg, Some(TermColor::Green));
        assert_eq!(theme.danger().fg, Some(TermColor::Red));
        assert!(theme.selected().add_modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn ascii_glyphs_are_plain_ascii() {
        let appearance = Appearance {
            terminal: Terminal {
                glyphs: GlyphSet::Ascii,
                ..Terminal::default()
            },
            ..Appearance::default()
        };
        let glyphs = Theme::new(&resolved(&appearance), ColorMode::TrueColor).glyphs;
        let all = [
            glyphs.cursor,
            glyphs.open,
            glyphs.closed,
            glyphs.rule,
            glyphs.dot,
            glyphs.away,
            glyphs.offline,
            glyphs.down,
            glyphs.up,
            glyphs.failed,
            glyphs.paused,
            glyphs.track,
        ]
        .into_iter()
        .chain(glyphs.bar)
        .chain(glyphs.spark);
        for glyph in all {
            assert!(glyph.is_ascii(), "{glyph}");
        }
    }

    #[test]
    fn truecolor_keeps_exact_rgb() {
        let resolved = resolved(&Appearance::default());
        let theme = Theme::new(&resolved, ColorMode::TrueColor);
        let accent = resolved.palette.accent;
        assert_eq!(
            theme.accent().fg,
            Some(TermColor::Rgb(accent.r, accent.g, accent.b))
        );
    }

    #[test]
    fn ansi256_uses_nearest_palette_index() {
        let resolved = resolved(&Appearance::default());
        let theme = Theme::new(&resolved, ColorMode::Ansi256);
        let palette = resolved.palette;
        assert_eq!(
            theme.base(),
            Style::new()
                .fg(TermColor::Indexed(palette.text.to_ansi256()))
                .bg(TermColor::Indexed(palette.background.to_ansi256()))
        );
        assert_eq!(
            theme.selected().bg,
            Some(TermColor::Indexed(palette.selection.to_ansi256()))
        );
    }

    #[test]
    fn tokens_map_to_their_styles() {
        let resolved = resolved(&Appearance::default());
        let theme = Theme::new(&resolved, ColorMode::TrueColor);
        let palette = resolved.palette;
        let rgb = |color: Color| TermColor::Rgb(color.r, color.g, color.b);
        assert_eq!(theme.chrome().bg, Some(rgb(palette.chrome)));
        assert_eq!(theme.upload().fg, Some(rgb(palette.upload)));
        assert_eq!(theme.surface().bg, Some(rgb(palette.surface)));
        assert_eq!(theme.muted().fg, Some(rgb(palette.text_muted)));
        assert_eq!(theme.border().fg, Some(rgb(palette.border)));
        assert_eq!(theme.on_accent().fg, Some(rgb(palette.accent_text)));
        assert_eq!(theme.on_accent().bg, Some(rgb(palette.accent)));
        assert_eq!(theme.success().fg, Some(rgb(palette.success)));
        assert_eq!(theme.warning().fg, Some(rgb(palette.warning)));
        assert_eq!(theme.danger().fg, Some(rgb(palette.danger)));
        assert_eq!(theme.hover().bg, Some(rgb(palette.surface_hover)));
    }

    #[test]
    fn accent_override_reaches_the_styles() {
        let accent = Color::parse("#e8590c").unwrap();
        let appearance = Appearance {
            accent: Some(accent),
            ..Appearance::default()
        };
        let theme = Theme::new(&resolved(&appearance), ColorMode::TrueColor);
        assert_eq!(theme.accent().fg, Some(TermColor::Rgb(0xe8, 0x59, 0x0c)));
    }

    #[test]
    fn roomy_density_adds_a_row_gap() {
        let roomy = Appearance {
            density: Density::Roomy,
            ..Appearance::default()
        };
        assert_eq!(
            Theme::new(&resolved(&roomy), ColorMode::TrueColor).row_gap,
            1
        );
        let cozy = Appearance::default();
        assert_eq!(
            Theme::new(&resolved(&cozy), ColorMode::TrueColor).row_gap,
            0
        );
    }

    #[test]
    fn username_colour_is_stable() {
        let theme = Theme::new(&resolved(&Appearance::default()), ColorMode::TrueColor);
        assert_eq!(theme.username("alice"), theme.username("alice"));
    }
}
