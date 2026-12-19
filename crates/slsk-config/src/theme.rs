//! Themes: named sets of colours that both front-ends draw with.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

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

/// The colour tokens every theme defines. These are the whole contract
/// between theme files and the two front-ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub background: Color,
    /// The strips around the content: the top bar, the deck and list panes.
    pub chrome: Color,
    pub surface: Color,
    pub surface_hover: Color,
    pub border: Color,
    pub text: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_text: Color,
    /// Uploads, so they read apart from downloads, which use the accent.
    pub upload: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub selection: Color,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// The file stem, lowercased. Settings refer to themes by this.
    pub id: String,
    pub name: String,
    pub palette: Palette,
    pub builtin: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    name: String,
    extends: Option<String>,
    #[serde(default)]
    colors: PartialPalette,
}

/// Unknown keys are rejected so a misspelt token is reported instead of
/// silently falling back to the parent's colour.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartialPalette {
    background: Option<Color>,
    /// Themes written before the redesign call this `sidebar`.
    #[serde(alias = "sidebar")]
    chrome: Option<Color>,
    surface: Option<Color>,
    surface_hover: Option<Color>,
    border: Option<Color>,
    text: Option<Color>,
    text_muted: Option<Color>,
    accent: Option<Color>,
    accent_text: Option<Color>,
    upload: Option<Color>,
    success: Option<Color>,
    warning: Option<Color>,
    danger: Option<Color>,
    selection: Option<Color>,
}

impl PartialPalette {
    fn fill_from(self, base: &Palette) -> Palette {
        Palette {
            background: self.background.unwrap_or(base.background),
            chrome: self.chrome.unwrap_or(base.chrome),
            surface: self.surface.unwrap_or(base.surface),
            surface_hover: self.surface_hover.unwrap_or(base.surface_hover),
            border: self.border.unwrap_or(base.border),
            text: self.text.unwrap_or(base.text),
            text_muted: self.text_muted.unwrap_or(base.text_muted),
            accent: self.accent.unwrap_or(base.accent),
            accent_text: self.accent_text.unwrap_or(base.accent_text),
            upload: self.upload.unwrap_or(base.upload),
            success: self.success.unwrap_or(base.success),
            warning: self.warning.unwrap_or(base.warning),
            danger: self.danger.unwrap_or(base.danger),
            selection: self.selection.unwrap_or(base.selection),
        }
    }

    /// `upload` came after the first 13 tokens, so a complete theme may
    /// leave it out; it then gets the accent with its hue rotated.
    fn complete(self) -> Option<Palette> {
        let accent = self.accent?;
        Some(Palette {
            background: self.background?,
            chrome: self.chrome?,
            surface: self.surface?,
            surface_hover: self.surface_hover?,
            border: self.border?,
            text: self.text?,
            text_muted: self.text_muted?,
            accent,
            accent_text: self.accent_text?,
            upload: self.upload.unwrap_or_else(|| accent.rotated_hue()),
            success: self.success?,
            warning: self.warning?,
            danger: self.danger?,
            selection: self.selection?,
        })
    }
}

const DEFAULT_PARENT: &str = "dark";

const BUILTIN_FILES: [(&str, &str); 5] = [
    ("dark.toml", include_str!("../themes/dark.toml")),
    ("light.toml", include_str!("../themes/light.toml")),
    ("midnight.toml", include_str!("../themes/midnight.toml")),
    ("ocean.toml", include_str!("../themes/ocean.toml")),
    ("classic.toml", include_str!("../themes/classic.toml")),
];

/// Parses a theme file. Missing tokens come from the theme named in
/// `extends`, or from Dark; `parents` holds the themes that may be named.
pub(crate) fn parse_theme(
    file: &Path,
    text: &str,
    parents: &[Theme],
    builtin: bool,
) -> Result<Theme, ThemeError> {
    let parse_error = |message: String| ThemeError::Parse {
        file: file.to_path_buf(),
        message,
    };
    let theme_file: ThemeFile = toml::from_str(text).map_err(|err| parse_error(err.to_string()))?;
    let id = theme_id(file);
    let parent_id = theme_file.extends.as_deref().unwrap_or(DEFAULT_PARENT);
    let parent = parents.iter().find(|theme| theme.id == parent_id);
    let palette = match (parent, &theme_file.extends) {
        (Some(parent), _) => theme_file.colors.fill_from(&parent.palette),
        (None, Some(missing)) => {
            return Err(ThemeError::UnknownParent {
                file: file.to_path_buf(),
                parent: missing.clone(),
            });
        }
        (None, None) => theme_file
            .colors
            .complete()
            .ok_or_else(|| parse_error("some colours are missing".into()))?,
    };
    Ok(Theme {
        id,
        name: theme_file.name,
        palette,
        builtin,
    })
}

fn theme_id(file: &Path) -> String {
    file.file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().to_lowercase())
}

