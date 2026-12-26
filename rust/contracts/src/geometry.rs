use crate::Png;

/// A point in physical pixels on the virtual desktop. Can be negative on monitors left of or above the primary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PixelPoint {
    pub x: i32,
    pub y: i32,
}

impl PixelPoint {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// A rectangle in physical pixels on the virtual desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PixelRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }
    pub const fn right(self) -> i32 {
        self.x + self.width
    }
    pub const fn bottom(self) -> i32 {
        self.y + self.height
    }
    pub const fn center(self) -> PixelPoint {
        PixelPoint::new(self.x + self.width / 2, self.y + self.height / 2)
    }
    pub const fn area(self) -> i64 {
        self.width as i64 * self.height as i64
    }
    pub const fn contains(self, p: PixelPoint) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }
    /// The part both cover, or None when they do not overlap.
    pub fn intersect(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        (right > x && bottom > y).then(|| Self::new(x, y, right - x, bottom - y))
    }
}

/// A capture plus the mapping between its image pixels and the desktop. Models only ever see image pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Screenshot {
    pub png: Png,
    pub width: i32,
    pub height: i32,
    pub screen_bounds: PixelRect,
}

impl Screenshot {
    pub fn new(png: impl Into<Png>, width: i32, height: i32, screen_bounds: PixelRect) -> Self {
        Self { png: png.into(), width, height, screen_bounds }
    }

    pub fn to_screen(&self, image: PixelPoint) -> PixelPoint {
        let b = self.screen_bounds;
        PixelPoint::new(
            b.x + scale(image.x.clamp(0, self.width - 1), b.width, self.width),
            b.y + scale(image.y.clamp(0, self.height - 1), b.height, self.height),
        )
    }

    pub fn to_image(&self, screen: PixelPoint) -> PixelPoint {
        let b = self.screen_bounds;
        PixelPoint::new(
            scale(screen.x - b.x, self.width, b.width).clamp(0, self.width - 1),
            scale(screen.y - b.y, self.height, b.height).clamp(0, self.height - 1),
        )
    }
}

/// Halves go to the even neighbour, as in the C# version, so both place a point on the same pixel.
fn scale(value: i32, to: i32, from: i32) -> i32 {
    (value as f64 * to as f64 / from as f64).round_ties_even() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_image_pixels_to_a_scaled_monitor_left_of_the_primary() {
        let shot = Screenshot::new([], 1280, 720, PixelRect::new(-2560, 100, 2560, 1440));
        assert_eq!(shot.to_screen(PixelPoint::new(640, 360)), PixelPoint::new(-1280, 820));
        assert_eq!(shot.to_image(PixelPoint::new(-1280, 820)), PixelPoint::new(640, 360));
    }

    #[test]
    fn clamps_points_outside_the_image() {
        let shot = Screenshot::new([], 100, 100, PixelRect::new(0, 0, 100, 100));
        assert_eq!(shot.to_screen(PixelPoint::new(500, -5)), PixelPoint::new(99, 0));
    }

    #[test]
    fn rectangles_that_only_touch_do_not_overlap() {
        let a = PixelRect::new(0, 0, 10, 10);
        assert_eq!(a.intersect(PixelRect::new(10, 0, 5, 5)), None);
        assert_eq!(a.intersect(PixelRect::new(8, 7, 5, 5)), Some(PixelRect::new(8, 7, 2, 3)));
    }
}
