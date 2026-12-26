//! The ways elements are put together, and the plain ones they are made of.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::element::*;
use crate::events::*;
use crate::geometry::*;
use crate::paint::*;
use crate::text::*;

macro_rules! any {
    () => {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    };
}

fn no_hit() -> bool {
    false
}

/// One after another, down or across, with the same gap between each two that show.
pub struct Stack {
    is_row: Cell<bool>,
    gap: Cell<f64>,
}

pub fn column(gap: f64, children: impl IntoIterator<Item = El>) -> El {
    El::new(Stack { is_row: Cell::new(false), gap: Cell::new(gap) }).with(children)
}
pub fn row(gap: f64, children: impl IntoIterator<Item = El>) -> El {
    El::new(Stack { is_row: Cell::new(true), gap: Cell::new(gap) }).with(children)
}

impl Stack {
    /// Lays the same things out the other way.
    pub fn turn(&self, el: &El, is_row: bool, gap: f64) {
        if self.is_row.replace(is_row) != is_row || self.gap.replace(gap) != gap {
            self.gap.set(gap);
            el.invalidate_layout();
        }
    }
}

impl Widget for Stack {
    any!();
    fn measure(&self, el: &El, room: Size) -> Size {
        let inner = if self.is_row.get() { Size::new(f64::INFINITY, room.h) } else { Size::new(room.w, f64::INFINITY) };
        let mut size = Size::default();
        let mut gap = 0.0;
        for child in el.children().iter().filter(|c| c.get_visibility() != Visibility::Collapsed) {
            let d = child.measure(inner);
            size = if self.is_row.get() {
                Size::new(size.w + gap + d.w, size.h.max(d.h))
            } else {
                Size::new(size.w.max(d.w), size.h + gap + d.h)
            };
            gap = self.gap.get();
        }
        size
    }
    fn arrange(&self, el: &El, size: Size) {
        let mut at = 0.0;
        for child in el.children().iter().filter(|c| c.get_visibility() != Visibility::Collapsed) {
            let d = child.desired();
            if self.is_row.get() {
                child.arrange(rect(at, 0.0, d.w, size.h));
                at += d.w + self.gap.get();
            } else {
                child.arrange(rect(0.0, at, size.w, d.h));
                at += d.h + self.gap.get();
            }
        }
    }
    fn hits(&self, _: &El, _: Point) -> bool {
        no_hit()
    }
}

/// Across, and on to the next line when there is no more room.
pub struct Wrap {
    gap: Size,
}

pub fn wrap(gap: Size, children: impl IntoIterator<Item = El>) -> El {
    El::new(Wrap { gap }).with(children)
}

impl Wrap {
    fn lines(&self, el: &El, width: f64) -> (Vec<(El, Rect)>, Size) {
        let (mut placed, mut at, mut line, mut size) = (vec![], pt(0.0, 0.0), 0.0f64, Size::default());
        for child in el.children().iter().filter(|c| c.get_visibility() != Visibility::Collapsed) {
            let d = child.desired();
            if at.x > 0.0 && at.x + d.w > width + 1e-6 {
                at = pt(0.0, at.y + line + self.gap.h);
                line = 0.0;
            }
            placed.push((child.clone(), rect(at.x, at.y, d.w, d.h)));
            line = line.max(d.h);
            size = size.max(Size::new(at.x + d.w, at.y + line));
            at.x += d.w + self.gap.w;
        }
        (placed, size)
    }
}

impl Widget for Wrap {
    any!();
    fn measure(&self, el: &El, room: Size) -> Size {
        for child in el.children().iter() {
            child.measure(Size::new(room.w, f64::INFINITY));
        }
        self.lines(el, room.w).1
    }
    fn arrange(&self, el: &El, size: Size) {
        for (child, place) in self.lines(el, size.w).0 {
            child.arrange(place);
        }
    }
    fn hits(&self, _: &El, _: Point) -> bool {
        no_hit()
    }
}

/// One over the other, each in the whole room.
pub struct Layers;

pub fn layers(children: impl IntoIterator<Item = El>) -> El {
    El::new(Layers).with(children)
}

