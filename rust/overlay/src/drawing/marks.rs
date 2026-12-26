//! The click-through drawing over one monitor: the trail, marks and the brush over what a guide step is about. Everything here is exact.
//! The hand-made look never applies, because it would move things away from what they refer to.

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::{Rc, Weak};
use std::time::Duration;

use fuse_contracts::{MarkKind, PixelPoint, PixelRect};
use fuse_ui::{
    Align, Brush, Canvas, Color, El, Font, HitTest, Image, Matrix, Path, Point, Rect, Size, TextLayout, TextSpec, Timer, drawing,
    each_frame, free, pen, pt, rect,
};

use super::hand::Random;
use super::{ink, smudge};
use crate::placement::{self, MonitorArea};

#[derive(Clone, Debug, PartialEq)]
pub struct CanvasMark {
    pub kind: MarkKind,
    /// Screen pixels.
    pub target: PixelRect,
    pub text: Option<String>,
    pub color: Option<Color>,
}

const CHUNK: usize = 48;
/// How long a missed loop stays: the stroke goes first, its hint after it has been read.
pub const STROKE_FADE: Duration = Duration::from_millis(900);
pub const HINT_STAYS: Duration = Duration::from_millis(2400);
pub const HINT_FADE: Duration = Duration::from_millis(500);
/// Room the stroke leaves around what it is about, in units.
pub const STROKE_PAD: f64 = 7.0;

type Draw = Box<dyn Fn(&mut Canvas)>;

/// One drawing with a place of its own, so changing it redraws no more of the screen than it covers. It is drawn in physical pixels from
/// the monitor's corner; units come in only here.
struct Piece {
    el: El,
    draw: Rc<RefCell<Option<Draw>>>,
    corner: Rc<Cell<Point>>,
    scale: f64,
}

impl Piece {
    fn new(scale: f64) -> Self {
        let (draw, corner) = (Rc::<RefCell<Option<Draw>>>::default(), Rc::<Cell<Point>>::default());
        let (drawn, from) = (draw.clone(), corner.clone());
        let el = drawing(Size::default(), move |_, canvas| {
            if let Some(draw) = &*drawn.borrow() {
                let to_pixels = Matrix::shift(-from.get().x, -from.get().y).then(Matrix::scale(1.0 / scale, 1.0 / scale));
                canvas.with_transform(to_pixels, draw);
            }
        });
        el.show(false);
        Self { el: el.bleed(2.0), draw, corner, scale }
    }
    /// `area` holds all that is drawn, in pixels.
    fn set(&self, area: Rect, draw: impl Fn(&mut Canvas) + 'static) {
        *self.draw.borrow_mut() = Some(Box::new(draw));
        self.corner.set(area.origin());
        self.el.set_at(pt(area.x / self.scale, area.y / self.scale));
        self.el.set_width(Some(area.w / self.scale));
        self.el.set_height(Some(area.h / self.scale));
        self.el.show(true);
        self.el.invalidate_paint();
    }
    fn clear(&self) {
        self.el.show(false);
        *self.draw.borrow_mut() = None;
    }
}

/// The smallest box around these.
fn around(points: impl IntoIterator<Item = Point>) -> Rect {
    let mut points = points.into_iter();
    let first = points.next().unwrap_or_default();
    let (low, high) = points.fold((first, first), |(a, b), p| (pt(a.x.min(p.x), a.y.min(p.y)), pt(b.x.max(p.x), b.y.max(p.y))));
    Rect::between(low, high)
}

/// A loop that did not close, fading.
struct Missed {
    group: El,
    _fading: Timer,
}

/// What the brush is doing now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrushState {
    /// The whole stroke it lays over its target, in screen pixels.
    pub stroke: Option<PixelRect>,
    /// Where its bristles touch, in screen pixels.
    pub tip: Option<PixelPoint>,
    /// How much of the stroke is painted, from 0 to 1.
    pub painted: f64,
}

