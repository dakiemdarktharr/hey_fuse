//! Where things go. Pure arithmetic in physical pixels, so every corner and scale can be tested.

use fuse_contracts::{PixelPoint, PixelRect, Screenshot};
use fuse_ui::Size;

use crate::drawing::tia::{BODY, PointDirection, tip_offset};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorArea {
    /// Physical pixels.
    pub bounds: PixelRect,
    /// Bounds without the taskbar.
    pub work: PixelRect,
    /// Physical pixels per unit: 1.25 at 125 %.
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelSide {
    Above,
    Below,
    Beside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelPlace {
    /// Where the paper itself goes, without its shadow.
    pub bounds: PixelRect,
    pub side: PanelSide,
    pub is_tia_on_left: bool,
    /// The tallest the panel may become on this side.
    pub room: i32,
}

/// Gaps in units.
const GAP: f64 = 12.0;
const EDGE: f64 = 12.0;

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

/// Above Tia if it fits, then below, then beside, so a panel never covers her. Stays off `keep_clear` when one of those does.
/// `size` is in units. `centred` hangs it from the island at the top: centred under it rather than lined up with one of its edges.
pub fn panel(tia: PixelRect, size: Size, m: &MonitorArea, keep_clear: Option<PixelRect>, centred: bool) -> PanelPlace {
    let (gap, edge) = (px(GAP, m), px(EDGE, m));
    // Rounded up: half a pixel too little and the paper is cut off at its edge.
    let up = |units: f64| (units * m.scale - 1e-6).ceil() as i32;
    let (w, h) = (up(size.w), up(size.h));
    let work = m.work;
    let (left, top, right, bottom) = (work.x + edge, work.y + edge, work.right() - edge, work.bottom() - edge);
    let on_left = tia.center().x < work.center().x;
    let x = if centred {
        tia.center().x - w / 2
    } else if on_left {
        tia.x
    } else {
        tia.right() - w
    };
    let x = fit(x, left, right - w);

    let (room_above, room_below) = (tia.y - gap - top, bottom - (tia.bottom() + gap));
    let (above, below) = (h.clamp(1, room_above.max(1)), h.clamp(1, room_below.max(1)));
    let beside = h.min(bottom - top);
    let beside_x = if on_left { tia.right() + gap } else { tia.x - gap - w };
    let place = |bounds, side, room| PanelPlace { bounds, side, is_tia_on_left: on_left, room };
    let places = [
        place(PixelRect::new(x, tia.y - gap - above, w, above), PanelSide::Above, room_above),
        place(PixelRect::new(x, tia.bottom() + gap, w, below), PanelSide::Below, room_below),
        place(
            PixelRect::new(fit(beside_x, left, right - w), fit(tia.center().y - beside / 2, top, bottom - beside), w, beside),
            PanelSide::Beside,
            bottom - top,
        ),
    ];
    let fits = |p: &&PanelPlace| p.room >= h && !overlap(p.bounds, tia);
    let is_clear = |p: &&PanelPlace| keep_clear.is_none_or(|c| !overlap(p.bounds, c));
    // Nothing fits whole: take the roomier side and let the panel scroll.
    let roomier = if room_above >= room_below { places[0] } else { places[1] };
    *places.iter().filter(fits).find(is_clear).or_else(|| places.iter().find(fits)).unwrap_or(&roomier)
}

/// Beside the cursor, flipped at the screen edge so she never hides what it points at.
pub fn beside_cursor(cursor: PixelPoint, m: &MonitorArea) -> PixelPoint {
    let (w, h, dx, dy) = (px(BODY.w, m), px(BODY.h, m), px(18.0, m), px(16.0, m));
    let x = if cursor.x + dx + w <= m.work.right() { cursor.x + dx } else { cursor.x - dx - w };
    let y = if cursor.y + dy + h <= m.work.bottom() { cursor.y + dy } else { cursor.y - dy - h };
    keep_tia(PixelPoint::new(x, y), m)
}

pub fn keep_tia(at: PixelPoint, m: &MonitorArea) -> PixelPoint {
    let (w, h, edge, work) = (px(BODY.w, m), px(BODY.h, m), px(8.0, m), m.work);
    PixelPoint::new(fit(at.x, work.x + edge, work.right() - edge - w), fit(at.y, work.y + edge, work.bottom() - edge - h))
}

pub fn tia_body(at: PixelPoint, m: &MonitorArea) -> PixelRect {
    PixelRect::new(at.x, at.y, px(BODY.w, m), px(BODY.h, m))
}

/// A spot where Tia and a panel of this size both stay off the circled region, or where she already is when there is none.
pub fn beside_region(region: PixelRect, size: Size, now: PixelPoint, m: &MonitorArea) -> PixelPoint {
    let (gap, w, h, work) = (px(GAP, m), px(BODY.w, m), px(BODY.h, m), m.work);
    let (right, left, below, above) = (region.right() + gap, region.x - gap - w, region.bottom() + gap, region.y - gap - h);
    let (bottom_aligned, end) = (region.bottom() - h, region.right() - w);
    let spots = [
        (now.x, now.y),
        (right, bottom_aligned),
        (left, bottom_aligned),
        (right, region.y),
        (left, region.y),
        (end, below),
        (region.x, below),
        (end, above),
        (region.x, above),
        // The far edge leaves room for a wide panel between her and the region.
        (work.right(), bottom_aligned),
        (work.x, bottom_aligned),
        (work.right(), work.bottom()),
        (work.x, work.bottom()),
    ];
    spots
        .iter()
        .map(|&(x, y)| keep_tia(PixelPoint::new(x, y), m))
        .find(|&kept| {
            let body = tia_body(kept, m);
            let place = panel(body, size, m, Some(region), false).bounds;
            !overlap(body, region) && !overlap(place, region) && !overlap(place, body)
        })
        .unwrap_or_else(|| keep_tia(now, m))
}

/// Puts Tia so her tip touches the edge of the target without covering it.
pub fn pointing(target: PixelRect, m: &MonitorArea) -> (PixelPoint, PointDirection) {
    use PointDirection::*;
    // Clears the ring drawn around the target.
    let gap = px(9.0, m);
    let (under, over, middle) = (target.bottom() + gap, target.y - gap, target.center());
    let from_tip = |x: i32, y: i32, direction| {
        let offset = tip_offset(direction);
        PixelPoint::new(x - px(offset.x, m), y - px(offset.y, m))
    };
    let ways = [
        (UpRight, middle.x, under),
        (UpLeft, middle.x, under),
        (DownRight, middle.x, over),
        (DownLeft, middle.x, over),
        // Full-height targets leave no room above or below.
        (UpRight, target.x - gap, middle.y),
        (UpLeft, target.right() + gap, middle.y),
    ];
    ways.iter()
        .map(|&(direction, x, y)| (from_tip(x, y, direction), direction))
        .find(|&(at, _)| keep_tia(at, m) == at)
        // The target fills the screen: point at its middle from inside.
        .unwrap_or_else(|| (keep_tia(from_tip(middle.x, middle.y, UpRight), m), UpRight))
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
