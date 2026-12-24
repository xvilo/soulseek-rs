use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGDataProvider, CGImage, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess,
    CGWindowImageOption, CGWindowListOption,
};

use super::{Access, ScreenReader, Screenshot};

pub struct Reader;

impl ScreenReader for Reader {
    fn access(&self) -> Access {
        if CGPreflightScreenCaptureAccess() {
            Access::Ready
        } else {
            Access::NeedsPermission
        }
    }

    fn ask_permission(&self) {
        CGRequestScreenCaptureAccess();
    }

    /// One picture of all displays together. `ScreenCaptureKit`, which
    /// replaces this call, needs macOS 12.3 and Seek runs on 11.
    fn capture(&self) -> Result<Vec<Screenshot>, String> {
        #[allow(deprecated)]
        let image = objc2_core_graphics::CGWindowListCreateImage(
            everything(),
            CGWindowListOption::OptionOnScreenOnly,
            0,
            CGWindowImageOption::BestResolution,
        );
        let image = image.ok_or("macOS returned no picture of the screen")?;
        let image = Some(&*image);
        let pixels = CGDataProvider::data(CGImage::data_provider(image).as_deref())
            .ok_or("macOS returned an empty picture of the screen")?
            .to_vec();
        Screenshot::from_pixels(
            CGImage::width(image),
            CGImage::height(image),
            CGImage::bytes_per_row(image),
            (2, 0),
            &pixels,
        )
        .map(|screen| vec![screen])
        .ok_or_else(|| "macOS returned a picture in an unknown format".into())
    }
}

/// The value of `CGRectInfinite`, a C static that only unsafe code can read.
fn everything() -> CGRect {
    CGRect {
        origin: CGPoint {
            x: -f64::MAX / 2.0,
            y: -f64::MAX / 2.0,
        },
        size: CGSize {
            width: f64::MAX,
            height: f64::MAX,
        },
    }
}