impl Widget for Layers {
    any!();
    fn hits(&self, _: &El, _: Point) -> bool {
        no_hit()
    }
}

/// Rows of equal cells, each as large as the largest child needs. The cells share out any more room there is.
pub struct Uniform {
    columns: usize,
}

pub fn uniform(columns: usize, children: impl IntoIterator<Item = El>) -> El {
    El::new(Uniform { columns: columns.max(1) }).with(children)
}

impl Uniform {
    fn count(&self, el: &El) -> (f64, f64) {
        let shown = el.children().iter().filter(|c| c.get_visibility() != Visibility::Collapsed).count();
        (self.columns as f64, shown.div_ceil(self.columns).max(1) as f64)
    }
}

impl Widget for Uniform {
    any!();
    fn measure(&self, el: &El, room: Size) -> Size {
        let (columns, rows) = self.count(el);
        let cell = Size::new(room.w / columns, room.h / rows);
        let most = el.children().iter().fold(Size::default(), |most, c| most.max(c.measure(cell)));
        Size::new(most.w * columns, most.h * rows)
    }
    fn arrange(&self, el: &El, size: Size) {
        let (columns, rows) = self.count(el);
        let (w, h) = (size.w / columns, size.h / rows);
        for (i, child) in el.children().iter().filter(|c| c.get_visibility() != Visibility::Collapsed).enumerate() {
            child.arrange(rect((i % self.columns) as f64 * w, (i / self.columns) as f64 * h, w, h));
        }
    }
    fn hits(&self, _: &El, _: Point) -> bool {
        no_hit()
    }
}

/// Each where its `at` says, as large as it wants. Takes no room of its own.
pub struct Free;

pub fn free(children: impl IntoIterator<Item = El>) -> El {
    El::new(Free).with(children)
}