pub struct CanvasView {
    me: Weak<Self>,
    monitor: MonitorArea,
    root: El,
    view: Piece,
    marks: Piece,
    stroke: Piece,
    brush: Piece,
    border: El,
    ink: El,
    missing: El,
    missed: RefCell<Vec<Missed>>,
    trail: RefCell<Trail>,
    has_marks: Cell<bool>,
    has_view: Cell<bool>,
    state: Cell<BrushState>,
    labels: RefCell<Vec<PixelRect>>,
    faded: RefCell<Rc<dyn Fn()>>,
}

#[derive(Default)]
struct Trail {
    chunk: Vec<Point>,
    /// The newest stretch, still growing.
    open: Option<(Piece, Piece)>,
    extent: Option<Rect>,
}

impl CanvasView {
    pub fn new(monitor: MonitorArea) -> Rc<Self> {
        Rc::new_cyclic(|me| {
            let piece = || Piece::new(monitor.scale);
            let (view, marks, stroke, brush) = (piece(), piece(), piece(), piece());
            // Paint soaks in: its edges are soft, not cut.
            stroke.el.set_blur(1.8);
            let (border, ink, missing) = (free([]), free([]), free([]));
            let layers = [&view.el, &marks.el, &stroke.el, &brush.el, &border, &ink, &missing];
            let root = free(layers.map(El::clone)).hit(HitTest::Nothing);
            Self {
                me: me.clone(),
                monitor,
                root,
                view,
                marks,
                stroke,
                brush,
                border,
                ink,
                missing,
                missed: RefCell::default(),
                trail: RefCell::default(),
                has_marks: Cell::default(),
                has_view: Cell::default(),
                state: Cell::default(),
                labels: RefCell::default(),
                faded: RefCell::new(Rc::new(|| ())),
            }
        })
    }

    pub fn root(&self) -> &El {
        &self.root
    }
    pub fn monitor(&self) -> &MonitorArea {
        &self.monitor
    }
    pub fn is_empty(&self) -> bool {
        !self.has_marks.get()
            && self.brush_state().stroke.is_none()
            && !self.has_view.get()
            && self.ink.children().is_empty()
            && self.missed.borrow().is_empty()
    }
    /// Told when a missed loop has finished fading.
    pub fn on_faded(&self, faded: impl Fn() + 'static) {
        *self.faded.borrow_mut() = Rc::new(faded);
    }
    #[cfg(test)]
    /// How many missed loops are still fading.
    pub fn missed(&self) -> usize {
        self.missed.borrow().len()
    }
    /// Where the labels ended up, in screen pixels.
    pub fn labels(&self) -> Vec<PixelRect> {
        self.labels.borrow().clone()
    }
    pub fn brush_state(&self) -> BrushState {
        self.state.get()
    }

    fn px(&self, units: f64) -> f64 {
        units * self.monitor.scale
    }
    fn whole(&self) -> Rect {
        rect(0.0, 0.0, self.monitor.bounds.width as f64, self.monitor.bounds.height as f64)
    }
    fn local(&self, r: PixelRect) -> Rect {
        let b = self.monitor.bounds;
        rect((r.x - b.x) as f64, (r.y - b.y) as f64, r.width as f64, r.height as f64)
    }
    fn local_point(&self, p: PixelPoint) -> Point {
        pt((p.x - self.monitor.bounds.x) as f64, (p.y - self.monitor.bounds.y) as f64)
    }
    fn outer(&self, r: Rect) -> PixelRect {
        let (x, y) = (r.x.floor() as i32, r.y.floor() as i32);
        let b = self.monitor.bounds;
        PixelRect::new(x + b.x, y + b.y, r.right().ceil() as i32 - x, r.bottom().ceil() as i32 - y)
    }

    // ---- The trail

