//! A theme combined with the user's appearance settings: what both
//! front-ends actually render with.

use crate::settings::{Appearance, Contrast, Corners, Density, Font, Terminal};
use crate::theme::{Color, Palette, ThemeLibrary};

/// Sizes in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    pub unit: f32,
    pub row_height: f32,
    pub gap: f32,
}

impl Density {
    #[must_use]
    pub fn spacing(self) -> Spacing {
        let (unit, row_height, gap) = match self {
            Self::Compact => (4.0, 28.0, 6.0),
            Self::Cozy => (6.0, 34.0, 10.0),
            Self::Roomy => (8.0, 42.0, 14.0),
        };
        Spacing {
            unit,
            row_height,
            gap,
        }
    }
}

impl Spacing {
    /// Blank lines between rows in the terminal UI. A terminal line is about
    /// 14 px tall, so only a gap that large is worth a whole blank line.
    #[must_use]
    pub fn row_gap_lines(&self) -> u16 {
        u16::from(self.gap >= 14.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTheme {
    pub id: String,
    pub palette: Palette,
    pub spacing: Spacing,
    pub font_scale: f32,
    pub reduce_motion: bool,
    /// Corner radius in logical pixels.
    pub radius: f32,
    pub font: Font,
    pub terminal: Terminal,
}

impl Corners {
    #[must_use]
    pub fn radius(self) -> f32 {
        match self {
            Self::Square => 2.0,
            Self::Soft => 6.0,
            Self::Round => 10.0,
        }
    }
}

impl Contrast {
    /// Spreads or narrows the steps between the background and the colours
    /// drawn on it. Soft never touches text, so it can't break legibility.
    #[must_use]
    pub fn apply(self, palette: Palette) -> Palette {
        let (step, muted_toward_text) = match self {
            Self::Soft => (0.6, 0.0),
            Self::Standard => return palette,
            Self::High => (1.6, 0.4),
        };
        let bg = palette.background;
        let spread = |color: Color| bg.mix(color, step);
        let extreme = if bg.luminance() < 0.5 { WHITE } else { BLACK };
        let text = if self == Self::High {
            palette.text.mix(extreme, 0.5)
        } else {
            palette.text
        };
        Palette {
            chrome: spread(palette.chrome),
            surface: spread(palette.surface),
            surface_hover: spread(palette.surface_hover),
            border: spread(palette.border),
            selection: spread(palette.selection),
            text,
            text_muted: palette.text_muted.mix(text, muted_toward_text),
            ..palette
        }
    }
}

const FALLBACK_THEME: &str = "dark";

impl ResolvedTheme {
    /// # Panics
    ///
    /// Never in practice: the library always holds a theme with id `dark`.
    #[must_use]
    pub fn resolve(library: &ThemeLibrary, appearance: &Appearance) -> Self {
        let theme = library
            .get(&appearance.theme)
            .or_else(|| library.get(FALLBACK_THEME))
            .expect("the theme library always contains dark");
        let mut palette = appearance.contrast.apply(theme.palette);
        if let Some(accent) = appearance.accent {
            palette.accent = accent;
            palette.accent_text = readable_text_on(accent);
        }
        Self {
            id: theme.id.clone(),
            palette,
            spacing: appearance.density.spacing(),
            font_scale: appearance.font_scale,
            reduce_motion: appearance.reduce_motion,
            radius: appearance.corners.radius(),
            font: appearance.font.clone(),
            terminal: appearance.terminal,
        }
    }
}

const BLACK: Color = Color { r: 0, g: 0, b: 0 };
const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
};

fn readable_text_on(background: Color) -> Color {
    if background.luminance() > 0.5 {
        BLACK
    } else {
        WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Appearance, Contrast, Corners, Density, Font, Terminal};
    use crate::theme::{Color, ThemeLibrary};

    fn library() -> ThemeLibrary {
        let dir = tempfile::tempdir().unwrap();
        ThemeLibrary::load(dir.path()).0
    }

    #[test]
    fn unknown_theme_falls_back_to_dark() {
        let library = library();
        let appearance = Appearance {
            theme: "no-such-theme".into(),
            ..Appearance::default()
        };
        let resolved = ResolvedTheme::resolve(&library, &appearance);
        assert_eq!(resolved.id, "dark");
        assert_eq!(resolved.palette, library.get("dark").unwrap().palette);
    }

    #[test]
    fn named_theme_is_used() {
        let library = library();
        let appearance = Appearance {
            theme: "ocean".into(),
            font_scale: 1.25,
            reduce_motion: true,
            ..Appearance::default()
        };
        let resolved = ResolvedTheme::resolve(&library, &appearance);
        assert_eq!(resolved.id, "ocean");
        assert_eq!(resolved.palette, library.get("ocean").unwrap().palette);
        assert!((resolved.font_scale - 1.25).abs() < f32::EPSILON);
        assert!(resolved.reduce_motion);
    }

    #[test]
    fn accent_override_sets_contrasting_text() {
        let library = library();
        let black = Color { r: 0, g: 0, b: 0 };
        let white = Color {
            r: 255,
            g: 255,
            b: 255,
        };
        for (accent, expected_text) in [("#f0e130", black), ("#202060", white)] {
            let accent = Color::parse(accent).unwrap();
            let appearance = Appearance {
                accent: Some(accent),
                ..Appearance::default()
            };
            let resolved = ResolvedTheme::resolve(&library, &appearance);
            assert_eq!(resolved.palette.accent, accent);
            assert_eq!(resolved.palette.accent_text, expected_text, "{accent}");
        }
    }

    #[test]
    fn density_sets_spacing() {
        let library = library();
        let cases = [
            (Density::Compact, (4.0, 28.0, 6.0), 0),
            (Density::Cozy, (6.0, 34.0, 10.0), 0),
            (Density::Roomy, (8.0, 42.0, 14.0), 1),
        ];
        for (density, (unit, row_height, gap), gap_lines) in cases {
            let appearance = Appearance {
                density,
                ..Appearance::default()
            };
            let resolved = ResolvedTheme::resolve(&library, &appearance);
            assert_eq!(
                resolved.spacing,
                Spacing {
                    unit,
                    row_height,
                    gap
                }
            );
            assert_eq!(resolved.spacing.row_gap_lines(), gap_lines);
        }
    }

    fn resolve(theme: &str, contrast: Contrast) -> ResolvedTheme {
        let appearance = Appearance {
            theme: theme.into(),
            contrast,
            ..Appearance::default()
        };
        ResolvedTheme::resolve(&library(), &appearance)
    }

    const CONTRASTS: [Contrast; 3] = [Contrast::Soft, Contrast::Standard, Contrast::High];

    /// Text needs 4.5:1 and coloured marks 3:1 (WCAG 2.1 AA, 1.4.3 and
    /// 1.4.11) on every surface they are drawn on, in every contrast level.
    #[test]
    fn every_builtin_theme_meets_aa_contrast() {
        let library = library();
        let mut failures = Vec::new();
        for theme in library.themes() {
            for contrast in CONTRASTS {
                let p = resolve(&theme.id, contrast).palette;
                let case = format!("{} {contrast:?}", theme.id);
                let grounds = [
                    ("background", p.background),
                    ("chrome", p.chrome),
                    ("surface", p.surface),
                    ("selection", p.selection),
                ];
                for (ground, color) in grounds {
                    let ratio = p.text.contrast(color);
                    if ratio < 4.5 {
                        failures.push(format!("{case}: text on {ground} is {ratio:.2}"));
                    }
                }
                for (ground, color) in &grounds[..3] {
                    let ratio = p.text_muted.contrast(*color);
                    if ratio < 4.5 {
                        failures.push(format!("{case}: muted on {ground} is {ratio:.2}"));
                    }
                }
                let ratio = p.accent_text.contrast(p.accent);
                if ratio < 4.5 {
                    failures.push(format!("{case}: accent text is {ratio:.2}"));
                }
                // Both also colour text: the brand, lossless chips, speeds.
                for (name, color) in [("accent", p.accent), ("upload", p.upload)] {
                    for (ground, back) in &grounds[..3] {
                        let ratio = color.contrast(*back);
                        if ratio < 4.5 {
                            failures.push(format!("{case}: {name} text on {ground} is {ratio:.2}"));
                        }
                    }
                }
                let marks = [
                    ("success", p.success),
                    ("warning", p.warning),
                    ("danger", p.danger),
                ];
                for (name, color) in marks {
                    for (ground, back) in &grounds[..3] {
                        let ratio = color.contrast(*back);
                        if ratio < 3.0 {
                            failures.push(format!("{case}: {name} on {ground} is {ratio:.2}"));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// The terminal app tells panes and the selected row apart by these
    /// colours, so they must not collapse into one 256-colour index.
    #[test]
    fn builtin_neutrals_stay_apart_in_256_colours() {
        for theme in library().themes() {
            let p = theme.palette;
            let named = [
                ("background", p.background),
                ("chrome", p.chrome),
                ("surface", p.surface),
                ("selection", p.selection),
            ];
            for (i, (a, ca)) in named.iter().enumerate() {
                for (b, cb) in &named[i + 1..] {
                    assert_ne!(
                        ca.to_ansi256(),
                        cb.to_ansi256(),
                        "{}: {a} and {b}",
                        theme.id
                    );
                }
            }
        }
    }

    #[test]
    fn high_contrast_spreads_surfaces_and_lifts_muted_text() {
        let standard = resolve("dark", Contrast::Standard).palette;
        let high = resolve("dark", Contrast::High).palette;
        let bg = standard.background;
        assert!(high.surface.contrast(bg) > standard.surface.contrast(bg));
        assert!(high.text_muted.contrast(bg) > standard.text_muted.contrast(bg));
        assert_eq!(high.accent, standard.accent);
    }

    #[test]
    fn soft_contrast_narrows_surfaces_and_keeps_text() {
        let standard = resolve("dark", Contrast::Standard).palette;
        let soft = resolve("dark", Contrast::Soft).palette;
        let bg = standard.background;
        assert!(soft.surface.contrast(bg) < standard.surface.contrast(bg));
        assert_eq!(soft.text, standard.text);
        assert_eq!(soft.text_muted, standard.text_muted);
    }

    #[test]
    fn corners_set_the_radius() {
        let library = library();
        for (corners, radius) in [
            (Corners::Square, 2.0),
            (Corners::Soft, 6.0),
            (Corners::Round, 10.0),
        ] {
            let appearance = Appearance {
                corners,
                density: Density::Roomy,
                ..Appearance::default()
            };
            let resolved = ResolvedTheme::resolve(&library, &appearance);
            assert!((resolved.radius - radius).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn font_and_terminal_options_are_carried_over() {
        let appearance = Appearance {
            font: Font::Custom("Inter".into()),
            ..Appearance::default()
        };
        let resolved = ResolvedTheme::resolve(&library(), &appearance);
        assert_eq!(resolved.font, Font::Custom("Inter".into()));
        assert_eq!(resolved.terminal, Terminal::default());
    }

    #[test]
    fn ansi256_maps_pure_colors() {
        let cases = [
            ("#000000", 16),
            ("#ffffff", 231),
            ("#ff0000", 196),
            ("#808080", 244),
            ("#5865f2", 63),
        ];
        for (hex, index) in cases {
            assert_eq!(Color::parse(hex).unwrap().to_ansi256(), index, "{hex}");
        }
    }
}
