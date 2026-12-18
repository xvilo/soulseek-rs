//! The resolved theme from `slsk-config`, converted into the colours and
//! sizes GPUI draws with.

use gpui::{Hsla, Pixels, Rgba, px};
use slsk_config::resolved::ResolvedTheme;
use slsk_config::theme::Color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub background: Hsla,
    pub sidebar: Hsla,
    pub surface: Hsla,
    pub surface_hover: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub selection: Hsla,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSizes {
    pub small: Pixels,
    pub body: Pixels,
    pub large: Pixels,
    pub title: Pixels,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeekTheme {
    pub id: String,
    pub colors: Colors,
    pub text: TextSizes,
    pub unit: Pixels,
    pub row_height: Pixels,
    pub gap: Pixels,
    pub radius: Pixels,
    pub is_dark: bool,
    pub reduce_motion: bool,
}

const BASE_TEXT: TextSizes = TextSizes {
    small: px(12.0),
    body: px(14.0),
    large: px(16.0),
    title: px(20.0),
};

pub fn hsla(color: Color) -> Hsla {
    Rgba {
        r: f32::from(color.r) / 255.0,
        g: f32::from(color.g) / 255.0,
        b: f32::from(color.b) / 255.0,
        a: 1.0,
    }
    .into()
}

impl SeekTheme {
    pub fn from_resolved(resolved: &ResolvedTheme) -> Self {
        let palette = &resolved.palette;
        let colors = Colors {
            background: hsla(palette.background),
            sidebar: hsla(palette.sidebar),
            surface: hsla(palette.surface),
            surface_hover: hsla(palette.surface_hover),
            border: hsla(palette.border),
            text: hsla(palette.text),
            text_muted: hsla(palette.text_muted),
            accent: hsla(palette.accent),
            accent_text: hsla(palette.accent_text),
            success: hsla(palette.success),
            warning: hsla(palette.warning),
            danger: hsla(palette.danger),
            selection: hsla(palette.selection),
        };
        let scale = resolved.font_scale;
        let spacing = resolved.spacing;
        Self {
            id: resolved.id.clone(),
            colors,
            text: TextSizes {
                small: BASE_TEXT.small * scale,
                body: BASE_TEXT.body * scale,
                large: BASE_TEXT.large * scale,
                title: BASE_TEXT.title * scale,
            },
            unit: px(spacing.unit),
            // Rows grow with the text so a larger font scale never clips them.
            row_height: px(spacing.row_height) * scale,
            gap: px(spacing.gap),
            radius: px(spacing.unit + 2.0),
            is_dark: colors.background.l < 0.5,
            reduce_motion: resolved.reduce_motion,
        }
    }
}

#[cfg(test)]
mod tests {
    use slsk_config::settings::{Appearance, Density};
    use slsk_config::theme::ThemeLibrary;

    use super::*;

    fn resolve(appearance: &Appearance) -> SeekTheme {
        let (library, _) = ThemeLibrary::load(std::path::Path::new("/nonexistent"));
        SeekTheme::from_resolved(&ResolvedTheme::resolve(&library, appearance))
    }

    #[test]
    fn colours_convert_exactly() {
        let color = Color::parse("#5865f2").unwrap();
        assert_eq!(hsla(color), Hsla::from(gpui::rgb(0x0058_65f2)));
    }

    #[test]
    fn dark_theme_maps_every_token() {
        let theme = resolve(&Appearance::default());
        assert_eq!(theme.id, "dark");
        assert_eq!(theme.colors.background, Hsla::from(gpui::rgb(0x0031_3338)));
        assert_eq!(theme.colors.accent, Hsla::from(gpui::rgb(0x0058_65f2)));
        assert_eq!(theme.colors.selection, Hsla::from(gpui::rgb(0x0040_4249)));
        assert!(theme.is_dark);
    }

    #[test]
    fn light_theme_is_not_dark() {
        let theme = resolve(&Appearance {
            theme: "light".into(),
            ..Appearance::default()
        });
        assert!(!theme.is_dark);
    }

    #[test]
    fn font_scale_multiplies_text_and_row_height() {
        let normal = resolve(&Appearance::default());
        let large = resolve(&Appearance {
            font_scale: 1.5,
            ..Appearance::default()
        });
        assert_eq!(normal.text.body, px(14.0));
        assert_eq!(large.text.body, px(21.0));
        assert_eq!(large.text.small, normal.text.small * 1.5);
        assert_eq!(large.row_height, normal.row_height * 1.5);
    }

    #[test]
    fn density_sets_spacing() {
        let compact = resolve(&Appearance {
            density: Density::Compact,
            ..Appearance::default()
        });
        let roomy = resolve(&Appearance {
            density: Density::Roomy,
            ..Appearance::default()
        });
        assert_eq!(
            (compact.unit, compact.row_height, compact.gap),
            (px(4.0), px(28.0), px(6.0))
        );
        assert_eq!(
            (roomy.unit, roomy.row_height, roomy.gap),
            (px(8.0), px(42.0), px(14.0))
        );
    }

    #[test]
    fn reduce_motion_is_carried_over() {
        let theme = resolve(&Appearance {
            reduce_motion: true,
            ..Appearance::default()
        });
        assert!(theme.reduce_motion);
    }
}
