//! Wet paint: a dragged, softer copy under each shape, so colours that meet without a black line smear into each other. The same maths
//! as the prototype's SVG filters, run once and kept as a picture. Never used on text.

use std::cell::RefCell;
use std::collections::HashMap;

use fuse_ui::{Canvas, Image, Matrix, Rect, picture, rect};

pub struct Smudge {
    name: &'static str,
    frequency: (f64, f64),
    octaves: u32,
    seed: i64,
    wet_drag: f64,
    wet_blur: (f64, f64),
    wet_opacity: f32,
    body_drag: f64,
    body_blur: f64,
}

pub const LARGE: Smudge = Smudge {
    name: "large",
    frequency: (0.028, 0.13),
    octaves: 3,
    seed: 7,
    wet_drag: 22.0,
    wet_blur: (2.6, 0.7),
    wet_opacity: 0.55,
    body_drag: 8.0,
    body_blur: 0.45,
};
pub const SMALL: Smudge = Smudge {
    name: "small",
    frequency: (0.05, 0.17),
    octaves: 2,
    seed: 3,
    wet_drag: 11.0,
    wet_blur: (1.3, 0.5),
    wet_opacity: 0.5,
    body_drag: 4.0,
    body_blur: 0.3,
};

const CACHE_LIMIT: usize = 96;

type Key = (&'static str, String, u64);
thread_local!(static CACHE: RefCell<HashMap<Key, (Image, Rect)>> = RefCell::default());

/// Four numbers a pixel, premultiplied.
type Pixels = Vec<[f32; 4]>;

impl Smudge {
    /// Draws the paint. `key` must name everything that changes the picture; `scale` is pixels for each of the canvas's units here.
    pub fn draw(&self, canvas: &mut Canvas, key: &str, bounds: Rect, scale: f64, shape: impl FnOnce(&mut Canvas)) {
        let key = (self.name, key.to_owned(), scale.to_bits());
        let known = CACHE.with_borrow(|c| c.get(&key).cloned());
        let found = known.or_else(|| {
            let made = self.render(bounds, scale, shape)?;
            CACHE.with_borrow_mut(|c| {
                if c.len() >= CACHE_LIMIT {
                    c.clear();
                }
                c.insert(key, made.clone());
            });
            Some(made)
        });
        if let Some((image, area)) = found {
            canvas.image(&image, area, None, 1.0);
        }
    }

    /// The picture, and the area it covers in units. None when Windows has no memory for it.
    fn render(&self, bounds: Rect, scale: f64, shape: impl FnOnce(&mut Canvas)) -> Option<(Image, Rect)> {
        let pad = (self.wet_drag / 2.0 + self.wet_blur.0 * 3.0).ceil();
        let (w, h) = (((bounds.w + pad * 2.0) * scale).ceil(), ((bounds.h + pad * 2.0) * scale).ceil());
        let area = rect(bounds.x - pad, bounds.y - pad, w / scale, h / scale);
        let drawn = picture(w as i32, h as i32, scale, |c| c.with_transform(Matrix::shift(-area.x, -area.y), shape)).ok()?;
        let (w, h) = (drawn.width() as usize, drawn.height() as usize);
        let source: Pixels = drawn.pixels().as_chunks::<4>().0.iter().map(|p| p.map(f32::from)).collect();

        let noise = Turbulence::new(self.seed);
        let field = |channel: usize| -> Vec<f32> {
            let at = |i: usize| (area.x + (i % w) as f64 / scale, area.y + (i / w) as f64 / scale);
            (0..w * h).map(|i| (noise.fractal(channel, at(i), self.frequency, self.octaves) / 2.0) as f32).collect()
        };
        let (red, green) = (field(0), field(1));
        let (bx, by) = (self.wet_blur.0 * scale, self.wet_blur.1 * scale);
        let wet = blur(displace(&source, &red, &green, w, h, self.wet_drag * scale), w, h, bx, by);
        let soft = self.body_blur * scale;
        let body = blur(displace(&source, &green, &red, w, h, self.body_drag * scale), w, h, soft, soft);
        let mut result = Vec::with_capacity(w * h * 4);
        for (body, wet) in body.iter().zip(&wet) {
            let behind = 1.0 - body[3] / 255.0;
            let mixed: [u8; 4] = std::array::from_fn(|c| (body[c] + wet[c] * self.wet_opacity * behind + 0.5).clamp(0.0, 255.0) as u8);
            // Premultiplied colours may never exceed their alpha.
            result.extend(mixed.map(|v| v.min(mixed[3])));
        }
        Some((Image::new(w as u32, h as u32, result), area))
    }
}

fn displace(source: &Pixels, dx: &[f32], dy: &[f32], w: usize, h: usize, drag: f64) -> Pixels {
    let from = |i: usize| {
        let x = ((i % w) as f64 + dx[i] as f64 * drag).round_ties_even();
        let y = ((i / w) as f64 + dy[i] as f64 * drag).round_ties_even();
        let is_inside = x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64;
        if is_inside { source[y as usize * w + x as usize] } else { [0.0; 4] }
    };
    (0..w * h).map(from).collect()
}

fn blur(image: Pixels, w: usize, h: usize, sigma_x: f64, sigma_y: f64) -> Pixels {
    let across = pass(image, w, h, sigma_x, true);
    pass(across, w, h, sigma_y, false)
}

fn pass(image: Pixels, w: usize, h: usize, sigma: f64, is_across: bool) -> Pixels {
    let radius = (sigma * 3.0).ceil() as isize;
    if radius == 0 {
        return image;
    }
    let kernel: Vec<f32> = (-radius..=radius).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp() as f32).collect();
    let sum: f32 = kernel.iter().sum();
    let (step, end) = if is_across { (1, w) } else { (w, h) };
    let blurred = |i: usize| {
        let at = (if is_across { i % w } else { i / w }) as isize;
        let mut mixed = [0f32; 4];
        for k in (-radius).max(-at)..=radius.min(end as isize - 1 - at) {
            let weight = kernel[(k + radius) as usize] / sum;
            let other = image[(i as isize + k * step as isize) as usize];
            for (m, o) in mixed.iter_mut().zip(other) {
                *m += o * weight;
            }
        }
        mixed
    };
    (0..w * h).map(blurred).collect()
}

