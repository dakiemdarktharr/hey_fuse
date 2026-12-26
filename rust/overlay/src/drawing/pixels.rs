//! A picture's pixels to read and change.

use std::collections::HashMap;

use fuse_contracts::PixelRect;
use fuse_ui::{Color, Image};

use super::hole_fill;

/// Four bytes each: blue, green, red, alpha, not multiplied by it.
#[derive(Clone, PartialEq)]
pub struct Pixels {
    pub data: Vec<u8>,
    pub width: i32,
    pub height: i32,
}

/// The colour most of a place has, and the one that stands out most on it: its words, if it has any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub ground: Color,
    pub ink: Option<Color>,
}

/// How often each colour was seen, in the order they were first met, so that a tie always ends the same way.
#[derive(Default)]
pub struct Tally {
    places: HashMap<Color, usize>,
    pub counts: Vec<(Color, usize)>,
    pub total: usize,
}

impl Tally {
    pub fn see(&mut self, color: Color, times: usize) {
        let place = *self.places.entry(color).or_insert_with(|| {
            self.counts.push((color, 0));
            self.counts.len() - 1
        });
        self.counts[place].1 += times;
        self.total += times;
    }
    pub fn most(&self) -> Option<Color> {
        first_most(&self.counts, |c| c.1 as f64).map(|c| c.0)
    }
}

/// The first of those with the largest score.
fn first_most<T: Copy>(all: &[T], score: impl Fn(T) -> f64) -> Option<T> {
    let mut best: Option<(T, f64)> = None;
    for item in all {
        let score = score(*item);
        if best.is_none_or(|b| score > b.1) {
            best = Some((*item, score));
        }
    }
    best.map(|b| b.0)
}

/// The largest difference of one channel.
pub fn distance(a: Color, b: Color) -> u8 {
    a.r.abs_diff(b.r).max(a.g.abs_diff(b.g)).max(a.b.abs_diff(b.b))
}

pub fn hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

pub fn area(r: PixelRect) -> f64 {
    r.width as f64 * r.height as f64
}

fn byte(v: f64) -> u8 {
    v.round_ties_even().clamp(0.0, 255.0) as u8
}