impl Widget for Free {
    any!();
    fn measure(&self, el: &El, _: Size) -> Size {
        for child in el.children().iter() {
            child.measure(Size::INFINITE);
        }
        Size::default()
    }
    fn arrange(&self, el: &El, _: Size) {
        for child in el.children().iter() {
            child.arrange(Rect::at(child.get_at(), child.desired()));
        }
    }
    fn hits(&self, _: &El, _: Point) -> bool {
        no_hit()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    /// As large as what is in it.
    Auto,
    Fixed(f64),
    /// A share of what is left.
    Share(f64),
}

/// Columns and rows. A child's `slot` is its column and row, its `span` how many it covers.
pub struct Grid {
    columns: RefCell<Vec<Track>>,
    rows: RefCell<Vec<Track>>,
    found: RefCell<(Vec<f64>, Vec<f64>)>,
}

pub fn grid(columns: &[Track], rows: &[Track], children: impl IntoIterator<Item = El>) -> El {
    let or_one = |t: &[Track]| if t.is_empty() { vec![Track::Share(1.0)] } else { t.to_vec() };
    El::new(Grid { columns: RefCell::new(or_one(columns)), rows: RefCell::new(or_one(rows)), found: RefCell::default() }).with(children)
}

impl Grid {
    pub fn set_columns(&self, el: &El, columns: &[Track]) {
        *self.columns.borrow_mut() = columns.to_vec();
        el.invalidate_layout();
    }
    pub fn set_rows(&self, el: &El, rows: &[Track]) {
        *self.rows.borrow_mut() = rows.to_vec();
        el.invalidate_layout();
    }
}

/// The tracks from `at`, `span` of them, that exist.
fn covered(at: u16, span: u16, count: usize) -> std::ops::Range<usize> {
    let first = (at as usize).min(count - 1);
    first..(first + (span as usize).max(1)).min(count)
}

/// Gives the shares what the others leave. Without a limit a share is only as large as what is in it.
fn share_out(tracks: &[Track], sizes: &mut [f64], room: f64) {
    let shares: f64 = tracks.iter().map(|t| if let Track::Share(s) = t { *s } else { 0.0 }).sum();
    if !room.is_finite() || shares <= 0.0 {
        return;
    }
    let taken: f64 = tracks.iter().zip(sizes.iter()).filter(|(t, _)| !matches!(t, Track::Share(_))).map(|(_, s)| s).sum();
    let left = (room - taken).max(0.0);
    for (t, size) in tracks.iter().zip(sizes) {
        if let Track::Share(s) = t {
            *size = left * s / shares;
        }
    }
}

impl Widget for Grid {
    any!();
    fn measure(&self, el: &El, room: Size) -> Size {
        let (columns, rows) = (self.columns.borrow().clone(), self.rows.borrow().clone());
        let start = |t: &[Track]| t.iter().map(|t| if let Track::Fixed(v) = t { *v } else { 0.0 }).collect::<Vec<_>>();
        let (mut w, mut h) = (start(&columns), start(&rows));
        let children = el.children();
        let cells: Vec<_> = children
            .iter()
            .map(|c| {
                let (at, span) = (c.get_slot(), c.get_span());
                (c, covered(at.0, span.0, columns.len()), covered(at.1, span.1, rows.len()))
            })
            .collect();
        let has = |t: &[Track], r: &std::ops::Range<usize>, share: bool| {
            t[r.clone()].iter().any(|t| matches!(t, Track::Share(_)) == share && (share || *t == Track::Auto))
        };
        // Widths first, for words wrap: what is only as wide as its content, then the shares of what is left.
        for (c, cs, _) in cells.iter().filter(|(_, cs, _)| !has(&columns, cs, true)) {
            let fixed: f64 = w[cs.clone()].iter().sum();
            let all_fixed = columns[cs.clone()].iter().all(|t| matches!(t, Track::Fixed(_)));
            let d = c.measure(Size::new(if all_fixed { fixed } else { room.w }, f64::INFINITY));
            if cs.len() == 1 && columns[cs.start] == Track::Auto {
                w[cs.start] = w[cs.start].max(d.w);
            } else if !all_fixed && d.w > fixed {
                let last = cs.clone().rev().find(|i| columns[*i] == Track::Auto).unwrap_or(cs.start);
                w[last] += d.w - fixed;
            }
        }
        share_out(&columns, &mut w, room.w);
        if !room.w.is_finite() {
            for (c, cs, _) in cells.iter().filter(|(_, cs, _)| cs.len() == 1 && has(&columns, cs, true)) {
                w[cs.start] = w[cs.start].max(c.measure(Size::INFINITE).w);
            }
        }
        // Then heights, each child in the width it has now.
        let width = |cs: &std::ops::Range<usize>| w[cs.clone()].iter().sum::<f64>();
        let has_limit = room.h.is_finite();
        for (c, cs, rs) in cells.iter().filter(|(_, _, rs)| !has(&rows, rs, true) || !has_limit) {
            let fixed: f64 = h[rs.clone()].iter().sum();
            let all_fixed = rows[rs.clone()].iter().all(|t| matches!(t, Track::Fixed(_)));
            let d = c.measure(Size::new(width(cs), if all_fixed { fixed } else { room.h }));
            if !all_fixed && d.h > fixed {
                let last = rs.clone().rev().find(|i| !matches!(rows[*i], Track::Fixed(_))).unwrap_or(rs.start);
                h[last] += d.h - fixed;
            }
        }
        share_out(&rows, &mut h, room.h);
        let mut used = Size::new(w.iter().sum(), h.iter().sum());
        if has_limit || room.w.is_finite() {
            // A share is all of what is left when placed, but the grid only asks for what its content needs.
            let (mut need_w, mut need_h) = (w.clone(), h.clone());
            for (t, n) in columns.iter().zip(&mut need_w).chain(rows.iter().zip(&mut need_h)) {
                if matches!(t, Track::Share(_)) {
                    *n = 0.0;
                }
            }
            for (c, cs, rs) in &cells {
                let d =
                    c.measure(Size::new(width(cs), if has(&rows, rs, true) && has_limit { h[rs.clone()].iter().sum() } else { room.h }));
                if cs.len() == 1 && has(&columns, cs, true) {
                    need_w[cs.start] = need_w[cs.start].max(d.w);
                }
                if rs.len() == 1 && has(&rows, rs, true) {
                    need_h[rs.start] = need_h[rs.start].max(d.h);
                }
            }
            used = Size::new(need_w.iter().sum(), need_h.iter().sum());
        }
        *self.found.borrow_mut() = (w, h);
        used
    }
    fn arrange(&self, el: &El, size: Size) {
        let (mut w, mut h) = self.found.borrow().clone();
        share_out(&self.columns.borrow(), &mut w, size.w);
        share_out(&self.rows.borrow(), &mut h, size.h);
        let from = |sizes: &[f64], r: &std::ops::Range<usize>| (sizes[..r.start].iter().sum::<f64>(), sizes[r.clone()].iter().sum::<f64>());
        for c in el.children().iter() {
            let (at, span) = (c.get_slot(), c.get_span());
            let ((x, cw), (y, ch)) = (from(&w, &covered(at.0, span.0, w.len())), from(&h, &covered(at.1, span.1, h.len())));
            c.arrange(rect(x, y, cw, ch));
        }
    }
    fn hits(&self, _: &El, _: Point) -> bool {
        no_hit()
    }
}

/// Paper to put something on: a fill, an edge, round corners and room inside.
#[derive(Default)]
pub struct Card {
    fill: RefCell<Option<Brush>>,
    edge: RefCell<Option<Pen>>,
    radius: Cell<f64>,
    padding: Cell<Edges>,
}

impl Card {
    pub fn set_fill(&self, el: &El, fill: Option<Brush>) {
        *self.fill.borrow_mut() = fill;
        el.invalidate_paint();
    }
    pub fn set_edge(&self, el: &El, edge: Option<Pen>) {
        *self.edge.borrow_mut() = edge;
        el.invalidate_layout();
    }
    fn inset(&self) -> Edges {
        let (p, w) = (self.padding.get(), self.edge.borrow().as_ref().map_or(0.0, |e| e.width));
        edges(p.left + w, p.top + w, p.right + w, p.bottom + w)
    }
}

pub fn card(fill: Option<Brush>, edge: Option<Pen>, radius: f64, padding: Edges, child: El) -> El {
    El::new(Card { fill: RefCell::new(fill), edge: RefCell::new(edge), radius: Cell::new(radius), padding: Cell::new(padding) })
        .with([child])
}

/// Only room around something.
pub fn padded(padding: Edges, child: El) -> El {
    card(None, None, 0.0, padding, child)
}

impl Widget for Card {
    any!();
    fn measure(&self, el: &El, room: Size) -> Size {
        let i = self.inset();
        let inner = stacked_measure(el, Size::new((room.w - i.width()).max(0.0), (room.h - i.height()).max(0.0)));
        Size::new(inner.w + i.width(), inner.h + i.height())
    }
    fn arrange(&self, el: &El, size: Size) {
        let i = self.inset();
        let inner = rect(i.left, i.top, (size.w - i.width()).max(0.0), (size.h - i.height()).max(0.0));
        el.children().iter().for_each(|c| c.arrange(inner));
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let all = Rect::at(Point::default(), el.size());
        if let Some(fill) = &*self.fill.borrow() {
            canvas.fill_rounded(all, self.radius.get(), fill.clone());
        }
        if let Some(edge) = &*self.edge.borrow() {
            // The line lies inside the bounds.
            canvas.stroke_rounded(all.grow(-edge.width / 2.0), (self.radius.get() - edge.width / 2.0).max(0.0), edge);
        }
    }
    fn hits(&self, el: &El, at: Point) -> bool {
        self.fill.borrow().is_some() && Rect::at(Point::default(), el.size()).contains(at)
    }
}

type Draw = Box<dyn Fn(&El, &mut Canvas)>;

/// Something drawn by hand, of a fixed size or as large as its room.
pub struct Drawing {
    size: Cell<Size>,
    draw: Draw,
}

pub fn drawing(size: Size, draw: impl Fn(&El, &mut Canvas) + 'static) -> El {
    El::new(Drawing { size: Cell::new(size), draw: Box::new(draw) })
}

impl Widget for Drawing {
    any!();
    fn measure(&self, _: &El, _: Size) -> Size {
        self.size.get()
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        (self.draw)(el, canvas);
    }
}

/// Words that wrap.
pub struct Text {
    spec: RefCell<TextSpec>,
    ready: RefCell<Option<Rc<TextLayout>>>,
}

pub fn text(spec: TextSpec) -> El {
    let name = spec.text.clone();
    El::new(Text { spec: RefCell::new(spec), ready: RefCell::default() }).role(Role::Text).name(&name).hit(HitTest::Nothing)
}

impl Text {
    /// Changes what it says or how it looks.
    pub fn change(&self, el: &El, change: impl FnOnce(&mut TextSpec)) {
        let mut spec = self.spec.borrow().clone();
        change(&mut spec);
        if spec == *self.spec.borrow() {
            return;
        }
        el.set_name(&spec.text);
        *self.spec.borrow_mut() = spec;
        *self.ready.borrow_mut() = None;
        el.invalidate_layout();
    }
    pub fn said(&self) -> String {
        self.spec.borrow().text.clone()
    }
    fn layout(&self, width: f64) -> Rc<TextLayout> {
        let mut spec = self.spec.borrow_mut();
        let mut ready = self.ready.borrow_mut();
        if let Some(found) = ready.as_ref().filter(|_| spec.max_width == width) {
            return found.clone();
        }
        spec.max_width = width;
        let made = Rc::new(TextLayout::new(&spec));
        *ready = Some(made.clone());
        made
    }
}

impl Widget for Text {
    any!();
    fn measure(&self, _: &El, room: Size) -> Size {
        self.layout(room.w).size()
    }
    fn arrange(&self, _: &El, size: Size) {
        let ready = self.ready.borrow().clone();
        // Words that fit on the lines they were given stay; aligned ones need to know the real width.
        let is_left = self.spec.borrow().align == Align::Left;
        if ready.is_none_or(|r| !is_left || r.size().w > size.w + 0.01) {
            self.layout(size.w);
        }
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let ready = self.ready.borrow().clone();
        if let Some(words) = ready {
            for run in &self.spec.borrow().runs {
                if let Some(back) = run.back {
                    words.boxes(run.range.clone()).into_iter().for_each(|b| canvas.fill_rect(b, back));
                }
            }
            canvas.text(Point::default(), &words, el.ink_here());
        }
    }
}

/// A picture, as large as it fits without being stretched out of shape.
pub struct Picture {
    image: RefCell<Image>,
}

pub fn image(image: Image) -> El {
    El::new(Picture { image: RefCell::new(image) }).role(Role::Image)
}

impl Picture {
    pub fn set(&self, el: &El, image: Image) {
        *self.image.borrow_mut() = image;
        el.invalidate_layout();
    }
    fn fit(&self, room: Size) -> Size {
        let i = self.image.borrow();
        let (w, h) = (i.width().max(1) as f64, i.height().max(1) as f64);
        let k = (room.w / w).min(room.h / h);
        if k.is_finite() { Size::new(w * k, h * k) } else { Size::new(w, h) }
    }
}

impl Widget for Picture {
    any!();
    fn measure(&self, _: &El, room: Size) -> Size {
        self.fit(room)
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let (all, size) = (el.size(), self.fit(el.size()));
        canvas.image(&self.image.borrow(), rect((all.w - size.w) / 2.0, (all.h - size.h) / 2.0, size.w, size.h), None, 1.0);
    }
}

/// Shows part of something taller, and moves it with the wheel, the bar or the keyboard.
pub struct Scroll {
    offset: Cell<f64>,
    grabbed: Cell<Option<f64>>,
    bar: Color,
}

const BAR: f64 = 9.0;
/// What one notch of the wheel moves: three lines, as WPF does.
const NOTCH: f64 = 48.0;

pub fn scroll(bar: Color, child: El) -> El {
    El::new(Scroll { offset: Cell::default(), grabbed: Cell::default(), bar }).clips(true).with([child])
}

impl Scroll {
    fn content(&self, el: &El) -> f64 {
        el.children().first().map_or(0.0, |c| c.desired().h)
    }
    /// How far it can go.
    pub fn most(&self, el: &El) -> f64 {
        (self.content(el) - el.size().h).max(0.0)
    }
    pub fn offset(&self) -> f64 {
        self.offset.get()
    }
    pub fn go_to(&self, el: &El, offset: f64) {
        let to = offset.clamp(0.0, self.most(el));
        if self.offset.replace(to) != to {
            el.invalidate_place();
            el.invalidate_paint();
        }
    }
    pub fn is_at_end(&self, el: &El) -> bool {
        self.offset.get() >= self.most(el) - 2.0
    }
    pub(crate) fn show(&self, el: &El, part: Rect) {
        let (view, now) = (el.size().h, self.offset.get());
        if part.y < 0.0 {
            self.go_to(el, now + part.y);
        } else if part.bottom() > view {
            self.go_to(el, now + (part.bottom() - view).min(part.y));
        }
    }
    /// The bar's thumb, in the element's own units, when there is anything to scroll.
    fn thumb(&self, el: &El) -> Option<Rect> {
        let (size, most) = (el.size(), self.most(el));
        if most < 0.5 {
            return None;
        }
        let h = (size.h * size.h / self.content(el)).max(20.0).min(size.h);
        Some(rect(size.w - BAR, (size.h - h) * self.offset.get() / most, BAR, h))
    }
    fn own(el: &El, at: Point) -> Point {
        el.to_window().inverse().map_or(at, |m| m.apply(at))
    }
}

impl Widget for Scroll {
    any!();
    fn measure(&self, el: &El, room: Size) -> Size {
        let Some(child) = el.children().first().cloned() else { return Size::default() };
        let mut d = child.measure(Size::new(room.w, f64::INFINITY));
        if d.h > room.h + 0.01 {
            // The bar takes its room only when there is one.
            d = child.measure(Size::new((room.w - BAR).max(0.0), f64::INFINITY));
            d.w += BAR;
        }
        Size::new(d.w, d.h.min(room.h))
    }
    fn arrange(&self, el: &El, size: Size) {
        let Some(child) = el.children().first().cloned() else { return };
        let bar = if child.desired().h > size.h + 0.01 { BAR } else { 0.0 };
        self.offset.set(self.offset.get().clamp(0.0, (child.desired().h - size.h).max(0.0)));
        child.arrange(rect(0.0, -self.offset.get(), (size.w - bar).max(0.0), child.desired().h.max(size.h)));
    }
    fn paint_over(&self, el: &El, canvas: &mut Canvas) {
        if let Some(t) = self.thumb(el) {
            canvas.fill_rounded(rect(t.x + 2.0, t.y, 5.0, t.h), 2.5, self.bar);
        }
    }
    fn event(&self, el: &El, event: &Event) -> bool {
        match event {
            Event::Wheel { by, .. } if self.most(el) > 0.5 => {
                self.go_to(el, self.offset.get() - by * NOTCH);
                true
            }
            Event::Down { at, button: Button::Left, .. } => {
                let (at, Some(thumb)) = (Self::own(el, *at), self.thumb(el)) else { return false };
                if at.x < thumb.x {
                    return false;
                }
                if at.y >= thumb.y && at.y < thumb.bottom() {
                    self.grabbed.set(Some(at.y - thumb.y));
                    el.capture();
                } else {
                    let page = el.size().h * if at.y < thumb.y { -1.0 } else { 1.0 };
                    self.go_to(el, self.offset.get() + page);
                }
                true
            }
            Event::Move { at, .. } => {
                let (Some(held), Some(thumb)) = (self.grabbed.get(), self.thumb(el)) else { return false };
                let way = (el.size().h - thumb.h).max(1.0);
                self.go_to(el, (Self::own(el, *at).y - held) / way * self.most(el));
                true
            }
            Event::Up { .. } if self.grabbed.take().is_some() => {
                el.release_capture();
                true
            }
            Event::CaptureLost => {
                self.grabbed.set(None);
                false
            }
            Event::KeyDown { key: Key::PAGE_DOWN, .. } if self.most(el) > 0.5 => {
                self.go_to(el, self.offset.get() + el.size().h);
                true
            }
            Event::KeyDown { key: Key::PAGE_UP, .. } if self.most(el) > 0.5 => {
                self.go_to(el, self.offset.get() - el.size().h);
                true
            }
            _ => false,
        }
    }
}
