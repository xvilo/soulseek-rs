//! Pairing an app with this seekd: the link, as a QR code for a phone to
//! scan, either in the terminal or as SVG for the web UI.

use qrcode::QrCode;
use qrcode::render::{svg, unicode};

#[must_use]
pub fn qr_svg(link: &str) -> Option<String> {
    let code = QrCode::new(link.as_bytes()).ok()?;
    Some(
        code.render::<svg::Color<'_>>()
            .min_dimensions(240, 240)
            .quiet_zone(true)
            .build(),
    )
}

/// Two rows of modules per line, so the code stays square in a terminal.
#[must_use]
pub fn qr_text(link: &str) -> Option<String> {
    let code = QrCode::new(link.as_bytes()).ok()?;
    Some(
        code.render::<unicode::Dense1x2>()
            .dark_color(unicode::Dense1x2::Light)
            .light_color(unicode::Dense1x2::Dark)
            .quiet_zone(true)
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_become_qr_codes() {
        let link = "seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(qr_svg(link).unwrap().starts_with("<?xml"));
        assert!(qr_text(link).unwrap().lines().count() > 10);
    }
}