    /// Only the newest stretch is redrawn, so a long trail costs no more than a short one.
    pub fn add_trail(&self, points: &[PixelPoint]) {
        let mut trail = self.trail.borrow_mut();
        for p in points {
            let p = self.local_point(*p);
            let own = Rect::at(p, Size::default());
            trail.extent = Some(
                trail.extent.map_or(own, |e| Rect::between(pt(e.x.min(p.x), e.y.min(p.y)), pt(e.right().max(p.x), e.bottom().max(p.y)))),
            );
            if trail.chunk.last() == Some(&p) {
                continue;
            }
            trail.chunk.push(p);
            if trail.chunk.len() >= CHUNK {
                self.draw_chunk(&mut trail);
                trail.open = None;
                // The next stretch starts where this one ends.
                trail.chunk.drain(..CHUNK - 1);
            }
        }
        if !trail.chunk.is_empty() {
            self.draw_chunk(&mut trail);
        }
    }
    fn draw_chunk(&self, trail: &mut Trail) {
        let (border, ink) = trail.open.get_or_insert_with(|| {
            let pair = (Piece::new(self.monitor.scale), Piece::new(self.monitor.scale));
            self.border.add(pair.0.el.clone());
            self.ink.add(pair.1.el.clone());
            pair
        });
        let area = around(trail.chunk.iter().copied()).grow(self.px(4.0));
        for (piece, color, width) in [(border, ink::IRON, 6.0), (ink, ink::ORANGE, 3.0)] {
            let points = trail.chunk.clone();
            let line = Path::build(|b| {
                b.move_to(points[0]);
                points[1..].iter().for_each(|p| b.line_to(*p));
                if points.len() == 1 {
                    // A dot still needs a length to get its round ends.
                    b.line_to(points[0] + pt(0.01, 0.0));
                }
            });
            let pen = pen(color, self.px(width));
            piece.set(area, move |canvas| canvas.stroke(&line, &pen));
        }
    }
    pub fn clear_trail(&self) {
        *self.trail.borrow_mut() = Trail::default();
        self.border.set_children([]);
        self.ink.set_children([]);
    }

    /// The trail drawn so far did not close: it fades away, and a line beside it says how to make it count. Answers where the hint is, in
    /// screen pixels.
    pub fn miss_trail(&self, hint: &str, avoid: &[PixelRect]) -> Option<PixelRect> {
        let extent = self.trail.borrow().extent?;
        let pieces: Vec<El> = self.border.children().iter().chain(self.ink.children().iter()).cloned().collect();
        self.clear_trail();
        let tag = self.tag(hint, self.outer(extent), avoid, &[], false);
        let (label, place) = (Piece::new(self.monitor.scale), tag.place);
        label.set(tag.area, move |canvas| tag.draw(canvas));
        let (stroke, label) = (free(pieces), label.el);
        let group = free([stroke.clone(), label.clone()]);
        self.missing.add(group.clone());

        let (me, own) = (self.me.clone(), group.clone());
        let fading = each_frame(move |t| {
            let share = |t: Duration, of: Duration| 1.0 - t.as_secs_f64() / of.as_secs_f64();
            stroke.set_opacity(share(t, STROKE_FADE).max(0.0));
            label.set_opacity(share(t.saturating_sub(HINT_STAYS), HINT_FADE).clamp(0.0, 1.0));
            if t < HINT_STAYS + HINT_FADE {
                return true;
            }
            if let Some(view) = me.upgrade() {
                view.missing.remove(&own);
                view.missed.borrow_mut().retain(|m| m.group != own);
                let faded = view.faded.borrow().clone();
                faded();
            }
            false
        });
        self.missed.borrow_mut().push(Missed { group, _fading: fading });
        Some(place)
    }

    // ---- The area seen another way

    /// Laid exactly over the area. None takes it away.
    pub fn show_view(&self, area: PixelRect, picture: Option<Image>) {
        self.has_view.set(picture.is_some());
        match picture {
            Some(picture) => {
                let area = self.local(area);
                self.view.set(area, move |canvas| canvas.image(&picture, area, None, 1.0));
            }
            None => self.view.clear(),
        }
    }

    // ---- Marks

