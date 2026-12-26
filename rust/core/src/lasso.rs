//! Tells a hand-drawn closed loop from an open stroke, a scribble or a click, at any size.

use std::f64::consts::TAU;

use fuse_contracts::{LassoGesture, PixelPoint, PixelRect};

#[cfg(test)]
pub mod tests;

const MIN_SIDE: i32 = 16;
const MIN_AREA: f64 = 400.0;
/// Allowed distance between the two ends, as a share of the loop's diagonal.
const MAX_GAP_RATIO: f64 = 0.20;
const MAX_SMALL_GAP: f64 = 12.0;
const MIN_SWEEP_DEGREES: f64 = 300.0;
/// Area / length². A circle is 0.080, a loop around one long line of text about 0.009, a retraced line near 0.
const MIN_ROUNDNESS: f64 = 0.006;

/// Tries the whole stroke first, then the stroke without the tails left when the user overshoots the starting point.
pub fn detect(stroke: &[PixelPoint], monitor: PixelRect) -> Option<LassoGesture> {
    if stroke.len() < 3 {
        return None;
    }
    let lasso = |points: &[PixelPoint]| closed_loop(points).map(|bounds| LassoGesture { points: points.to_vec(), bounds, monitor });
    lasso(stroke).or_else(|| {
        let ends = Ends::of(stroke);
        ends.crossing(stroke)
            .and_then(|(first, last)| lasso(&stroke[first..last]))
            .or_else(|| lasso(&stroke[..=nearest(stroke, stroke[0], ends.tail_start..stroke.len())]))
            .or_else(|| lasso(&stroke[nearest(stroke, stroke[stroke.len() - 1], 0..ends.head_end + 1)..]))
    })
}

/// Where the first quarter of a stroke's length ends and the last quarter starts: only there can tails be.
struct Ends {
    head_end: usize,
    tail_start: usize,
}

impl Ends {
    fn of(stroke: &[PixelPoint]) -> Self {
        let mut so_far = 0.0;
        let mut lengths = vec![0.0];
        lengths.extend(stroke.windows(2).map(|pair| {
            so_far += distance(pair[0], pair[1]);
            so_far
        }));
        let reaching = |share: f64| lengths.partition_point(|l| *l < so_far * share);
        Self { head_end: reaching(0.25), tail_start: reaching(0.75) }
    }

    fn crossing(&self, stroke: &[PixelPoint]) -> Option<(usize, usize)> {
        (0..self.head_end).find_map(|i| {
            (self.tail_start.max(i + 2)..stroke.len() - 1)
                .rev()
                .find(|&j| cross(stroke[i], stroke[i + 1], stroke[j], stroke[j + 1]))
                .map(|j| (i + 1, j + 1))
        })
    }
}

/// The index in `among` of the point closest to `to`; the first one of equals.
fn nearest(stroke: &[PixelPoint], to: PixelPoint, among: std::ops::Range<usize>) -> usize {
    let start = among.start;
    among.min_by(|a, b| distance(to, stroke[*a]).total_cmp(&distance(to, stroke[*b]))).unwrap_or(start)
}

/// The bounds of the points when they make a closed loop.
fn closed_loop(points: &[PixelPoint]) -> Option<PixelRect> {
    if points.len() < 3 {
        return None;
    }
    let bounds = bounds_of(points);
    if bounds.width < MIN_SIDE || bounds.height < MIN_SIDE {
        return None;
    }
    let gap = distance(points[0], points[points.len() - 1]);
    let diagonal = f64::from(bounds.width).hypot(f64::from(bounds.height));
    if gap > MAX_SMALL_GAP.max(diagonal * MAX_GAP_RATIO) {
        return None;
    }

    let (mut twice_area, mut length) = (0.0, 0.0);
    for (a, b) in sides(points) {
        twice_area += f64::from(a.x) * f64::from(b.y) - f64::from(b.x) * f64::from(a.y);
        length += distance(a, b);
    }
    let area = f64::abs(twice_area) / 2.0;
    let is_loop = area >= MIN_AREA && area / (length * length) >= MIN_ROUNDNESS && sweep_degrees(points, bounds) >= MIN_SWEEP_DEGREES;
    is_loop.then_some(bounds)
}

fn bounds_of(points: &[PixelPoint]) -> PixelRect {
    let first = points[0];
    let (mut left, mut top, mut right, mut bottom) = (first.x, first.y, first.x, first.y);
    for p in points {
        (left, top, right, bottom) = (left.min(p.x), top.min(p.y), right.max(p.x), bottom.max(p.y));
    }
    PixelRect::new(left, top, right - left + 1, bottom - top + 1)
}

/// Each point with the next one, and the last with the first.
fn sides(points: &[PixelPoint]) -> impl Iterator<Item = (PixelPoint, PixelPoint)> {
    points.iter().copied().zip(points.iter().copied().cycle().skip(1))
}

/// How far the stroke travels around a point inside it. The centroid would fail for bent loops, where it can lie outside.
fn sweep_degrees(points: &[PixelPoint], bounds: PixelRect) -> f64 {
    let y = f64::from(bounds.y + bounds.height / 2) + 0.5;
    let x = inside_at(points, y);
    let angle = |p: PixelPoint| (f64::from(p.y) - y).atan2(f64::from(p.x) - x);
    let sweep: f64 = points
        .windows(2)
        .map(|pair| {
            let turn = angle(pair[1]) - angle(pair[0]);
            turn - TAU * (turn / TAU).round_ties_even()
        })
        .sum();
    sweep.abs().to_degrees()
}

/// The middle of the widest part of the loop on the line at `y`.
fn inside_at(points: &[PixelPoint], y: f64) -> f64 {
    let mut crossings: Vec<(f64, i32)> = sides(points)
        .map(|(a, b)| ((f64::from(a.x), f64::from(a.y)), (f64::from(b.x), f64::from(b.y))))
        .filter(|(a, b)| (a.1 < y) != (b.1 < y))
        .map(|(a, b)| (a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1), if a.1 < y { 1 } else { -1 }))
        .collect();
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    // Counting turns instead of pairing crossings keeps a circle drawn twice from looking hollow.
    let (mut x, mut widest, mut turns) = (0.0, -1.0, 0);
    for pair in crossings.windows(2) {
        turns += pair[0].1;
        let width = pair[1].0 - pair[0].0;
        if turns != 0 && width > widest {
            (widest, x) = (width, pair[0].0 + width / 2.0);
        }
    }
    x
}

fn distance(a: PixelPoint, b: PixelPoint) -> f64 {
    f64::from(a.x - b.x).hypot(f64::from(a.y - b.y))
}

/// Touching counts; running along the same line does not.
fn cross(a: PixelPoint, b: PixelPoint, c: PixelPoint, d: PixelPoint) -> bool {
    splits(a, b, c, d) && splits(c, d, a, b)
}

fn splits(a: PixelPoint, b: PixelPoint, p: PixelPoint, q: PixelPoint) -> bool {
    let (s, t) = (side(a, b, p), side(a, b, q));
    s != t && s * t <= 0
}

fn side(a: PixelPoint, b: PixelPoint, p: PixelPoint) -> i64 {
    (i64::from(b.x - a.x) * i64::from(p.y - a.y) - i64::from(b.y - a.y) * i64::from(p.x - a.x)).signum()
}
