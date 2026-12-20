//! An RGB colour, written as `#rrggbb` in settings and themes.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorError(pub String);

impl fmt::Display for ColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{}\" is not a colour; use the form #rrggbb", self.0)
    }
}

impl std::error::Error for ColorError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub fn parse(text: &str) -> Result<Self, ColorError> {
        let bad = || ColorError(text.to_owned());
        let hex = text.strip_prefix('#').ok_or_else(bad)?;
        if hex.len() != 6 || !hex.is_ascii() {
            return Err(bad());
        }
        let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
        Ok(Self {
            r: channel(0)?,
            g: channel(2)?,
            b: channel(4)?,
        })
    }

    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// The nearest colour in the xterm 256-colour palette, for terminals
    /// without truecolour. Indexes 0-15 are skipped because terminals
    /// remap them to their own scheme.
    #[must_use]
    pub fn to_ansi256(self) -> u8 {
        let (cube_index, cube_color) = self.nearest_cube_color();
        let (grey_index, grey_color) = self.nearest_grey();
        if self.distance_squared(grey_color) < self.distance_squared(cube_color) {
            grey_index
        } else {
            cube_index
        }
    }

    /// The same colour a third of the way round the colour wheel, made by
    /// rotating the channels. Lightness stays close, so contrast holds.
    #[must_use]
    pub fn rotated_hue(self) -> Self {
        Self {
            r: self.b,
            g: self.r,
            b: self.g,
        }
    }

    /// Moves `amount` of the way from this colour to `other`; an amount
    /// above 1 or below 0 overshoots, clamped at the channel limits.
    #[must_use]
    pub fn mix(self, other: Self, amount: f32) -> Self {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to the channel range first"
        )]
        let channel = |from: u8, to: u8| {
            let from = f32::from(from);
            (from + (f32::from(to) - from) * amount)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self {
            r: channel(self.r, other.r),
            g: channel(self.g, other.g),
            b: channel(self.b, other.b),
        }
    }

    /// WCAG 2 relative luminance, from 0 (black) to 1 (white).
    #[must_use]
    pub fn luminance(self) -> f64 {
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// The WCAG 2 contrast ratio between two colours, from 1 to 21.
    #[must_use]
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn nearest_cube_color(self) -> (u8, Self) {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let nearest_level = |channel: u8| -> u8 {
            let mut best = 0;
            for (index, level) in (0u8..).zip(LEVELS) {
                if level.abs_diff(channel) < LEVELS[usize::from(best)].abs_diff(channel) {
                    best = index;
                }
            }
            best
        };
        let (r, g, b) = (
            nearest_level(self.r),
            nearest_level(self.g),
            nearest_level(self.b),
        );
        let color = Self {
            r: LEVELS[usize::from(r)],
            g: LEVELS[usize::from(g)],
            b: LEVELS[usize::from(b)],
        };
        (16 + 36 * r + 6 * g + b, color)
    }

    /// The grey ramp at 232-255 runs from 8 to 238 in steps of 10.
    fn nearest_grey(self) -> (u8, Self) {
        let average = (u16::from(self.r) + u16::from(self.g) + u16::from(self.b)) / 3;
        let step = (average.saturating_sub(8) + 5) / 10;
        let step = u8::try_from(step.min(23)).unwrap_or(23);
        let level = 8 + 10 * step;
        (
            232 + step,
            Self {
                r: level,
                g: level,
                b: level,
            },
        )
    }

    fn distance_squared(self, other: Self) -> u32 {
        let channel = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
        channel(self.r, other.r) + channel(self.g, other.g) + channel(self.b, other.b)
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_serializes_as_hex() {
        let c = Color {
            r: 0xe8,
            g: 0x59,
            b: 0x0c,
        };
        assert_eq!(serde_json::to_string(&c).unwrap(), "\"#e8590c\"");
        assert_eq!(serde_json::from_str::<Color>("\"#e8590c\"").unwrap(), c);
        assert!(Color::parse("e8590c").is_err());
    }
}