/// The themes shipped inside the binary. `dark` and `light` are Deck and
/// Sleeve; `classic` keeps the colours Seek had before them.
///
/// # Panics
///
/// Only if a shipped theme file is broken, which `all_builtins_load` catches.
#[must_use]
pub fn builtin_themes() -> Vec<Theme> {
    let mut themes: Vec<Theme> = Vec::with_capacity(BUILTIN_FILES.len());
    for (file_name, text) in BUILTIN_FILES {
        let theme = parse_theme(Path::new(file_name), text, &themes, true)
            .unwrap_or_else(|err| panic!("built-in theme is broken: {err}"));
        themes.push(theme);
    }
    themes
}

#[derive(Debug, Clone)]
pub struct ThemeLibrary {
    themes: Vec<Theme>,
}

impl ThemeLibrary {
    /// Loads the built-in themes plus every `*.toml` file in `themes_dir`.
    /// A user theme with a built-in's id replaces it. Files that fail to load
    /// are skipped and returned as errors so the others still work.
    #[must_use]
    pub fn load(themes_dir: &Path) -> (Self, Vec<ThemeError>) {
        let builtins = builtin_themes();
        let mut themes = builtins.clone();
        let mut errors = Vec::new();

        for file in theme_files(themes_dir, &mut errors) {
            let loaded = std::fs::read_to_string(&file)
                .map_err(|err| ThemeError::Io {
                    file: file.clone(),
                    message: err.to_string(),
                })
                .and_then(|text| parse_theme(&file, &text, &builtins, false));
            match loaded {
                Ok(theme) => match themes.iter_mut().find(|known| known.id == theme.id) {
                    Some(known) => *known = theme,
                    None => themes.push(theme),
                },
                Err(err) => errors.push(err),
            }
        }
        (Self { themes }, errors)
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Theme> {
        self.themes.iter().find(|theme| theme.id == id)
    }

    #[must_use]
    pub fn ids(&self) -> Vec<&str> {
        self.themes.iter().map(|theme| theme.id.as_str()).collect()
    }

    #[must_use]
    pub fn themes(&self) -> &[Theme] {
        &self.themes
    }
}

fn theme_files(themes_dir: &Path, errors: &mut Vec<ThemeError>) -> Vec<PathBuf> {
    let entries = match std::fs::read_dir(themes_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            errors.push(ThemeError::Io {
                file: themes_dir.to_path_buf(),
                message: err.to_string(),
            });
            return Vec::new();
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    files.sort();
    files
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

    fn write_theme(dir: &Path, file_name: &str, text: &str) {
        std::fs::write(dir.join(file_name), text).unwrap();
    }

    fn builtin(id: &str) -> Theme {
        builtin_themes()
            .into_iter()
            .find(|theme| theme.id == id)
            .unwrap()
    }

    #[test]
    fn all_builtins_load() {
        let ids: Vec<String> = builtin_themes().into_iter().map(|theme| theme.id).collect();
        assert_eq!(ids, ["dark", "light", "midnight", "ocean", "classic"]);
        assert!(builtin_themes().iter().all(|theme| theme.builtin));
    }

    #[test]
    fn builtin_extends_fills_missing_tokens() {
        let midnight = builtin("midnight");
        assert_eq!(midnight.name, "Midnight");
        assert_eq!(
            midnight.palette.background,
            Color::parse("#000000").unwrap()
        );
        assert_eq!(midnight.palette.danger, builtin("dark").palette.danger);
    }

    #[test]
    fn partial_theme_extends_builtin() {
        let dir = tempfile::tempdir().unwrap();
        write_theme(
            dir.path(),
            "Sunny.toml",
            "name = \"Sunny\"\nextends = \"light\"\n[colors]\naccent = \"#ff8800\"\n",
        );
        let (library, errors) = ThemeLibrary::load(dir.path());
        assert_eq!(errors, []);
        let sunny = library.get("sunny").unwrap();
        assert!(!sunny.builtin);
        assert_eq!(sunny.palette.accent, Color::parse("#ff8800").unwrap());
        assert_eq!(
            sunny.palette.background,
            builtin("light").palette.background
        );
    }

    #[test]
    fn theme_without_extends_fills_from_dark() {
        let dir = tempfile::tempdir().unwrap();
        write_theme(
            dir.path(),
            "plain.toml",
            "name = \"Plain\"\n[colors]\ntext = \"#eeeeee\"\n",
        );
        let (library, _) = ThemeLibrary::load(dir.path());
        let plain = library.get("plain").unwrap();
        assert_eq!(plain.palette.text, Color::parse("#eeeeee").unwrap());
        assert_eq!(plain.palette.chrome, builtin("dark").palette.chrome);
    }

    #[test]
    fn bad_user_theme_is_reported_and_skipped() {
        let dir = tempfile::tempdir().unwrap();
        write_theme(
            dir.path(),
            "good.toml",
            "name = \"Good\"\n[colors]\naccent = \"#123456\"\n",
        );
        write_theme(
            dir.path(),
            "bad.toml",
            "name = \"Bad\"\n[colors]\naccent = \"blue\"\n",
        );
        let (library, errors) = ThemeLibrary::load(dir.path());
        assert_eq!(library.ids().len(), 6);
        assert!(library.get("good").is_some());
        assert_eq!(errors.len(), 1);
        assert!(errors[0].to_string().contains("bad.toml"), "{}", errors[0]);
    }

    #[test]
    fn unknown_parent_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        write_theme(
            dir.path(),
            "orphan.toml",
            "name = \"Orphan\"\nextends = \"nope\"\n",
        );
        let (library, errors) = ThemeLibrary::load(dir.path());
        assert!(library.get("orphan").is_none());
        assert_eq!(
            errors,
            [ThemeError::UnknownParent {
                file: dir.path().join("orphan.toml"),
                parent: "nope".into()
            }]
        );
    }

    #[test]
    fn user_theme_overrides_builtin_with_same_id() {
        let dir = tempfile::tempdir().unwrap();
        write_theme(
            dir.path(),
            "Dark.toml",
            "name = \"My Dark\"\n[colors]\nbackground = \"#111111\"\n",
        );
        let (library, errors) = ThemeLibrary::load(dir.path());
        assert_eq!(errors, []);
        assert_eq!(
            library.ids(),
            ["dark", "light", "midnight", "ocean", "classic"]
        );
        let dark = library.get("dark").unwrap();
        assert_eq!(dark.name, "My Dark");
        assert!(!dark.builtin);
        assert_eq!(dark.palette.background, Color::parse("#111111").unwrap());
        assert_eq!(dark.palette.accent, builtin("dark").palette.accent);
    }

    #[test]
    fn missing_themes_dir_gives_builtins() {
        let dir = tempfile::tempdir().unwrap();
        let (library, errors) = ThemeLibrary::load(&dir.path().join("absent"));
        assert_eq!(errors, []);
        assert_eq!(
            library.ids(),
            ["dark", "light", "midnight", "ocean", "classic"]
        );
    }

    #[test]
    fn old_theme_with_sidebar_key_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        write_theme(
            dir.path(),
            "old.toml",
            "name = \"Old\"\nextends = \"dark\"\n[colors]\nsidebar = \"#101010\"\n",
        );
        let (library, errors) = ThemeLibrary::load(dir.path());
        assert_eq!(errors, []);
        let old = library.get("old").unwrap();
        assert_eq!(old.palette.chrome, Color::parse("#101010").unwrap());
        assert_eq!(old.palette.upload, builtin("dark").palette.upload);
    }