const SIZE: usize = 0x100;

/// The reference noise from the SVG filter specification, so the paint matches the browser.
struct Turbulence {
    lattice: Vec<usize>,
    gradient: [Vec<[f64; 2]>; 4],
}

impl Turbulence {
    fn new(seed: i64) -> Self {
        const MOST: i64 = 2147483646;
        let mut random = if seed <= 0 { -(seed % MOST) + 1 } else { seed.min(MOST) };
        let mut next = || {
            random = 16807 * (random % 127773) - 2836 * (random / 127773);
            if random <= 0 {
                random += MOST + 1;
            }
            random
        };
        let mut gradient: [Vec<[f64; 2]>; 4] = std::array::from_fn(|_| {
            let one = |_| {
                let [x, y] = std::array::from_fn(|_| (next() % (SIZE as i64 * 2) - SIZE as i64) as f64 / SIZE as f64);
                let length = x.hypot(y);
                [x / length, y / length]
            };
            (0..SIZE).map(one).collect()
        });
        let mut lattice: Vec<usize> = (0..SIZE).collect();
        for i in (1..SIZE).rev() {
            lattice.swap(i, next() as usize % SIZE);
        }
        // Doubled, so sums of two places need no wrapping.
        lattice.extend_from_within(..);
        lattice.extend_from_within(..2);
        for g in &mut gradient {
            g.extend_from_within(..);
            g.extend_from_within(..2);
        }
        Self { lattice, gradient }
    }

    /// Fractal noise, roughly -1 to 1.
    fn fractal(&self, channel: usize, at: (f64, f64), frequency: (f64, f64), octaves: u32) -> f64 {
        let (mut x, mut y, mut sum, mut ratio) = (at.0 * frequency.0, at.1 * frequency.1, 0.0, 1.0);
        for _ in 0..octaves {
            sum += self.noise(channel, x, y) / ratio;
            x *= 2.0;
            y *= 2.0;
            ratio *= 2.0;
        }
        sum
    }

    fn noise(&self, channel: usize, x: f64, y: f64) -> f64 {
        let (tx, ty) = (x + 4096.0, y + 4096.0);
        let (bx0, by0) = (tx as usize & 0xff, ty as usize & 0xff);
        let (bx1, by1) = ((bx0 + 1) & 0xff, (by0 + 1) & 0xff);
        let (rx0, ry0) = (tx.trunc(), ty.trunc());
        let (rx0, ry0) = (tx - rx0, ty - ry0);
        let (rx1, ry1) = (rx0 - 1.0, ry0 - 1.0);
        let (i, j) = (self.lattice[bx0], self.lattice[bx1]);
        let smooth = |r: f64| r * r * (3.0 - 2.0 * r);
        let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
        let at = |index: usize, x: f64, y: f64| {
            let g = self.gradient[channel][self.lattice[index]];
            x * g[0] + y * g[1]
        };
        let a = lerp(smooth(rx0), at(i + by0, rx0, ry0), at(j + by0, rx1, ry0));
        let b = lerp(smooth(rx0), at(i + by1, rx0, ry1), at(j + by1, rx1, ry1));
        lerp(smooth(ry0), a, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::ink;

    #[test]
    fn paint_smears_past_its_edge() {
        let shape = rect(0.0, 0.0, 86.0, 23.0);
        let (image, area) = LARGE.render(shape, 1.0, |c| c.fill_rect(shape, ink::ORANGE)).unwrap();
        let alpha =
            |x: i32, y: i32| image.pixels()[((y as f64 - area.y) as usize * image.width() as usize + (x as f64 - area.x) as usize) * 4 + 3];
        assert_eq!(alpha(43, 12), 255);
        let is_soft = |a: u8| a > 20 && a < 255;
        let soft = (0..86).filter(|x| is_soft(alpha(*x, -2))).count() + (0..23).filter(|y| is_soft(alpha(-4, *y))).count();
        assert!(soft > 15, "Only {soft} soft pixels outside the shape.");
    }
}
