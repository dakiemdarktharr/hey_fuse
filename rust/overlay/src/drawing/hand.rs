//! The hand-made look, from `design/toyetic/toyetic.js`. The same seed always gives the same shape, so nothing jumps when redrawn.
//! Never used for pointing, marks or anything placed on the user's work.

use std::fmt::Write;

use fuse_ui::{Matrix, Path, Point, Size, pt};

use super::svg_path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaperShape {
    Cut,
    Round,
    Pill,
    Square,
    Card,
    Sheet,
    Slab,
    Tray,
    Ticket,
    Scrap,
    Bubble,
}

/// Which edge of a speech shape carries the tail, and whether it sits on the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tail {
    pub below: bool,
    pub left: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SlipKind {
    #[default]
    None,
    Any,
    Tilt,
    Wide,
}

/// One small hand error. Angle in degrees, shift in units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slip {
    pub percent: f64,
    pub angle: f64,
    pub shift: Point,
    pub scale: f64,
}

impl Slip {
    pub fn around(self, center: Point) -> Matrix {
        Matrix::scale_at(self.scale, self.scale, center)
            .then(Matrix::turn_at(self.angle, center))
            .then(Matrix::shift(self.shift.x, self.shift.y))
    }
}

pub fn hash(text: &str) -> u32 {
    let mut h = 2166136261u32;
    // The prototype walks whole characters and takes the first half of a pair.
    for unit in text.encode_utf16().filter(|u| !(0xDC00..=0xDFFF).contains(u)) {
        h = (h ^ unit as u32).wrapping_mul(16777619);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(2246822507);
    h ^ h >> 13
}

pub struct Random(u32);

impl Random {
    pub fn new(seed: &str) -> Self {
        Self(hash(seed))
    }
    /// From 0 up to 1.
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B79F5);
        let a = self.0;
        let mut t = (a ^ a >> 15).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ t >> 7).wrapping_mul(61 | t)) ^ t;
        (t ^ t >> 14) as f64 / 4294967296.0
    }
    /// As far as this, one way or the other.
    fn off(&mut self, most: f64) -> f64 {
        (self.next() - 0.5) * 2.0 * most
    }
}

#[derive(Clone, Copy)]
struct Corner {
    at: Point,
    radius: f64,
}

const fn corner(x: f64, y: f64, radius: f64) -> Corner {
    Corner { at: pt(x, y), radius }
}

/// A closed outline whose sides bow slightly, as if cut by hand. SVG path data, one decimal.
pub fn cut_path(shape: PaperShape, w: f64, h: f64, seed: &str, bow_seed: &str, tail: Option<Tail>) -> String {
    let length = |p: Point| if p.length() == 0.0 { 1.0 } else { p.length() };
    let toward = |a: Corner, b: Corner| a.at.lerp(b.at, (a.radius / length(b.at - a.at)).min(0.5));
    let corners = outline(shape, w, h, &mut Random::new(seed), tail);
    let mut random = Random::new(bow_seed);
    let count = corners.len();
    let mut d = String::new();
    for (i, p) in corners.iter().enumerate() {
        let (before, after) = (corners[(i + count - 1) % count], corners[(i + 1) % count]);
        let (enter, leave, next) = (toward(*p, before), toward(*p, after), toward(after, *p));
        let way = next - leave;
        let long = length(way);
        let bow = (random.next() - 0.5) * (long * 0.06).min(6.4);
        let mid = pt((leave.x + next.x) / 2.0 - way.y / long * bow, (leave.y + next.y) / 2.0 + way.x / long * bow);
        if i == 0 {
            let _ = write!(d, "M{}", pair(enter));
        }
        let _ = write!(d, "Q{} {}Q{} {}", pair(p.at), pair(leave), pair(mid), pair(next));
    }
    d + "Z"
}

fn pair(p: Point) -> String {
    let n = |v: f64| {
        let rounded = (v * 10.0).round() / 10.0;
        // Not "-0".
        if rounded == 0.0 { 0.0 } else { rounded }
    };
    format!("{} {}", n(p.x), n(p.y))
}

