//! Keeps screenshots within what the model sees without resizing them again, so its coordinates match our pixels.

const MAX_SIDE: i32 = 2576;
const MAX_TOKENS: i32 = 4784;
const TOKEN_SIDE: i32 = 28;

pub fn tokens(width: i32, height: i32) -> i32 {
    ((width + TOKEN_SIDE - 1) / TOKEN_SIDE) * ((height + TOKEN_SIDE - 1) / TOKEN_SIDE)
}

/// The largest size with the same shape that fits. Never enlarges.
pub fn fit(width: i32, height: i32) -> (i32, i32) {
    let (long, short) = (width.max(height), width.min(height));
    let mut side = long.min(MAX_SIDE);
    loop {
        // Halves go to the even neighbour, as in the C# version, so both give the same size.
        let other = ((f64::from(short) * f64::from(side) / f64::from(long)).round_ties_even() as i32).max(1);
        if tokens(side, other) <= MAX_TOKENS {
            return if width >= height { (side, other) } else { (other, side) };
        }
        side -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fuse_contracts::{PixelPoint, PixelRect, Screenshot};

    #[test]
    fn known_screen_sizes() {
        for (size, expected) in [
            ((1920, 1200), (1920, 1200)),
            ((1200, 1920), (1200, 1920)),
            ((2560, 1440), (2560, 1440)),
            ((3840, 2160), (2576, 1449)),
            ((50, 1), (50, 1)),
        ] {
            assert_eq!(fit(size.0, size.1), expected, "{size:?}");
        }
    }

    #[test]
    fn larger_screens_shrink_within_both_limits_and_keep_their_shape() {
        for (width, height) in [(2560, 1600), (2880, 1800), (3440, 1440), (5120, 1440), (7680, 4320), (2160, 3840), (9000, 20)] {
            let (w, h) = fit(width, height);
            assert!(w.max(h) <= 2576);
            assert!(tokens(w, h) <= 4784);
            let exact = f64::from(w) * f64::from(height) / f64::from(width);
            assert!((f64::from(h) - exact).abs() <= 1.0, "{width}x{height} became {w}x{h}");
            // Not needlessly small: one of the limits is close.
            assert!(w.max(h) == 2576 || f64::from(tokens(w, h)) > 4784.0 * 0.95);
        }
    }

    /// Scaled captures of 4K monitors, including one left of and above the primary.
    #[test]
    fn points_on_a_scaled_capture_map_back_to_the_screen() {
        for (x, y) in [(0, 0), (-3840, -300)] {
            let bounds = PixelRect::new(x, y, 3840, 2160);
            let (w, h) = fit(bounds.width, bounds.height);
            let shot = Screenshot::new([], w, h, bounds);
            for screen in [PixelPoint::new(x, y), PixelPoint::new(x + 1234, y + 987), PixelPoint::new(x + 3839, y + 2159)] {
                let back = shot.to_screen(shot.to_image(screen));
                assert!((back.x - screen.x).abs() <= 2 && (back.y - screen.y).abs() <= 2, "{screen:?} came back as {back:?}");
            }
        }
    }
}
