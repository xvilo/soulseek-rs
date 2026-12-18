//! A theme combined with the user's appearance settings: what both
//! front-ends actually render with.

use crate::settings::{Appearance, Density};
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

    /// Blank lines between rows in the terminal UI, where a pixel gap is
    /// meaningless and only the roomiest setting can afford a whole line.
    #[must_use]
    pub fn row_gap_lines(self) -> u16 {
        match self {
            Self::Compact | Self::Cozy => 0,
            Self::Roomy => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTheme {
    pub id: String,
    pub palette: Palette,
    pub density: Density,
    pub spacing: Spacing,
    pub font_scale: f32,
    pub reduce_motion: bool,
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
        let mut palette = theme.palette;
        if let Some(accent) = appearance.accent {
            palette.accent = accent;
            palette.accent_text = readable_text_on(accent);
        }
        Self {
            id: theme.id.clone(),
            palette,
            density: appearance.density,
            spacing: appearance.density.spacing(),
            font_scale: appearance.font_scale,
            reduce_motion: appearance.reduce_motion,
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
    if relative_luminance(background) > 0.5 {
        BLACK
    } else {
        WHITE
    }
}

/// WCAG 2 relative luminance, from 0 (black) to 1 (white).
fn relative_luminance(color: Color) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Appearance, Density};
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
            assert_eq!(resolved.density.row_gap_lines(), gap_lines);
        }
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