impl Pixels {
    /// See-through everywhere.
    pub fn new(width: i32, height: i32) -> Self {
        Self { data: vec![0; width as usize * height as usize * 4], width, height }
    }
    pub fn of(image: &Image) -> Self {
        let mut data = image.pixels().to_vec();
        for p in data.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                p[..3].iter_mut().for_each(|v| *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8);
            }
        }
        Self { data, width: image.width() as i32, height: image.height() as i32 }
    }
    pub fn to_image(&self) -> Image {
        let mut data = self.data.clone();
        for p in data.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            if a != 255 {
                p[..3].iter_mut().for_each(|v| *v = ((*v as u32 * a + 127) / 255) as u8);
            }
        }
        Image::new(self.width as u32, self.height as u32, data)
    }
    pub fn whole(&self) -> PixelRect {
        PixelRect::new(0, 0, self.width, self.height)
    }

    fn index(&self, x: i32, y: i32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }
    pub fn at(&self, x: i32, y: i32) -> Color {
        let i = self.index(x, y);
        Color::rgb(self.data[i + 2], self.data[i + 1], self.data[i])
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }

    /// Copies what overlaps when `other` lies with its corner at `x`, `y` on this one.
    fn put(&mut self, other: &Self, x: i32, y: i32) {
        let Some(both) = self.whole().intersect(PixelRect::new(x, y, other.width, other.height)) else { return };
        let length = both.width as usize * 4;
        for row in both.y..both.bottom() {
            let (to, from) = (self.index(both.x, row), other.index(both.x - x, row - y));
            self.data[to..to + length].copy_from_slice(&other.data[from..from + length]);
        }
    }
    /// A part of it; what lies outside the picture is transparent.
    pub fn cut(&self, r: PixelRect) -> Self {
        let mut cut = Self::new(r.width, r.height);
        cut.put(self, -r.x, -r.y);
        cut
    }
    /// Covers a place with the colour around it. Left as it is when there is nothing around it.
    pub fn fill(&mut self, hole: PixelRect) {
        if hole.width <= 0 || hole.height <= 0 {
            return;
        }
        const M: i32 = hole_fill::MARGIN;
        let around = self.cut(PixelRect::new(hole.x - M, hole.y - M, hole.width + 2 * M, hole.height + 2 * M));
        if let Some(filling) = hole_fill::render(&around) {
            self.put(&filling, hole.x, hole.y);
        }
    }

    pub fn look(&self, r: PixelRect) -> Look {
        let mut tally = Tally::default();
        let place = r.intersect(self.whole()).unwrap_or_default();
        for y in place.y..place.bottom() {
            // Most neighbours are alike, and counting them together is far quicker.
            let row = self.index(place.x, y);
            let row = self.data[row..row + place.width as usize * 4].as_chunks::<4>().0;
            for same in row.chunk_by(|a, b| a[..3] == b[..3]) {
                tally.see(Color::rgb(same[0][2], same[0][1], same[0][0]), same.len());
            }
        }
        let Some(ground) = tally.most() else { return Look { ground: Color::WHITE, ink: None } };
        // The edges of letters are mixtures; the letters themselves are the far end that still has some pixels.
        let least = (tally.total / 2000).max(2);
        tally.counts.retain(|c| distance(c.0, ground) >= 40 && c.1 >= least);
        let ink = first_most(&tally.counts, |c| distance(c.0, ground) as f64 * (c.1 as f64).powf(0.35));
        Look { ground, ink: ink.map(|c| c.0) }
    }

    /// Gives a part new colours: what is ground becomes the new ground, what is ink the new ink, and what lies between stays between,
    /// so soft edges stay soft. Rounded corners, where another colour shows, are left alone.
    pub fn tint(&mut self, was: Look, ground: Color, ink: Option<Color>) {
        let outside = self.corners(was.ground);
        let three = |c: Color| [c.b as f64, c.g as f64, c.r as f64];
        let (base, new) = (three(was.ground), three(ground));
        let way = was.ink.map_or([0.0; 3], |ink| {
            let ink = three(ink);
            [0, 1, 2].map(|c| ink[c] - base[c])
        });
        let length: f64 = way.iter().map(|v| v * v).sum();
        let to = three(ink.or(was.ink).unwrap_or(ground));
        for (p, outside) in self.data.as_chunks_mut::<4>().0.iter_mut().zip(outside) {
            if outside || p[3] == 0 {
                continue;
            }
            let off = [0, 1, 2].map(|c| p[c] as f64 - base[c]);
            if length > 0.0 {
                let t = (off.iter().zip(way).map(|(o, w)| o * w).sum::<f64>() / length).clamp(0.0, 1.0);
                (0..3).for_each(|c| p[c] = byte(new[c] + t * (to[c] - new[c]) + off[c] - t * way[c]));
            } else {
                let far = off.iter().fold(0.0, |most: f64, v| most.max(v.abs()));
                let share = 1.0 - (far / 90.0).min(1.0);
                (0..3).for_each(|c| p[c] = byte(p[c] as f64 + share * (new[c] - base[c])));
            }
        }
    }

    /// What can be reached from a corner without leaving the corner's own colour, when that is not the ground.
    fn corners(&self, ground: Color) -> Vec<bool> {
        let (w, h) = (self.width, self.height);
        let mut outside = vec![false; w as usize * h as usize];
        // Never past a quarter of the part: a corner is small.
        let (reach_x, reach_y) = ((w / 4).max(1), (h / 2).max(1));
        for (cx, cy) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            if !self.has(cx, cy) {
                continue;
            }
            let corner = self.at(cx, cy);
            if distance(corner, ground) <= 10 {
                continue;
            }
            let mut next = vec![(cx, cy)];
            while let Some((x, y)) = next.pop() {
                let is_near = self.has(x, y) && (x - cx).abs() <= reach_x && (y - cy).abs() <= reach_y;
                if !is_near || outside[self.index(x, y) / 4] || distance(self.at(x, y), corner) > 10 {
                    continue;
                }
                outside[self.index(x, y) / 4] = true;
                next.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
            }
        }
        outside
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_reaching_over_the_edge_is_see_through_there() {
        let mut page = Pixels::new(4, 3);
        page.data.fill(255);
        let cut = page.cut(PixelRect::new(2, -1, 4, 3));
        assert_eq!(cut.data.as_chunks::<4>().0.iter().map(|p| p[3] / 255).collect::<Vec<_>>(), [0, 0, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0]);
    }

    #[test]
    fn see_through_colours_survive_the_way_to_a_picture_and_back() {
        let pixels = Pixels { data: vec![0, 0, 200, 255, 100, 50, 200, 128, 9, 9, 9, 0], width: 3, height: 1 };
        let back = Pixels::of(&pixels.to_image());
        assert_eq!(back.data[..4], pixels.data[..4]);
        assert!((4..8).all(|i| back.data[i].abs_diff(pixels.data[i]) <= 1));
        assert_eq!(back.data[11], 0);
    }

    #[test]
    fn new_paint_keeps_soft_edges_soft_and_leaves_what_shows_past_a_round_corner() {
        let (page, card, ink) = (Color::rgb(250, 250, 247), Color::rgb(220, 230, 210), Color::rgb(16, 24, 20));
        let mut part = Pixels::new(40, 20);
        let half = Color::rgb(118, 127, 115);
        for y in 0..20 {
            for x in 0..40 {
                let c = match (x, y) {
                    (0..=2, 0..=2) => page,
                    (10..=14, 5..=14) => ink,
                    (15, 5..=14) => half,
                    _ => card,
                };
                let i = part.index(x, y);
                part.data[i..i + 4].copy_from_slice(&[c.b, c.g, c.r, 255]);
            }
        }
        let look = part.look(part.whole());
        assert_eq!(look, Look { ground: card, ink: Some(ink) });
        part.tint(look, Color::BLACK, Some(Color::WHITE));
        assert_eq!([part.at(1, 1), part.at(30, 10), part.at(12, 10)], [page, Color::BLACK, Color::WHITE]);
        assert!((100..156).contains(&part.at(15, 10).g), "{:?}", part.at(15, 10));
    }
}
