//! X11 hands out pictures freely. Wayland only does through the desktop's
//! screenshot portal, which asks the user and leaves the picture in a file.

use ashpd::desktop::screenshot::Screenshot as Portal;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat, ImageOrder};

use super::{Access, ScreenReader, Screenshot};

pub struct Reader;

/// The test GPUI makes to choose between the two.
fn on_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty())
}

impl ScreenReader for Reader {
    fn access(&self) -> Access {
        if on_wayland() {
            Access::AsksEachTime
        } else if std::env::var_os("DISPLAY").is_some() {
            Access::Ready
        } else {
            Access::Unavailable
        }
    }

    fn ask_permission(&self) {}

    fn capture(&self) -> Result<Vec<Screenshot>, String> {
        let screen = if on_wayland() {
            ask_portal()
        } else {
            read_x11()
        }?;
        Ok(vec![screen])
    }
}

/// The root window spans every display.
fn read_x11() -> Result<Screenshot, String> {
    let (connection, screen) = x11rb::connect(None).map_err(|err| err.to_string())?;
    let setup = connection.setup();
    let root = &setup.roots[screen];
    let (width, height) = (root.width_in_pixels, root.height_in_pixels);
    let image = connection
        .get_image(
            ImageFormat::Z_PIXMAP,
            root.root,
            0,
            0,
            width,
            height,
            u32::MAX,
        )
        .map_err(|err| err.to_string())?
        .reply()
        .map_err(|err| err.to_string())?;
    if setup.image_byte_order != ImageOrder::LSB_FIRST {
        return Err("this X11 display uses an unusual byte order".into());
    }
    let width = usize::from(width);
    Screenshot::from_pixels(width, height.into(), width * 4, (2, 0), &image.data)
        .ok_or_else(|| "this X11 display uses an unusual colour depth".into())
}

fn ask_portal() -> Result<Screenshot, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| err.to_string())?;
    let uri = runtime.block_on(async {
        Portal::request()
            .interactive(false)
            .modal(true)
            .send()
            .await
            .and_then(|request| request.response())
            .map(|response| response.uri().to_string())
            .map_err(|err| err.to_string())
    })?;
    let path = url::Url::parse(&uri)
        .ok()
        .and_then(|uri| uri.to_file_path().ok())
        .ok_or("the desktop saved the picture somewhere Seek can't read")?;
    let bytes = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    let image = image::load_from_memory(&bytes.map_err(|err| err.to_string())?)
        .map_err(|err| err.to_string())?
        .into_rgba8();
    let (width, height) = (image.width() as usize, image.height() as usize);
    Screenshot::from_pixels(width, height, width * 4, (0, 2), image.as_raw())
        .ok_or_else(|| "the desktop returned an empty picture".into())
}