    pub fn show_marks(&self, marks: &[CanvasMark]) {
        self.has_marks.set(!marks.is_empty());
        self.labels.borrow_mut().clear();
        if marks.is_empty() {
            return self.marks.clear();
        }
        let shapes: Vec<Shape> = marks.iter().filter_map(|m| self.shape(m)).collect();
        let mut tags: Vec<Tag> = vec![];
        for (i, mark) in marks.iter().enumerate() {
            let Some(text) = mark.text.as_deref().filter(|t| !t.trim().is_empty()) else { continue };
            let others: Vec<_> = marks.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, m)| m.target).collect();
            let taken = self.labels();
            let tag = self.tag(text, self.outer(self.anchor(mark)), &taken, &others, mark.kind == MarkKind::Note);
            self.labels.borrow_mut().push(tag.place);
            tags.push(tag);
        }
        let near = marks.iter().map(|m| self.local(m.target).grow(self.px(110.0))).chain(tags.iter().map(|t| t.area));
        let area = near.reduce(Rect::union).unwrap_or_default().intersect(self.whole());
        self.marks.set(area, move |canvas| {
            shapes.iter().for_each(|s| s.draw(canvas));
            // Labels last, so no outline runs through a word.
            tags.iter().for_each(|t| t.draw(canvas));
        });
    }

    /// What a mark's label keeps off.
    fn anchor(&self, mark: &CanvasMark) -> Rect {
        let bounds = self.local(mark.target);
        match mark.kind {
            // The whole arrow, so its name sits past the tail and not on the line.
            MarkKind::Arrow => {
                let tail = self.arrow_tail(bounds);
                around([bounds.origin(), pt(bounds.right(), bounds.bottom()), tail])
            }
            MarkKind::Circle => bounds.grow(self.px(10.0)),
            MarkKind::Highlight | MarkKind::Note => bounds,
            MarkKind::Box | MarkKind::Underline => bounds.grow(self.px(7.0)),
        }
    }

    fn shape(&self, mark: &CanvasMark) -> Option<Shape> {
        let bounds = self.local(mark.target);
        let color = mark.color.unwrap_or(ink::ORANGE);
        let px = |units| self.px(units);
        let cased =
            |path, width: f64, is_dashed| Shape::Cased { path, color, width: px(width), casing: px(width + 3.0), is_dashed, dash: width };
        Some(match mark.kind {
            // A rounded loop, because an ellipse around a line of text cuts through its ends.
            MarkKind::Circle => {
                let around = bounds.grow(px(8.0));
                cased(Path::rounded(around, (around.w.min(around.h) / 2.0).min(px(26.0))), 3.0, false)
            }
            MarkKind::Box => cased(Path::rounded(bounds.grow(px(5.0)), px(3.0)), 2.5, true),
            MarkKind::Underline => {
                let y = bounds.bottom() + px(4.0);
                let line = Path::build(|b| {
                    b.move_to(pt(bounds.x, y));
                    b.line_to(pt(bounds.right(), y));
                });
                cased(line, 3.0, false)
            }
            MarkKind::Highlight => Shape::Highlight { bounds, color, width: px(1.5) },
            MarkKind::Arrow => cased(self.arrow(bounds), 3.0, false),
            // Only its text, next to the thing.
            MarkKind::Note => return None,
        })
    }

    fn arrow(&self, bounds: Rect) -> Path {
        let tail = self.arrow_tail(bounds);
        let inset = self.px(12.0).min(bounds.w / 2.0);
        let y = if tail.y > bounds.bottom() { bounds.bottom() + self.px(4.0) } else { bounds.y - self.px(4.0) };
        let tip = pt(tail.x.clamp(bounds.x + inset, bounds.right() - inset), y);
        let bend = pt(tip.x + (tail.x - tip.x) * 0.1, tip.y + (tail.y - tip.y) * 0.75);
        let way = tip - bend;
        let way = way * (1.0 / way.length().max(1e-9));
        let (across, back) = (pt(-way.y, way.x) * self.px(7.5), way * self.px(11.0));
        Path::build(|b| {
            b.move_to(tail);
            b.quad_to(bend, tip);
            b.move_to(tip - back + across);
            b.line_to(tip);
            b.line_to(tip - back - across);
        })
    }
    /// Where an arrow starts: below and to the left when there is room, otherwise on the roomier side.
    fn arrow_tail(&self, bounds: Rect) -> Point {
        let (reach, margin, middle) = (self.px(64.0), self.px(40.0), bounds.center().x);
        let all = self.whole();
        let is_down = bounds.bottom() + reach + margin <= all.h || bounds.y - reach < margin;
        let is_left = middle - reach >= margin;
        pt(
            (middle + if is_left { -reach } else { reach }).clamp(0.0, all.w),
            (if is_down { bounds.bottom() + reach } else { bounds.y - reach }).clamp(0.0, all.h),
        )
    }

    fn tag(&self, said: &str, anchor: PixelRect, taken: &[PixelRect], others: &[PixelRect], is_note: bool) -> Tag {
        let words = TextLayout::new(&TextSpec {
            text: said.trim().to_owned(),
            font: Font { weight: 600, ..ink::body(self.px(12.5)) },
            runs: vec![],
            max_width: self.px(240.0),
            align: Align::Left,
            wrap: true,
            line_height: None,
            max_lines: Some(6),
        });
        let (pad_x, pad_y) = (self.px(9.0), self.px(4.0));
        let edge = if is_note { self.px(5.0) } else { 0.0 };
        let size = ((words.size().w + pad_x * 2.0 + edge).ceil() as i32, (words.size().h + pad_y * 2.0).ceil() as i32);
        let place = placement::label(anchor, size, &self.monitor, taken, others);
        let bounds = self.local(place);
        Tag {
            place,
            bounds,
            area: bounds.grow(self.px(5.0)),
            words,
            at: pt(bounds.x + pad_x + edge, bounds.y + pad_y),
            is_note,
            edge,
            unit: self.px(1.0),
        }
    }

    // ---- The brush

    /// The end of Tia's cord holds a brush. The first half of `progress` carries it from `cord_start` to the target; the second paints an
    /// orange stroke over it, left to right. No ring, no arrow, no words.
    pub fn show_brush(&self, target: PixelRect, cord_start: PixelPoint, progress: f64) {
        let px = |units| self.px(units);
        let k = progress.clamp(0.0, 1.0);
        let area = self.local(target).grow(px(STROKE_PAD));
        let from = self.local_point(cord_start);
        let (left, right, middle) = (area.x, area.right(), area.center().y);
        let (tip, tilt, painted) = if k < 0.5 {
            // Out along a little arc, slowing as it arrives.
            let q = 1.0 - (1.0 - k / 0.5).powi(3);
            (pt(from.x + (left - from.x) * q, from.y + (middle - from.y) * q - (q * PI).sin() * px(40.0)), -10.0, 0.0)
        } else {
            let q = (k - 0.5) / 0.5;
            (pt(left + (right - left) * q, middle + (q * PI * 3.0).sin() * px(3.0) * (1.0 - q)), (k * 30.0).sin() * 6.0 * (1.0 - q), q)
        };
        let b = self.monitor.bounds;
        let on_screen = PixelPoint::new(tip.x.round_ties_even() as i32 + b.x, tip.y.round_ties_even() as i32 + b.y);
        self.state.set(BrushState { stroke: Some(self.outer(area)), tip: Some(on_screen), painted });
        if painted > 0.0 {
            let room = px(12.0);
            let shown = rect(left - room, area.y - room, (tip.x - left + room).max(0.0), area.h + 2.0 * room);
            let paint = Paint::new(area, target, self.monitor.scale);
            self.stroke.set(shown, move |canvas| canvas.with_clip(shown, |canvas| paint.draw(canvas)));
        } else {
            self.stroke.clear();
        }
        self.draw_brush(from, tip, tilt);
    }
    pub fn hide_brush(&self) {
        self.state.set(BrushState::default());
        self.stroke.clear();
        self.brush.clear();
    }

    /// Tia's striped cord, ending in a small brush with orange bristles, its tip at `tip`.
    fn draw_brush(&self, from: Point, tip: Point, tilt: f64) {
        let px = |units| self.px(units);
        let turn = Matrix::turn_at(tilt, tip);
        let end = turn.apply(tip + pt(px(44.0), px(-44.0)));
        // It hangs down out of the island before it reaches the handle, and never loops off the top of the screen.
        let hang = pt(from.x, from.y + px(70.0));
        let pull = pt(end.x + px(60.0), (end.y - px(60.0)).max(px(6.0)));
        let cord = Path::build(|b| {
            b.move_to(from);
            b.cubic_to(hang, pull, end);
        });
        let bristles = Path::build(|b| {
            b.move_to(pt(0.0, 0.0));
            b.cubic_to(pt(2.0, -7.0), pt(7.0, -13.0), pt(12.0, -19.0));
            b.line_to(pt(19.0, -12.0));
            b.cubic_to(pt(13.0, -7.0), pt(7.0, -2.0), pt(0.0, 0.0));
            b.close();
        });
        let cords = [
            pen(ink::IRON, px(5.5)),
            pen(ink::PAPER, px(3.5)),
            pen(Color::rgb(0xB4, 0x55, 0x2A), px(3.5)).flat().dashed(&[5.0 / 3.5, 7.0 / 3.5]),
        ];
        let unit = px(1.0);
        let area = around([from, hang, pull, end, tip]).grow(px(12.0)).intersect(self.whole());
        self.brush.set(area, move |canvas| {
            cords.iter().for_each(|p| canvas.stroke(&cord, p));
            let held = Matrix::scale(unit, unit).then(Matrix::shift(tip.x, tip.y)).then(turn);
            canvas.with_transform(held, |canvas| {
                canvas.line(pt(23.0, -23.0), pt(44.0, -44.0), &pen(ink::IRON, 6.0));
                canvas.line(pt(15.0, -15.0), pt(24.0, -24.0), &pen(Color::rgb(0x9A, 0x94, 0x8A), 8.0).flat());
                canvas.fill(&bristles, ink::ORANGE);
                canvas.stroke(&bristles, &pen(ink::IRON, 1.8));
            });
        });
    }
}