    #[test]
    fn chrome_key_sets_chrome() {
        let dir = tempfile::tempdir().unwrap();
        write_theme(
            dir.path(),
            "new.toml",
            "name = \"New\"\n[colors]\nchrome = \"#202020\"\nupload = \"#00ff00\"\n",
        );
        let (library, errors) = ThemeLibrary::load(dir.path());
        assert_eq!(errors, []);
        let new = library.get("new").unwrap();
        assert_eq!(new.palette.chrome, Color::parse("#202020").unwrap());
        assert_eq!(new.palette.upload, Color::parse("#00ff00").unwrap());
    }

    #[test]
    fn complete_theme_without_upload_derives_one_from_its_accent() {
        let text = include_str!("../themes/classic.toml").replace("upload = \"#3ba3d4\"\n", "");
        assert!(!text.contains("upload"));
        let theme = parse_theme(Path::new("x.toml"), &text, &[], false).unwrap();
        assert_ne!(theme.palette.upload, theme.palette.accent);
        assert_ne!(theme.palette.upload, theme.palette.background);
    }

    #[test]
    fn classic_keeps_the_original_surfaces() {
        let classic = builtin("classic");
        assert_eq!(classic.palette.background, Color::parse("#313338").unwrap());
        assert_eq!(classic.palette.surface, Color::parse("#383a40").unwrap());
    }

    /// Readers copy these examples, so they must keep parsing.
    #[test]
    fn doc_example_theme_parses() {
        let doc = include_str!("../../../docs/theming.md");
        let examples: Vec<&str> = doc
            .split("```toml\n")
            .skip(1)
            .filter_map(|rest| rest.split_once("```").map(|(block, _)| block))
            .filter(|block| block.contains("[colors]"))
            .collect();
        assert_eq!(
            examples.len(),
            2,
            "expected the extends and complete examples"
        );

        let file = Path::new("example.toml");
        for example in &examples {
            parse_theme(file, example, &builtin_themes(), false).unwrap();
        }
        let complete = examples
            .iter()
            .find(|block| block.contains("Forest"))
            .unwrap();
        let no_parents = [];
        parse_theme(file, complete, &no_parents, false)
            .expect("the complete example must set all 13 tokens");
    }
}
