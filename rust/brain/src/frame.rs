use fuse_contracts::{Fail, Outcome, PixelRect, Png};

use crate::region_image::round;
use crate::win;

const MAX_EDGE: f64 = 1568.0;
const MAX_PIXELS: f64 = 1_150_000.0;

/// The size a picture is sent at. Claude scales larger pictures down before it looks, and its coordinates would then be in a size
/// nobody told it; so Fuse scales them itself, names the size, and maps every number back to the source picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub source_width: i32,
    pub source_height: i32,
    pub width: i32,
    pub height: i32,
}

impl Frame {
    /// A picture always has a size, so one without is taken as a single pixel.
    pub fn new(width: i32, height: i32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        let (w, h) = (f64::from(width), f64::from(height));
        let scale = (MAX_EDGE / w.max(h)).min((MAX_PIXELS / (w * h)).sqrt()).min(1.0);
        let scaled = |size: f64| ((size * scale).floor() as i32).max(1);
        Self { source_width: width, source_height: height, width: scaled(w), height: scaled(h) }
    }

    pub fn scale_x(self) -> f64 {
        f64::from(self.width) / f64::from(self.source_width)
    }
    pub fn scale_y(self) -> f64 {
        f64::from(self.height) / f64::from(self.source_height)
    }

    pub fn to_model(self, r: PixelRect) -> PixelRect {
        let along = |at: i32, size: i32, scale: f64| {
            let first = round(f64::from(at) * scale);
            (first, round((f64::from(at) + f64::from(size)) * scale).saturating_sub(first).max(1))
        };
        let (x, width) = along(r.x, r.width, self.scale_x());
        let (y, height) = along(r.y, r.height, self.scale_y());
        PixelRect::new(x, y, width, height)
    }

    /// A PNG at this frame's size, whatever size it had.
    pub fn fit(self, png: &Png) -> Outcome<Png> {
        let scaled = win::resized(png, self.width as u32, self.height as u32)
            .map_err(|e| Fail::new("Couldn't read this picture. Try again.", format!("Resizing: {}", e.message())))?;
        Ok(scaled.unwrap_or_else(|| png.clone()))
    }
}