enum Shape {
    /// Iron under colour, so a line shows on light, dark and busy backgrounds alike.
    Cased {
        path: Path,
        color: Color,
        width: f64,
        casing: f64,
        is_dashed: bool,
        dash: f64,
    },
    Highlight {
        bounds: Rect,
        color: Color,
        width: f64,
    },
}

impl Shape {
    fn draw(&self, canvas: &mut Canvas) {
        match self {
            Self::Cased { path, color, width, casing, is_dashed, dash } => {
                let (under, over) = (pen(ink::IRON, *casing), pen(*color, *width));
                // Dash lengths count in line widths.
                let (under, over) = if *is_dashed { (under.flat(), over.flat().dashed(&[9.0 / dash, 6.0 / dash])) } else { (under, over) };
                canvas.stroke(path, &under);
                canvas.stroke(path, &over);
            }
            Self::Highlight { bounds, color, width } => {
                canvas.fill_rect(*bounds, color.alpha(82));
                canvas.stroke(&Path::rect(*bounds), &pen(*color, *width));
            }
        }
    }
}

struct Tag {
    /// Screen pixels.
    place: PixelRect,
    bounds: Rect,
    /// With its edge and its shadow.
    area: Rect,
    words: TextLayout,
    at: Point,
    is_note: bool,
    edge: f64,
    unit: f64,
}

