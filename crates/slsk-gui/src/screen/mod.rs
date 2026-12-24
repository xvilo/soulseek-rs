//! Finding `seekd`'s pairing code on screen. Pictures of the screen stay in
//! memory, only for as long as it takes to look for a code in them.

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use slsk_core::remote::PairingLink;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Ready,
    /// The desktop asks the user before every picture.
    AsksEachTime,
    NeedsPermission,
    Unavailable,
}

/// Every call can block, so none belongs on the UI thread.
pub trait ScreenReader: Send + Sync {
    fn access(&self) -> Access;
    /// Has the system ask the user for permission, where it needs one.
    fn ask_permission(&self);
    fn capture(&self) -> Result<Vec<Screenshot>, String>;
}

#[must_use]
pub fn platform_reader() -> Arc<dyn ScreenReader> {
    #[cfg(target_os = "macos")]
    return Arc::new(macos::Reader);
    #[cfg(windows)]
    return Arc::new(windows::Reader);
    #[cfg(all(unix, not(target_os = "macos")))]
    return Arc::new(linux::Reader);
}

/// A greyscale picture, which is all reading a QR code takes.
pub struct Screenshot {
    width: usize,
    height: usize,
    luma: Vec<u8>,
}

impl Screenshot {
    /// From rows of four bytes per pixel, with any padding at their ends.
    /// `red` and `blue` are the places of those bytes in a pixel. `None`
    /// when there are fewer bytes than the size needs.
    #[must_use]
    pub fn from_pixels(
        width: usize,
        height: usize,
        bytes_per_row: usize,
        (red, blue): (usize, usize),
        pixels: &[u8],
    ) -> Option<Self> {
        if width == 0 || bytes_per_row < width * 4 || pixels.len() < bytes_per_row * height {
            return None;
        }
        let luma = pixels
            .chunks_exact(bytes_per_row)
            .take(height)
            .flat_map(|row| row[..width * 4].as_chunks::<4>().0)
            .map(|pixel| {
                let weighted = u16::from(pixel[red]) * 77
                    + u16::from(pixel[1]) * 150
                    + u16::from(pixel[blue]) * 29;
                weighted.to_be_bytes()[0]
            })
            .collect();
        Some(Self {
            width,
            height,
            luma,
        })
    }
}

/// The pairing links in QR codes on `screens`, each once. Other codes, and
/// ones that can't be read, don't count.
#[must_use]
pub fn pairing_links(screens: &[Screenshot]) -> Vec<PairingLink> {
    let mut links = Vec::new();
    for screen in screens {
        // `rqrr` asserts things about the codes it reads, and anything can
        // be on screen.
        let texts = catch_unwind(|| code_texts(screen)).unwrap_or_default();
        for text in texts {
            if let Ok(link) = PairingLink::parse(&text)
                && !links.contains(&link)
            {
                links.push(link);
            }
        }
    }
    links
}

fn code_texts(screen: &Screenshot) -> Vec<String> {
    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(screen.width, screen.height, |x, y| {
            screen.luma[y * screen.width + x]
        });
    image
        .detect_grids()
        .into_iter()
        .filter_map(|grid| {
            let decoded = catch_unwind(AssertUnwindSafe(|| grid.decode()));
            Some(decoded.ok()?.ok()?.1)
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod testing {
    use qrcode::{Color, QrCode};

    use super::Screenshot;

    /// A small screen with these QR codes side by side.
    pub(crate) fn screen_showing(codes: &[&str]) -> Screenshot {
        let mut screen = blank(300 * codes.len().max(1), 300);
        for (index, code) in codes.iter().enumerate() {
            draw(&mut screen, code, index * 300, 0, 4);
        }
        screen
    }

    pub(super) fn blank(width: usize, height: usize) -> Screenshot {
        Screenshot {
            width,
            height,
            luma: vec![40; width * height],
        }
    }

    /// Draws `text` as the web UI does: dark on a white card.
    pub(super) fn draw(screen: &mut Screenshot, text: &str, x: usize, y: usize, module: usize) {
        let code = QrCode::new(text).unwrap();
        let quiet = 4;
        let size = code.width() + 2 * quiet;
        let inside = |cell: usize| (quiet..quiet + code.width()).contains(&cell);
        for row in 0..size * module {
            for column in 0..size * module {
                let (cell_x, cell_y) = (column / module, row / module);
                let dark = inside(cell_x)
                    && inside(cell_y)
                    && code[(cell_x - quiet, cell_y - quiet)] == Color::Dark;
                screen.luma[(y + row) * screen.width + x + column] = if dark { 0 } else { 255 };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{blank, draw};
    use super::*;

    const HOME: &str = "seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=0123456789abcdef0123456789abcdef0123456789abcdef&name=Home";
    const NAS: &str = "seek://pair?url=ws%3A%2F%2Fnas.local%3A2280%2Fapi%2Fws&token=abc";

    struct Screen(Screenshot);

    impl Screen {
        fn new() -> Self {
            Self(blank(2560, 1440))
        }

        fn with(mut self, text: &str, x: usize, y: usize, module: usize) -> Self {
            draw(&mut self.0, text, x, y, module);
            self
        }

        fn links(self) -> Vec<String> {
            pairing_links(&[self.0])
                .iter()
                .map(PairingLink::to_link)
                .collect()
        }
    }

    #[test]
    fn a_pairing_code_is_found() {
        for module in [3, 6] {
            let screen = Screen::new().with(HOME, 1500, 600, module);
            assert_eq!(screen.links(), [HOME], "{module} pixels per module");
        }
    }

    #[test]
    fn other_codes_are_ignored() {
        let screen = Screen::new()
            .with("https://example.com/menu", 100, 100, 5)
            .with(HOME, 1200, 500, 4)
            .with("seek://pair?url=nonsense", 100, 900, 5);
        assert_eq!(screen.links(), [HOME]);
    }

    #[test]
    fn two_servers_are_both_found_and_a_repeat_once() {
        let screen = Screen::new()
            .with(HOME, 100, 100, 4)
            .with(NAS, 1200, 100, 4)
            .with(HOME, 100, 800, 4);
        let mut links = screen.links();
        links.sort();
        assert_eq!(links, [NAS, HOME]);
    }

    #[test]
    fn a_damaged_code_finds_nothing() {
        let mut screen = Screen::new().with(HOME, 1000, 500, 4);
        for y in 580..700 {
            screen.0.luma[y * 2560 + 1000..y * 2560 + 1300].fill(255);
        }
        assert_eq!(screen.links(), Vec::<String>::new());
        assert_eq!(Screen::new().links(), Vec::<String>::new());
    }

    #[test]
    fn pixels_become_grey_without_their_padding() {
        let bgra = [
            0, 0, 255, 255, 255, 255, 255, 255, 9, 9, //
            255, 0, 0, 255, 0, 0, 0, 255, 9, 9,
        ];
        let shot = Screenshot::from_pixels(2, 2, 10, (2, 0), &bgra).unwrap();
        assert_eq!(shot.luma, [76, 255, 28, 0]);
        assert!(Screenshot::from_pixels(2, 3, 10, (2, 0), &bgra).is_none());
        assert!(Screenshot::from_pixels(0, 2, 10, (2, 0), &bgra).is_none());
    }
}
