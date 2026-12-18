//! The resolved theme from `slsk-config`, converted into the colours and
//! sizes GPUI draws with.

use gpui::{App, Hsla, Pixels, Rgba, px};
use gpui_base::{ReduceMotionPreference, set_reduce_motion_preference};
use gpui_component::theme::{Theme as ComponentTheme, ThemeMode};
use slsk_config::resolved::ResolvedTheme;
use slsk_config::settings::Appearance;
use slsk_config::theme::Color;
use slsk_config::theme::ThemeLibrary;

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
    /// The built-in Dark theme with default appearance, for windows shown
    /// before settings are loaded.
    pub fn default_dark() -> Self {
        let (library, _) = ThemeLibrary::load(std::path::Path::new(""));
        Self::from_resolved(&ResolvedTheme::resolve(&library, &Appearance::default()))
    }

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

/// gpui-component draws inputs, sliders and switches from its own global
/// theme, so our colours are copied into it whenever ours change.
pub fn apply_to_components(theme: &SeekTheme, cx: &mut App) {
    // Every GPUI and gpui-component animation checks this one flag. When the
    // setting is off, the macOS accessibility preference still applies.
    let motion = if theme.reduce_motion {
        ReduceMotionPreference::Reduce
    } else {
        ReduceMotionPreference::System
    };
    set_reduce_motion_preference(motion, cx);

    let mode = if theme.is_dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    // Switching mode reloads the stock colours, so it has to happen in its
    // own update before ours are written.
    if ComponentTheme::global(cx).mode != mode {
        ComponentTheme::change(mode, None, cx);
    }
    let c = theme.colors;
    ComponentTheme::update(cx, |target| {
        target.font_size = theme.text.body;
        target.radius = theme.radius;
        target.radius_lg = theme.radius * 1.5;
        target.shadow = false;
        let colors = &mut target.colors;
        colors.background = c.background;
        colors.foreground = c.text;
        colors.border = c.border;
        colors.input = c.border;
        colors.ring = c.accent;
        colors.caret = c.accent;
        colors.selection = c.selection;
        colors.primary = c.accent;
        colors.primary_hover = c.accent.opacity(0.9);
        colors.primary_active = c.accent.opacity(0.8);
        colors.primary_foreground = c.accent_text;
        colors.secondary = c.surface;
        colors.secondary_hover = c.surface_hover;
        colors.secondary_active = c.surface_hover;
        colors.secondary_foreground = c.text;
        colors.muted = c.surface;
        colors.muted_foreground = c.text_muted;
        colors.accent = c.surface_hover;
        colors.accent_foreground = c.text;
        colors.popover = c.surface;
        colors.popover_foreground = c.text;
        colors.list_hover = c.surface_hover;
        colors.list_active = c.selection;
        colors.sidebar = c.sidebar;
        colors.sidebar_foreground = c.text;
        colors.slider_bar = c.accent;
        colors.slider_thumb = c.accent_text;
        colors.switch = c.surface_hover;
        colors.switch_thumb = c.text;
        colors.progress_bar = c.accent;
        colors.success = c.success;
        colors.warning = c.warning;
        colors.danger = c.danger;
        colors.scrollbar_thumb = c.text_muted.opacity(0.4);
        colors.scrollbar_thumb_hover = c.text_muted.opacity(0.6);
    });
}

#[cfg(test)]
mod tests {
    use slsk_config::settings::Density;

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
