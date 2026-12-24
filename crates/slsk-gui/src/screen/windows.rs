use super::{Access, ScreenReader, Screenshot};

pub struct Reader;

impl ScreenReader for Reader {
    fn access(&self) -> Access {
        Access::Ready
    }

    fn ask_permission(&self) {}

    /// A display that can't be read is left out as long as another can.
    fn capture(&self) -> Result<Vec<Screenshot>, String> {
        let displays = xcap::Monitor::all().map_err(|err| err.to_string())?;
        let mut screens = Vec::new();
        let mut failure = String::from("Windows reports no displays");
        for display in displays {
            match display.capture_image() {
                Ok(image) => {
                    let (width, height) = (image.width() as usize, image.height() as usize);
                    screens.extend(Screenshot::from_pixels(
                        width,
                        height,
                        width * 4,
                        (0, 2),
                        image.as_raw(),
                    ));
                }
                Err(err) => failure = err.to_string(),
            }
        }
        if screens.is_empty() {
            Err(failure)
        } else {
            Ok(screens)
        }
    }
}
