//! Covers the place an object was lifted from with the colour around it: one flat colour, or a plane for a gradient.

use fuse_contracts::PixelRect;

use super::pixels::Pixels;

const RING: i32 = 3;
const SAMPLES: usize = 4000;

/// The margin to include around the hole in the picture given to [`render`].
pub const MARGIN: i32 = RING + 1;

#[derive(Clone, Copy)]
struct Sample {
    x: f64,
    y: f64,
    color: [f64; 3],
}

/// One channel's colour: `a + x * dx + y * dy`, from the middle of the hole, never outside `low..=high`.
#[derive(Clone, Copy, Default)]
struct Plane {
    a: f64,
    dx: f64,
    dy: f64,
    low: f64,
    high: f64,
}

impl Plane {
    fn at(&self, x: f64, y: f64) -> f64 {
        self.a + self.dx * x + self.dy * y
    }
}

/// `around`: the hole with [`MARGIN`] pixels on every side. Transparent pixels are outside the layer and are not looked at.
/// The filling is as large as the hole. None when the hole takes up its whole layer, so there is nothing around it.
pub fn render(around: &Pixels) -> Option<Pixels> {
    let (w, h) = (around.width, around.height);
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let mut ring = vec![];
    for y in 0..h {
        let mut x = 0;
        while x < w {
            // The pixels that touch the hole are skipped: they often hold the soft edge of what was lifted.
            if x == RING && y >= RING && y < h - RING {
                x = w - RING;
            }
            let i = (y as usize * w as usize + x as usize) * 4;
            if let [b, g, r, 255] = around.data[i..i + 4] {
                ring.push(Sample { x: x as f64 - cx, y: y as f64 - cy, color: [b, g, r].map(f64::from) });
            }
            x += 1;
        }
    }
    if ring.is_empty() {
        return None;
    }
    if ring.len() > SAMPLES {
        ring = (0..SAMPLES).map(|i| ring[i * ring.len() / SAMPLES]).collect();
    }

    let planes = fit(&ring);
    let mut filling = Pixels::new(w - MARGIN * 2, h - MARGIN * 2);
    let width = filling.width as usize;
    for (i, pixel) in filling.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % width) as f64 + MARGIN as f64 - cx, (i / width) as f64 + MARGIN as f64 - cy);
        let [b, g, r] = planes.map(|p| p.at(x, y).clamp(p.low, p.high).round_ties_even() as u8);
        *pixel = [b, g, r, 255];
    }
    Some(filling)
}

fn fit(ring: &[Sample]) -> [Plane; 3] {
    // Mostly one colour: exactly that colour, whatever else touches the edge.
    let middle = [0, 1, 2].map(|c| median(ring.iter().map(|s| s.color[c]).collect()));
    let is_middle = |s: &&Sample| (0..3).all(|c| (s.color[c] - middle[c]).abs() <= 3.0);
    if ring.iter().filter(is_middle).count() * 2 >= ring.len() {
        return middle.map(|m| Plane { a: m, low: m, high: m, ..Default::default() });
    }

    let mut kept = ring.to_vec();
    let mut planes = [Plane::default(); 3];
    for round in 0..8 {
        planes = [0, 1, 2].map(|c| plane(&kept, c));
        // Lines and neighbours that cross the edge are not background, so the worst fits are left out of the next round.
        let miss = |s: &Sample| (0..3).fold(0.0, |worst: f64, c| worst.max((s.color[c] - planes[c].at(s.x, s.y)).abs()));
        let limit = (1.6 * median(ring.iter().map(miss).collect())).max(2.5);
        let next: Vec<_> = ring.iter().filter(|s| miss(s) <= limit).copied().collect();
        if next.len() == kept.len() && round > 0 {
            break;
        }
        kept = next;
    }
    // Never a colour that is not around the hole, even where the plane runs on past what could be seen.
    [0, 1, 2].map(|c| {
        let seen = || kept.iter().map(|s| s.color[c]);
        Plane { low: seen().fold(f64::INFINITY, f64::min), high: seen().fold(f64::NEG_INFINITY, f64::max), ..planes[c] }
    })
}

