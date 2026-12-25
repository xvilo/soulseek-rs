//! Profile pictures. They come from strangers, so their size is limited
//! before anything is decoded.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{ImageReader, Limits, RgbaImage};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_SIDE: u32 = 6000;
const MAX_DECODED_BYTES: u64 = 160 * 1024 * 1024;

/// The picture cropped to a square of `side` pixels, or `None` when it
/// can't be read or is too large.
pub fn square(bytes: &[u8], side: u32) -> Option<RgbaImage> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    Some(
        picture
            .resize_to_fill(side, side, FilterType::Triangle)
            .into_rgba8(),
    )
}

#[cfg(test)]
mod tests {
    use image::ImageFormat;

    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        RgbaImage::new(width, height)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn pictures_become_squares() {
        let picture = square(&png(300, 100), 64).unwrap();
        assert_eq!(picture.dimensions(), (64, 64));
    }

    #[test]
    fn damaged_and_oversized_pictures_are_left_out() {
        assert!(square(b"not a picture", 64).is_none());
        assert!(square(&[], 64).is_none());
        assert!(square(&png(MAX_SIDE + 1, 1), 64).is_none());
        assert!(square(&vec![0; MAX_BYTES + 1], 64).is_none());
    }
}
