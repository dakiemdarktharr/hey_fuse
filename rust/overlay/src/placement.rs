//! Where things go. Pure arithmetic in physical pixels, so every corner and scale can be tested.

use fuse_contracts::{PixelPoint, PixelRect, Screenshot};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorArea {
    /// Physical pixels.
    pub bounds: PixelRect,
    /// Bounds without the taskbar.
    pub work: PixelRect,
    /// Physical pixels per unit: 1.25 at 125 %.
    pub scale: f64,
}

/// The monitor that holds the point, or the nearest one. There is always at least one monitor; the stage sees to that.
pub fn monitor_at(monitors: &[MonitorArea], point: PixelPoint) -> MonitorArea {
    *monitors
        .iter()
        .find(|m| m.bounds.contains(point))
        .or_else(|| monitors.iter().min_by_key(|m| distance(m.bounds, point)))
        .expect("the stage never gives an empty list of monitors")
}

/// The main display: the one that holds the desktop's origin. Windows lists monitors in no particular order.
pub fn primary(monitors: &[MonitorArea]) -> MonitorArea {
    monitor_at(monitors, PixelPoint::default())
}

/// A label next to its target: above, below, right, left; always on the monitor, off the target and off other labels when possible.
/// `others` is what other marks point at: kept clear when there is room, so a label never hides the thing another mark is about.
pub fn label(target: PixelRect, size: (i32, i32), m: &MonitorArea, taken: &[PixelRect], others: &[PixelRect]) -> PixelRect {
    let ((w, h), gap, area) = (size, px(6.0, m), m.bounds);
    let (over, under, end_aligned) = (target.y - gap - h, target.bottom() + gap, target.right() - w);
    let spots = [
        (target.x, over),
        (target.x, under),
        (end_aligned, over),
        (end_aligned, under),
        (target.right() + gap, target.y),
        (target.x - gap - w, target.y),
        // One row further out, for a second label in a corner.
        (target.x, over - h - gap),
        (target.x, under + h + gap),
    ]
    .map(|(x, y)| PixelRect::new(fit(x, area.x, area.right() - w), fit(y, area.y, area.bottom() - h), w, h));
    let is_off = |r: &PixelRect, all: &[PixelRect]| !all.iter().any(|o| overlap(*o, *r));
    let is_good = |r: &&PixelRect| !overlap(**r, target) && is_off(r, taken);
    *spots
        .iter()
        .filter(is_good)
        .find(|r| is_off(r, others))
        .or_else(|| spots.iter().find(is_good))
        // Crowded: still never on its own target, if any spot allows it.
        .or_else(|| spots.iter().find(|r| !overlap(**r, target)))
        .unwrap_or(&spots[0])
}

/// Image pixels of a capture to screen pixels, right and bottom edges included.
pub fn to_screen(source: &Screenshot, image: PixelRect) -> PixelRect {
    let b = source.screen_bounds;
    let (sx, sy) = (b.width as f64 / source.width as f64, b.height as f64 / source.height as f64);
    let at = |v: i32, by: f64| (v as f64 * by).round_ties_even() as i32;
    let (left, top, right, bottom) = (at(image.x, sx), at(image.y, sy), at(image.right(), sx), at(image.bottom(), sy));
    PixelRect::new(b.x + left, b.y + top, right - left, bottom - top)
}

pub fn overlap(a: PixelRect, b: PixelRect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

pub fn px(units: f64, m: &MonitorArea) -> i32 {
    (units * m.scale).round_ties_even() as i32
}

pub fn fit(value: i32, low: i32, high: i32) -> i32 {
    if high < low { low } else { value.clamp(low, high) }
}

fn distance(r: PixelRect, p: PixelPoint) -> i64 {
    let off = |low: i32, at: i32, high: i32| (low as i64 - at as i64).max(at as i64 - (high as i64 - 1)).max(0);
    let (dx, dy) = (off(r.x, p.x, r.right()), off(r.y, p.y, r.bottom()));
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests;