/// Least squares.
fn plane(samples: &[Sample], channel: usize) -> Plane {
    let n = samples.len() as f64;
    let mean = |of: fn(&Sample, usize) -> f64| samples.iter().map(|s| of(s, channel)).sum::<f64>() / n;
    let (mx, my, mc) = (mean(|s, _| s.x), mean(|s, _| s.y), mean(|s, c| s.color[c]));
    let (mut xx, mut xy, mut yy, mut xc, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for s in samples {
        let (x, y, v) = (s.x - mx, s.y - my, s.color[channel] - mc);
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xc += x * v;
        yc += y * v;
    }
    let det = xx * yy - xy * xy;
    // All samples on one line, as beside a hole along the whole edge of a layer: use only the direction that can be seen.
    let (dx, dy) = if det > 1e-6 * f64::max(1.0, xx * yy) {
        ((xc * yy - yc * xy) / det, (yc * xx - xc * xy) / det)
    } else if xx >= yy && xx > n {
        (xc / xx, 0.0)
    } else if yy > n {
        (0.0, yc / yy)
    } else {
        (0.0, 0.0)
    };
    Plane { a: mc - dx * mx - dy * my, dx, dy, ..Default::default() }
}

fn median(mut values: Vec<f64>) -> f64 {
    let middle = values.len() / 2;
    *values.select_nth_unstable_by(middle, f64::total_cmp).1
}

/// The picture sent for a generated filling: 3:2 or 2:3 as the generators draw, wide enough to show what surrounds the hole.
pub fn frame(hole: PixelRect, width: i32, height: i32) -> PixelRect {
    let (mut w, mut h) = (f64::max(256.0, hole.width as f64 * 1.6), f64::max(256.0, hole.height as f64 * 1.6));
    if is_portrait(hole) {
        (w, h) = (w.max(h * 2.0 / 3.0), h.max(w * 3.0 / 2.0));
    } else {
        (w, h) = (w.max(h * 3.0 / 2.0), h.max(w * 2.0 / 3.0));
    }
    let (w, h) = (w.ceil() as i32, h.ceil() as i32);
    // Kept on the picture when it fits there; past its edge there is nothing to learn from.
    let along = |center: i32, size: i32, limit: i32| {
        if size >= limit { (limit - size) / 2 } else { (center - size / 2).clamp(0, limit - size) }
    };
    PixelRect::new(along(hole.center().x, w, width), along(hole.center().y, h, height), w, h)
}

pub fn is_portrait(hole: PixelRect) -> bool {
    hole.height > hole.width
}

#[cfg(test)]
mod tests {
    use fuse_ui::Color;

    use super::*;

    fn around(width: i32, height: i32, color: impl Fn(i32, i32) -> Color) -> Pixels {
        let mut pixels = Pixels::new(width + MARGIN * 2, height + MARGIN * 2);
        let across = pixels.width;
        for (i, p) in pixels.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as i32 % across - MARGIN, i as i32 / across - MARGIN);
            // Inside the hole is something that must never be looked at.
            let is_hole = x >= 0 && y >= 0 && x < width && y < height;
            let c = if is_hole { Color::rgb(255, 0, 255) } else { color(x, y) };
            *p = [c.b, c.g, c.r, c.a];
        }
        pixels
    }
    fn worst_miss(filling: &Pixels, expected: impl Fn(i32, i32) -> Color) -> u8 {
        assert!(filling.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        let all = (0..filling.height).flat_map(|y| (0..filling.width).map(move |x| (x, y)));
        all.map(|(x, y)| super::super::pixels::distance(filling.at(x, y), expected(x, y))).max().unwrap()
    }
    fn slope(x: i32, y: i32) -> Color {
        let (x, y) = (x as f64, y as f64);
        Color::rgb((60.0 + x * 0.8) as u8, (200.0 - x * 0.3 - y * 0.6) as u8, (90.0 + y) as u8)
    }

    #[test]
    fn a_flat_background_is_filled_with_exactly_its_color() {
        let page = Color::rgb(236, 238, 241);
        assert_eq!(worst_miss(&render(&around(120, 60, |_, _| page)).unwrap(), |_, _| page), 0);
        // A neighbour touches a third of the edge.
        let touched = around(120, 60, |x, _| if x > 80 { Color::BLACK } else { page });
        assert_eq!(worst_miss(&render(&touched).unwrap(), |_, _| page), 0);
    }

    #[test]
    fn a_gradient_background_carries_on_through_the_hole() {
        assert!(worst_miss(&render(&around(150, 90, slope)).unwrap(), slope) <= 2);
        // A dark line crosses the edge in two places.
        let crossed = around(150, 90, |x, y| if x > 60 && x < 72 { Color::BLACK } else { slope(x, y) });
        assert!(worst_miss(&render(&crossed).unwrap(), slope) <= 3);
        // In the corner of the screenshot only two sides can be seen. The green there ends at 154, so the filling never invents a
        // brighter one.
        let corner = render(&around(150, 90, |x, y| if x < 0 || y < 0 { Color::CLEAR } else { slope(x, y) })).unwrap();
        let green = corner.data.as_chunks::<4>().0.iter().map(|p| p[1]).max().unwrap();
        assert!((150..=154).contains(&green), "{green}");
        assert!(corner.at(149, 89).r.abs_diff(slope(149, 89).r) <= 2);
    }

    #[test]
    fn nothing_around_the_hole_means_no_filling() {
        assert!(render(&around(20, 20, |_, _| Color::CLEAR)).is_none());
    }

    #[test]
    fn the_picture_for_the_generator_holds_the_whole_hole_at_a_size_it_draws() {
        for (x, y, w, h) in [(100, 100, 40, 30), (1700, 1000, 200, 60), (0, 0, 1900, 200), (800, 10, 90, 1000)] {
            let hole = PixelRect::new(x, y, w, h);
            let frame = frame(hole, 1920, 1080);
            let share = frame.width.max(frame.height) as f64 / frame.width.min(frame.height) as f64;
            assert!((1.49..=1.51).contains(&share), "{share}");
            assert_eq!(h > w, frame.height > frame.width);
            assert_eq!(frame.intersect(hole), Some(hole));
        }
    }
}
