//! Turns the resolved theme tokens into ratatui styles.

use ratatui::style::{Color as TermColor, Modifier, Style};
use slsk_config::resolved::ResolvedTheme;
use slsk_config::theme::{Color, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    TrueColor,
    Ansi256,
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    palette: Palette,
    mode: ColorMode,
    pub row_gap: u16,
    pub reduce_motion: bool,
}

impl Theme {
    #[must_use]
    pub fn new(resolved: &ResolvedTheme, mode: ColorMode) -> Self {
        Self {
            palette: resolved.palette,
            mode,
            row_gap: resolved.spacing.row_gap_lines(),
            reduce_motion: resolved.reduce_motion,
        }
    }

    #[must_use]
    pub fn color(&self, color: Color) -> TermColor {
        match self.mode {
            ColorMode::TrueColor => TermColor::Rgb(color.r, color.g, color.b),
            ColorMode::Ansi256 => TermColor::Indexed(color.to_ansi256()),
        }
    }

    fn fg(&self, color: Color) -> Style {
        Style::new().fg(self.color(color))
    }

    #[must_use]
    pub fn base(&self) -> Style {
        self.fg(self.palette.text)
            .bg(self.color(self.palette.background))
    }

    #[must_use]
    pub fn sidebar(&self) -> Style {
        self.fg(self.palette.text)
            .bg(self.color(self.palette.sidebar))
    }

    #[must_use]
    pub fn surface(&self) -> Style {
        self.fg(self.palette.text)
            .bg(self.color(self.palette.surface))
    }

    #[must_use]
    pub fn text(&self) -> Style {
        self.fg(self.palette.text)
    }

    #[must_use]
    pub fn muted(&self) -> Style {
        self.fg(self.palette.text_muted)
    }

    #[must_use]
    pub fn border(&self) -> Style {
        self.fg(self.palette.border)
    }

    #[must_use]
    pub fn accent(&self) -> Style {
        self.fg(self.palette.accent)
    }

    /// Text drawn on an accent-coloured block: the active tab, badges.
    #[must_use]
    pub fn on_accent(&self) -> Style {
        self.fg(self.palette.accent_text)
            .bg(self.color(self.palette.accent))
            .add_modifier(Modifier::BOLD)
    }

    #[must_use]
    pub fn selected(&self) -> Style {
        self.fg(self.palette.text)
            .bg(self.color(self.palette.selection))
    }

    #[must_use]
    pub fn hover(&self) -> Style {
        Style::new().bg(self.color(self.palette.surface_hover))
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

#[cfg(test)]
mod tests {
    use slsk_config::settings::{Appearance, Density};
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
        assert_eq!(theme.sidebar().bg, Some(rgb(palette.sidebar)));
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