pub fn cut(shape: PaperShape, w: f64, h: f64, seed: &str, tail: Option<Tail>) -> Path {
    svg_path::parse(&cut_path(shape, w, h, seed, &format!("bow{seed}"), tail)).expect("what was just written can be read")
}

fn outline(shape: PaperShape, w: f64, h: f64, random: &mut Random, tail: Option<Tail>) -> Vec<Corner> {
    let mut boxed = |radius: f64, wander: f64| {
        [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(x, y)| {
            // One after another, in the prototype's order.
            let x = x + random.off(wander);
            let y = y + random.off(wander);
            corner(x, y, radius * (1.0 + random.off(0.08)))
        })
    };
    match shape {
        PaperShape::Cut => {
            let s = (w * 0.08).min(h * 0.16);
            let mut r = || random.next();
            vec![
                corner(r() * s, h * 0.05 * r(), 2.0),
                corner(w - s * r(), -h * 0.04 * r(), 2.0),
                corner(w - s * r() * 0.4, h * (1.0 - 0.07 * r()), 2.0),
                corner(s * (0.4 + r() * 0.6), h, 2.0),
            ]
        }
        PaperShape::Round => boxed(9.0, 1.1).into(),
        PaperShape::Pill => boxed(h / 2.0, 1.0).into(),
        PaperShape::Square => boxed(3.0, 1.4).into(),
        PaperShape::Card => boxed(24.0, 2.4).into(),
        PaperShape::Sheet => boxed(3.0, 3.0).into(),
        PaperShape::Slab => vec![corner(4.0, 0.0, 20.0), corner(w, 5.0, 9.0), corner(w - 5.0, h, 22.0), corner(0.0, h - 4.0, 7.0)],
        PaperShape::Tray => {
            const C: f64 = 15.0;
            vec![
                corner(C, 1.0, 3.0),
                corner(w - C, -1.0, 3.0),
                corner(w + 1.0, C, 3.0),
                corner(w - 1.0, h - C * 1.05, 3.0),
                corner(w - C * 0.95, h + 1.0, 3.0),
                corner(C, h - 1.0, 3.0),
                corner(1.0, h - C, 3.0),
                corner(-1.0, C * 1.06, 3.0),
            ]
        }
        PaperShape::Ticket => {
            const STEPS: u32 = 26;
            let teeth = (0..=STEPS).map(|i| {
                let x = w - w * i as f64 / STEPS as f64 + if i % STEPS != 0 { random.off(0.6) } else { 0.0 };
                corner(x, h - if i % 2 != 0 { 8.0 + random.off(0.6) } else { 0.0 }, 0.8)
            });
            [corner(0.0, 1.0, 5.0), corner(w, -1.0, 5.0)].into_iter().chain(teeth).collect()
        }
        PaperShape::Scrap | PaperShape::Bubble => {
            let mut p = boxed(if shape == PaperShape::Bubble { h * 0.46 } else { 19.0 }, 2.2).to_vec();
            if let Some(tail) = tail {
                let (tip, lean) = if tail.left { (w * 0.17, -7.0) } else { (w * 0.83, 7.0) };
                if tail.below {
                    p.splice(3..3, [corner(tip + 9.0, h, 2.0), corner(tip + lean, h + 12.0, 1.0), corner(tip - 9.0, h, 2.0)]);
                } else {
                    p.splice(1..1, [corner(tip - 9.0, 0.0, 2.0), corner(tip + lean, -12.0, 1.0), corner(tip + 9.0, 0.0, 2.0)]);
                }
            }
            p
        }
    }
}

