//! Cuts the circled area out of a screenshot. The app shows reviews over this same crop, so both use one mapping.

use fuse_contracts::{Fail, Outcome, PixelRect, Png, Screenshot};

use crate::win;

/// The part of a screenshot inside a region given in screen pixels. Parts outside the screenshot are ignored.
pub fn crop(source: &Screenshot, region: PixelRect) -> Outcome<Screenshot> {
    let could_not = |detail: String| Fail::new("Couldn't use this picture of your screen. Try again.", detail);
    let (left, top, right, bottom) = edges(source, region).ok_or_else(|| could_not("The screenshot has no size.".into()))?;
    let png = win::crop(&source.png, left, top, right - left, bottom - top).map_err(|e| could_not(e.message()))?;
    // Where the kept image pixels sit on the desktop, so the crop maps back exactly even when the source was scaled down.
    let on_screen = source.screen_bounds;
    let sx = f64::from(on_screen.width) / f64::from(source.width);
    let sy = f64::from(on_screen.height) / f64::from(source.height);
    let (x, y) = (round(f64::from(left) * sx), round(f64::from(top) * sy));
    let bounds = PixelRect::new(on_screen.x + x, on_screen.y + y, round(f64::from(right) * sx) - x, round(f64::from(bottom) * sy) - y);
    Ok(Screenshot::new(png, right - left, bottom - top, bounds))
}

/// Halves go to the even neighbour, as in the C# version.
pub fn round(value: f64) -> i32 {
    value.round_ties_even() as i32
}

/// Screen pixels to the pixels of an image, cut to its edges. None when the rectangle is not in the image.
pub fn to_image(image: &Screenshot, screen: PixelRect) -> Option<PixelRect> {
    let own = image.screen_bounds;
    // What Windows reports about a control can be any number, so the sums are made with room to spare.
    let is_apart = |at: i32, size: i32, own: i32, own_size: i32| {
        i64::from(at) >= i64::from(own) + i64::from(own_size) || i64::from(at) + i64::from(size) <= i64::from(own)
    };
    if is_apart(screen.x, screen.width, own.x, own.width) || is_apart(screen.y, screen.height, own.y, own.height) {
        return None;
    }
    let (left, top, right, bottom) = edges(image, screen)?;
    Some(PixelRect::new(left, top, right - left, bottom - top))
}

/// Left, top, right and bottom, always at least one pixel. None for an image without a size.
fn edges(image: &Screenshot, screen: PixelRect) -> Option<(i32, i32, i32, i32)> {
    let own = image.screen_bounds;
    if image.width < 1 || image.height < 1 || own.width < 1 || own.height < 1 {
        return None;
    }
    let along = |at: i32, size: i32, own: i32, own_size: i32, pixels: i32| {
        let scale = f64::from(pixels) / f64::from(own_size);
        let start = f64::from(at) - f64::from(own);
        let first = ((start * scale).floor() as i32).clamp(0, pixels - 1);
        let last = (((start + f64::from(size)) * scale).ceil() as i32).clamp(first + 1, pixels);
        (first, last)
    };
    let (left, right) = along(screen.x, screen.width, own.x, own.width, image.width);
    let (top, bottom) = along(screen.y, screen.height, own.y, own.height, image.height);
    Some((left, top, right, bottom))
}

/// The type and bytes to send. Photographic screens can exceed the API's image limit as PNG; those are sent as JPEG at the same size.
/// The user's own pictures come in other types too: one the API does not take is sent as PNG.
pub fn for_model(image: &Png, limit: usize) -> Outcome<(&'static str, Png)> {
    let unreadable = |e: windows::core::Error| {
        Fail::new("Fuse can't read this picture. Save it as PNG or JPEG, then try again.", format!("The picture: {}", e.message()))
    };
    let media_type = match &image[..] {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return for_model(&win::to_png(image).map_err(unreadable)?, limit),
    };
    if image.len() <= limit {
        return Ok((media_type, image.clone()));
    }
    Ok(("image/jpeg", win::to_jpeg(image, 0.88).map_err(unreadable)?))
}
