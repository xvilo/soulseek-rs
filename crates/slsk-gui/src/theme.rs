//! The resolved theme from `slsk-config`, converted into the colours and
//! sizes GPUI draws with.

use gpui::{App, FontFeatures, Hsla, Pixels, Rgba, SharedString, hsla as gpui_hsla, px};
use gpui_base::{ReduceMotionPreference, set_reduce_motion_preference};
use gpui_component::theme::{Theme as ComponentTheme, ThemeMode};
use slsk_config::resolved::ResolvedTheme;
use slsk_config::settings::Appearance;
use slsk_config::theme::Color;
use slsk_config::theme::ThemeLibrary;

use crate::fonts;
use crate::model::chat::name_hue;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub background: Hsla,
    pub chrome: Hsla,
    pub surface: Hsla,
    pub surface_hover: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub upload: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub selection: Hsla,
    /// The fill behind a selected row in a list: a faint wash of the accent
    /// over the chrome, so the accent marker beside it carries the emphasis.
    pub selected_row: Hsla,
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
    pub font: SharedString,
    /// For table cells; the condensed cut of the interface font.
    pub table_font: SharedString,
}

const BASE_TEXT: TextSizes = TextSizes {
    small: px(12.0),
    body: px(14.0),
    large: px(16.0),
    title: px(20.0),
};

const SELECTED_ROW_TINT: f32 = 0.12;

/// `top` laid over `bottom` at `amount` opacity, as one opaque colour, so
/// its contrast with text can be measured.
fn mix(bottom: Hsla, top: Hsla, amount: f32) -> Hsla {
    let (b, t) = (bottom.to_rgb(), top.to_rgb());
    let channel = |b: f32, t: f32| b + (t - b) * amount;
    Rgba {
        r: channel(b.r, t.r),
        g: channel(b.g, t.g),
        b: channel(b.b, t.b),
        a: 1.0,
    }
    .into()
}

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
            chrome: hsla(palette.chrome),
            surface: hsla(palette.surface),
            surface_hover: hsla(palette.surface_hover),
            border: hsla(palette.border),
            text: hsla(palette.text),
            text_muted: hsla(palette.text_muted),
            accent: hsla(palette.accent),
            accent_text: hsla(palette.accent_text),
            upload: hsla(palette.upload),
            success: hsla(palette.success),
            warning: hsla(palette.warning),
            danger: hsla(palette.danger),
            selection: hsla(palette.selection),
            selected_row: mix(
                hsla(palette.chrome),
                hsla(palette.accent),
                SELECTED_ROW_TINT,
            ),
        };
        let scale = resolved.font_scale;
        let spacing = resolved.spacing;
        let (font, table_font) = fonts::families(&resolved.font);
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
            radius: px(resolved.radius),
            is_dark: colors.background.l < 0.5,
            reduce_motion: resolved.reduce_motion,
            font: font.into(),
            table_font: table_font.into(),
        }
    }

    /// A stable colour per username, readable on every surface a name is
    /// drawn on.
    pub fn name_color(&self, name: &str) -> Hsla {
        self.readable_hue(name_hue(name))
    }

    /// Starts from a soft tint and moves it toward white on dark themes or
    /// black on light ones until it reaches AA contrast on all grounds.
    fn readable_hue(&self, hue: f32) -> Hsla {
        let c = self.colors;
        let grounds = [
            c.background,
            c.chrome,
            c.surface,
            c.selection,
            c.selected_row,
        ];
        let (mut lightness, step) = if self.is_dark {
            (0.70, 0.02)
        } else {
            (0.40, -0.02)
        };
        loop {
            let color = gpui_hsla(hue, 0.55, lightness, 1.0);
            let readable = grounds.iter().all(|ground| contrast(color, *ground) >= 4.5);
            if readable || !(0.04..=0.96).contains(&lightness) {
                return color;
            }
            lightness += step;
        }
    }

    /// Digits of equal width, so sizes and speeds line up in columns.
    pub fn tabular_figures() -> FontFeatures {
        FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
    }
}

/// gpui-component draws inputs, sliders and switches from its own global
/// theme, so our colours are copied into it whenever ours change.
fn luminance(color: Hsla) -> f32 {
    let rgb = color.to_rgb();
    let channel = |value: f32| {
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
}

/// The WCAG contrast ratio, from 1 to 21.
fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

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
        target.font_family = theme.font.clone();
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
        colors.sidebar = c.chrome;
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
        assert_eq!(theme.colors.background, Hsla::from(gpui::rgb(0x001c_1b18)));
        assert_eq!(theme.colors.accent, Hsla::from(gpui::rgb(0x00f2_b33d)));
        assert_eq!(theme.colors.selection, Hsla::from(gpui::rgb(0x0055_441d)));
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
    fn corners_and_font_come_from_the_appearance() {
        use slsk_config::settings::{Corners, Font};
        let theme = resolve(&Appearance {
            corners: Corners::Round,
            font: Font::System,
            ..Appearance::default()
        });
        assert_eq!(theme.radius, px(10.0));
        assert_eq!(theme.font.as_ref(), fonts::SYSTEM);
        let bundled = resolve(&Appearance::default());
        assert_eq!(bundled.font.as_ref(), fonts::SANS);
        assert_eq!(bundled.table_font.as_ref(), fonts::CONDENSED);
    }

    #[test]
    fn name_colours_are_stable() {
        let theme = resolve(&Appearance::default());
        assert_eq!(theme.name_color("amy"), theme.name_color("amy"));
        assert_ne!(theme.name_color("amy"), theme.name_color("bob"));
    }

    #[test]
    fn every_name_colour_meets_aa_in_every_builtin_theme() {
        use slsk_config::settings::Contrast;
        let mut failures = Vec::new();
        for id in ["dark", "light", "midnight", "ocean", "classic"] {
            for level in [Contrast::Soft, Contrast::Standard, Contrast::High] {
                let theme = resolve(&Appearance {
                    theme: id.into(),
                    contrast: level,
                    ..Appearance::default()
                });
                let c = theme.colors;
                for degrees in (0..360).step_by(5) {
                    #[allow(clippy::cast_precision_loss, reason = "whole degrees")]
                    let color = theme.readable_hue(degrees as f32 / 360.0);
                    for ground in [
                        c.background,
                        c.chrome,
                        c.surface,
                        c.selection,
                        c.selected_row,
                    ] {
                        let ratio = contrast(color, ground);
                        if ratio < 4.5 {
                            failures.push(format!("{id} {level:?} hue {degrees}: {ratio:.2}"));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn selected_rows_are_a_faint_tint_that_text_stays_readable_on() {
        use slsk_config::settings::Contrast;
        let mut failures = Vec::new();
        for id in ["dark", "light", "midnight", "ocean", "classic"] {
            for level in [Contrast::Soft, Contrast::Standard, Contrast::High] {
                let c = resolve(&Appearance {
                    theme: id.into(),
                    contrast: level,
                    ..Appearance::default()
                })
                .colors;
                let ratio = contrast(c.text, c.selected_row);
                if ratio < 4.5 {
                    failures.push(format!("{id} {level:?}: text {ratio:.2}"));
                }
                let lift = contrast(c.selected_row, c.chrome);
                // Visible on its own, yet well short of the old solid fill
                // (about 1.7 in the Deck theme).
                if !(1.1..=1.4).contains(&lift) {
                    failures.push(format!("{id} {level:?}: lift {lift:.2}"));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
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