/// One slip per element: crooked, out of line, or a little off in size. 2 to 8 %, exactly 5 % on average. Wide pieces are judged over
/// 160 units, or a 5 % slip would look like a fall.
pub fn slips(key: &str, items: &[(SlipKind, Size)]) -> Vec<Slip> {
    let mut pick = Random::new(key);
    let mut order: Vec<(f64, usize)> = (0..items.len()).map(|i| (pick.next(), i)).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut result = vec![Slip { percent: 0.0, angle: 0.0, shift: Point::default(), scale: 1.0 }; items.len()];
    for (rank, (_, index)) in order.into_iter().enumerate() {
        let (kind, size) = items[index];
        let percent = 0.02 + 0.06 * (rank as f64 + 0.5) / items.len() as f64;
        let sign = if pick.next() < 0.5 { -1.0 } else { 1.0 };
        let (w, h) = (size.w.max(1.0), size.h);
        let slip = Slip { percent, ..result[index] };
        let sort = match kind {
            SlipKind::Tilt => 0,
            SlipKind::Wide => 1,
            _ => (pick.next() * 3.0) as u32,
        };
        result[index] = match sort {
            0 => Slip { angle: sign * (percent * w.min(160.0) / w).atan().to_degrees(), ..slip },
            1 => {
                let across = if kind == SlipKind::Wide { 1.0 } else { sign };
                Slip { shift: pt(across * percent * w.min(110.0), sign * percent * h.min(40.0)), ..slip }
            }
            _ => Slip { scale: 1.0 + sign * percent, ..slip },
        };
    }
    result
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// What the approved prototype's own code returns in a browser.
    fn golden() -> Value {
        serde_json::from_str(include_str!("../../../../tests/Fuse.Overlay.Tests/golden.json")).unwrap()
    }

    #[test]
    fn hash_and_random_match_the_prototype() {
        let golden = golden();
        for pair in golden["hash"].as_array().unwrap() {
            assert_eq!(hash(pair[0].as_str().unwrap()) as u64, pair[1].as_u64().unwrap());
        }
        let mut random = Random::new("seed");
        for expected in golden["random"].as_array().unwrap() {
            assert!((random.next() - expected.as_f64().unwrap()).abs() < 1e-15);
        }
    }

    #[test]
    fn every_shape_matches_the_prototype() {
        use PaperShape::*;
        let golden = golden();
        let paths = golden["paths"].as_array().unwrap();
        for path in paths {
            let text = |name: &str| path[name].as_str().unwrap();
            let shape = [Cut, Round, Pill, Square, Card, Sheet, Slab, Tray, Ticket, Scrap, Bubble]
                .into_iter()
                .find(|s| format!("{s:?}").eq_ignore_ascii_case(text("shape")))
                .unwrap();
            // The prototype names the side of the target, so "up" has the tail below.
            let tail = path["side"].as_str().map(|side| Tail { below: side == "up", left: path["left"].as_bool().unwrap() });
            let (w, h) = (path["w"].as_f64().unwrap(), path["h"].as_f64().unwrap());
            assert_eq!(cut_path(shape, w, h, text("seed"), text("bow"), tail), text("d"), "{shape:?}");
        }
        assert_eq!(paths.len(), 33);
    }

    #[test]
    fn slips_average_five_percent_and_never_pass_eight() {
        for count in [1, 3, 9] {
            let kinds = [SlipKind::Any, SlipKind::Tilt, SlipKind::Wide];
            let items: Vec<_> = (0..count).map(|i| (kinds[i % 3], Size::new(40.0 + i as f64 * 35.0, 20.0 + i as f64 * 4.0))).collect();
            for seed in 0..200 {
                let slips = slips(&format!("panel{seed}"), &items);
                assert!((slips.iter().map(|s| s.percent).sum::<f64>() / count as f64 - 0.05).abs() < 1e-10);
                for (s, (_, size)) in slips.iter().zip(&items) {
                    assert!((0.02..=0.08).contains(&s.percent));
                    assert!(s.angle.to_radians().tan().abs() <= 0.0801);
                    assert!(s.shift.x.abs() <= 0.08 * size.w + 0.001 && s.shift.y.abs() <= 0.08 * size.h + 0.001);
                    assert!((0.92..=1.08).contains(&s.scale));
                }
            }
        }
    }
}
