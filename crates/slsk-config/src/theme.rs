//! Themes: named sets of colours that both front-ends draw with.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ThemeError {
    #[error("could not read {}: {message}", file.display())]
    Io { file: PathBuf, message: String },
    #[error("{} is not a valid theme: {message}", file.display())]
    Parse { file: PathBuf, message: String },
    #[error("\"{0}\" is not a colour; use the form #rrggbb")]
    BadColor(String),
    #[error("{} extends unknown theme \"{parent}\"", file.display())]
    UnknownParent { file: PathBuf, parent: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub fn parse(text: &str) -> Result<Self, ThemeError> {
        let bad = || ThemeError::BadColor(text.to_owned());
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
    fn color_parses_hex_case_insensitively() {
        assert_eq!(
            Color::parse("#5865F2").unwrap(),
            Color {
                r: 0x58,
                g: 0x65,
                b: 0xf2
            }
        );
        assert_eq!(Color::parse("#5865f2").unwrap().to_hex(), "#5865f2");
    }

    #[test]
    fn color_rejects_bad_hex() {
        assert!(Color::parse("#12345").is_err());
        assert!(Color::parse("blue").is_err());
        assert!(Color::parse("#gggggg").is_err());
    }
}