impl Tag {
    fn draw(&self, canvas: &mut Canvas) {
        let (b, unit) = (self.bounds, self.unit);
        if self.is_note {
            // The same pinned note as on the board: paper, an orange edge, a hard shadow.
            canvas.fill_rect(b.shift(pt(unit * 2.0, unit * 3.0)), ink::IRON);
            canvas.fill_rect(b, ink::PAPER);
            canvas.stroke(&Path::rect(b), &pen(ink::IRON, unit));
            canvas.fill_rect(rect(b.x, b.y, self.edge, b.h), ink::ORANGE);
        } else {
            canvas.fill_rounded(b, unit * 5.0, ink::IRON);
            canvas.stroke(&Path::rounded(b, unit * 5.0), &pen(ink::PAPER, unit));
        }
        canvas.text(self.at, &self.words, if self.is_note { ink::IRON } else { ink::PAPER });
    }
}

/// A loose, slightly uneven band of see-through orange, with a few darker drags of the bristles along it.
struct Paint {
    band: Path,
    drags: [(Point, Point); 3],
    width: f64,
}

impl Paint {
    /// The same target is always painted the same way, so the stroke does not shiver as it grows.
    fn new(area: Rect, target: PixelRect, scale: f64) -> Self {
        let mut random = Random::new(&format!("{} {} {} {}", target.x, target.y, target.width, target.height));
        let mut wobble = |units: f64| (random.next() * 2.0 - 1.0) * units * scale;
        let rise = (area.h * 0.45).min(14.0 * scale);
        let steps = ((area.w / (18.0 * scale)) as usize).max(3);
        let x = |i: usize| area.x + rise * 0.6 + (area.w - rise * 1.2) * i as f64 / steps as f64;
        let middle = area.center().y;
        let mut outline = vec![pt(area.x - 2.0 * scale + wobble(1.5), middle + wobble(2.0))];
        outline.extend((0..=steps).map(|i| pt(x(i), area.y + wobble(2.2))).collect::<Vec<_>>());
        outline.push(pt(area.right() + 3.0 * scale + wobble(2.0), middle + wobble(3.0)));
        outline.extend((0..=steps).rev().map(|i| pt(x(i), area.bottom() + wobble(2.2))).collect::<Vec<_>>());
        // Through the middles, with the points as handles: a soft shape with no corners.
        let n = outline.len();
        let between = |i: usize| outline[i % n].lerp(outline[(i + 1) % n], 0.5);
        let band = Path::build(|b| {
            b.move_to(between(0));
            (1..=n).for_each(|i| b.quad_to(outline[i % n], between(i)));
            b.close();
        });
        let drags = [0.28, 0.52, 0.76].map(|at| {
            let y = area.y + area.h * at + (random.next() * 2.0 - 1.0) * 1.5 * scale;
            let from = area.x + rise * (0.3 + random.next() * 0.4);
            let to = area.right() - rise * (0.2 + random.next() * 0.5);
            (pt(from, y), pt(to, y + (random.next() * 2.0 - 1.0) * 1.5 * scale))
        });
        Self { band, drags, width: (1.5 * scale).max(area.h * 0.09) }
    }
    fn draw(&self, canvas: &mut Canvas) {
        canvas.fill(&self.band, ink::ORANGE.alpha(128));
        let drag = pen(Color::rgb(0xE0, 0x46, 0x00), self.width);
        canvas.with_opacity(0.22, |canvas| self.drags.iter().for_each(|(a, b)| canvas.line(*a, *b, &drag)));
    }
}

pub const GLOW: f64 = 76.0;

/// The soft orange ring that follows the cursor while the keys are held. One cached picture.
pub fn glow() -> El {
    drawing(Size::new(GLOW, GLOW), |_, canvas| {
        let scale = canvas.scale();
        smudge::SMALL.draw(canvas, "glow", rect(14.0, 14.0, 48.0, 48.0), scale, |canvas| {
            let ring = Path::rounded(rect(GLOW / 2.0 - 20.0, GLOW / 2.0 - 20.0, 40.0, 40.0), 20.0);
            canvas.stroke(&ring, &pen(Brush::from(ink::ORANGE), 6.0));
        });
    })
    .hit(HitTest::Nothing)
}
