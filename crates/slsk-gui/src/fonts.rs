//! The bundled typefaces: IBM Plex Sans for the interface and its
//! condensed cut for table cells, so more columns fit in a narrow window.
//! Both are under the SIL Open Font License (`assets/fonts/OFL.txt`).

use std::borrow::Cow;

use gpui::App;
use slsk_config::settings::Font;

pub const SANS: &str = "IBM Plex Sans";
pub const CONDENSED: &str = "IBM Plex Sans Condensed";
/// GPUI's name for the platform's interface font.
pub const SYSTEM: &str = ".SystemUIFont";

const FILES: [&[u8]; 6] = [
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSansCondensed-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSansCondensed-Medium.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSansCondensed-SemiBold.ttf"),
];

/// A missing font only means the system font is drawn instead, so a
/// failure is reported and the app carries on.
pub fn register(cx: &mut App) {
    let fonts = FILES.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        eprintln!("Seek could not load its bundled fonts: {error:#}");
    }
}

/// The interface family and the one for table cells. "Other" with no name
/// typed yet keeps the bundled font, so the text never goes blank.
pub fn families(font: &Font) -> (String, String) {
    match font {
        Font::Custom(name) if name.trim().is_empty() => (SANS.to_owned(), CONDENSED.to_owned()),
        Font::Bundled => (SANS.to_owned(), CONDENSED.to_owned()),
        Font::System => (SYSTEM.to_owned(), SYSTEM.to_owned()),
        Font::Custom(name) => (name.clone(), name.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_names_its_families() {
        assert_eq!(
            families(&Font::Bundled),
            (SANS.to_owned(), CONDENSED.to_owned())
        );
        assert_eq!(
            families(&Font::System),
            (SYSTEM.to_owned(), SYSTEM.to_owned())
        );
        assert_eq!(
            families(&Font::Custom("Inter".into())),
            ("Inter".to_owned(), "Inter".to_owned())
        );
        assert_eq!(
            families(&Font::Custom(" ".into())),
            families(&Font::Bundled)
        );
    }
}
