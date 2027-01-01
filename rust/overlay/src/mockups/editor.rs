//! What the user does to a rebuilt screen, without any window. Every point and size is in image pixels of the mockup's source picture.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use fuse_contracts::{Mockup, MockupArrangement, MockupElement, MockupKind, MockupMotion, MockupNote, PixelPoint, PixelRect};

use super::art;
use super::live_check::is_arranged;
use super::live_tree::{LiveTree, by_id, holds, smallest};
use crate::drawing::ink;
use crate::drawing::pixels::{area, hex};

/// Elements smaller than this cannot be made by resizing.
pub const SMALLEST: i32 = 4;
/// Elements covering this much of the picture are its background: the pointer goes through them, so a loop can start there.
pub const BACKGROUND_SHARE: f64 = 0.85;

/// The edges a handle moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

/// A handle on the selected element's frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Resize(Sides),
    Turn,
}

/// A line another element's edge or middle lies on, shown while something snaps to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    pub is_vertical: bool,
    pub at: i32,
}

/// How a press is meant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Press {
    #[default]
    Plain,
    /// Draw a loop even when the press is on an element: with the right button, or with Alt held.
    Loop,
    /// With Shift held: puts the element into the selection, or takes it out.
    Add,
}

enum Gesture {
    /// With what goes along, settled when the move begins, so what it passes over on the way stays.
    Move(MockupElement, HashSet<String>),
    Resize(MockupElement, Sides),
    Turn(MockupElement),
    Loop,
}

/// The user's own changes, each drag or held arrow key once. Fuse's changes, undo and redo do not count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub moves: u32,
    pub resizes: u32,
    pub retypes: u32,
    pub motions_set: u32,
    pub turns: u32,
    pub recolours: u32,
    pub arranges: u32,
    pub removals: u32,
}

pub struct Editor {
    history: Vec<Rc<Mockup>>,
    now: usize,
    merge_key: Option<String>,
    draft: Option<Rc<Mockup>>,
    homes: HashMap<String, PixelRect>,
    press: Option<(PixelPoint, Gesture)>,
    ring: Option<Vec<PixelPoint>>,
    /// The loop there was before the one being drawn.
    earlier: Option<Vec<PixelPoint>>,
    selected: Option<String>,
    /// What was added to `selected` with Shift.
    also: Vec<String>,
    /// What goes along with the arrow keys, settled when the move begins.
    nudged: HashSet<String>,
    hover: Option<String>,
    guides: Vec<Guide>,
    unit: f64,
    counts: Counts,
    tree: OnceCell<LiveTree>,
}

/// What a colour goes to is the letters of words, not a ground. Pictures have neither.
pub fn is_ink(e: &MockupElement) -> bool {
    matches!(e.kind, MockupKind::Text | MockupKind::Title | MockupKind::Icon | MockupKind::Line)
}

pub fn handles(b: PixelRect) -> [(Sides, PixelPoint); 8] {
    let (l, t, r, d, c) = (b.x, b.y, b.right(), b.bottom(), b.center());
    let side = |left, top, right, bottom| Sides { left, top, right, bottom };
    [
        (side(true, true, false, false), PixelPoint::new(l, t)),
        (side(false, true, true, false), PixelPoint::new(r, t)),
        (side(true, false, false, true), PixelPoint::new(l, d)),
        (side(false, false, true, true), PixelPoint::new(r, d)),
        (side(false, true, false, false), PixelPoint::new(c.x, t)),
        (side(false, false, false, true), PixelPoint::new(c.x, d)),
        (side(true, false, false, false), PixelPoint::new(l, c.y)),
        (side(false, false, true, false), PixelPoint::new(r, c.y)),
    ]
}

fn round(v: f64) -> i32 {
    v.round_ties_even() as i32
}

fn middle(r: PixelRect) -> (f64, f64) {
    (r.x as f64 + r.width as f64 / 2.0, r.y as f64 + r.height as f64 / 2.0)
}

/// `x` and `y` turned around 0, 0.
fn turned(x: f64, y: f64, degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

/// The point as the element sees it when it is not turned.
fn level(e: &MockupElement, at: PixelPoint) -> PixelPoint {
    if e.angle == 0.0 {
        return at;
    }
    let (mx, my) = middle(e.bounds);
    let (x, y) = turned(at.x as f64 - mx, at.y as f64 - my, -e.angle);
    PixelPoint::new(round(mx + x), round(my + y))
}

fn shifted(r: PixelRect, dx: i32, dy: i32) -> PixelRect {
    PixelRect { x: r.x + dx, y: r.y + dy, ..r }
}

/// The page with every element passed through `change`.
fn each(page: &Mockup, change: impl Fn(&MockupElement) -> MockupElement) -> Mockup {
    Mockup { elements: page.elements.iter().map(change).collect(), ..page.clone() }
}

fn with(page: &Mockup, changed: &HashMap<String, MockupElement>) -> Mockup {
    each(page, |e| changed.get(&e.id).unwrap_or(e).clone())
}

fn part<'a>(page: &'a Mockup, id: &str) -> Option<&'a MockupElement> {
    page.elements.iter().find(|e| e.id == id)
}

fn with_one(page: &Mockup, element: MockupElement) -> Mockup {
    each(page, |e| if e.id == element.id { element.clone() } else { e.clone() })
}

pub(super) fn union(boxes: &[PixelRect]) -> PixelRect {
    let least = |of: fn(&PixelRect) -> i32| boxes.iter().map(of).min().unwrap_or_default();
    let most = |of: fn(&PixelRect) -> i32| boxes.iter().map(of).max().unwrap_or_default();
    let (left, top) = (least(|b| b.x), least(|b| b.y));
    PixelRect::new(left, top, most(|b| b.right()) - left, most(|b| b.bottom()) - top)
}

fn bounds_of(points: &[PixelPoint]) -> PixelRect {
    union(&points.iter().map(|p| PixelRect::new(p.x, p.y, 0, 0)).collect::<Vec<_>>())
}

/// Things to switch between a row and a column, each with what belongs to it.
struct Group {
    things: Vec<Vec<MockupElement>>,
    is_row: bool,
}

/// Things that overlap along one direction belong together, such as a picture with its words under it.
fn clumps(things: &[MockupElement], span: impl Fn(PixelRect) -> (i32, i32)) -> Vec<Vec<MockupElement>> {
    let mut sorted: Vec<_> = things.iter().collect();
    sorted.sort_by_key(|e| span(e.bounds).0);
    let mut clumps: Vec<Vec<MockupElement>> = vec![];
    let mut end = i32::MIN;
    for e in sorted {
        let (from, to) = span(e.bounds);
        match clumps.last_mut() {
            Some(last) if from < end => last.push(e.clone()),
            _ => clumps.push(vec![e.clone()]),
        }
        end = end.max(to);
    }
    clumps
}

/// Only those that lie on none of the others.
fn outermost(things: Vec<MockupElement>) -> Vec<MockupElement> {
    things.iter().filter(|e| !things.iter().any(|p| holds(p.bounds, e.bounds))).cloned().collect()
}

impl Editor {
    pub fn new(mockup: Mockup) -> Self {
        let mut editor = Self {
            history: vec![],
            now: 0,
            merge_key: None,
            draft: None,
            homes: HashMap::new(),
            press: None,
            ring: None,
            earlier: None,
            selected: None,
            also: vec![],
            nudged: HashSet::new(),
            hover: None,
            guides: vec![],
            unit: 1.0,
            counts: Counts::default(),
            tree: OnceCell::new(),
        };
        editor.remember(&mockup);
        editor.history.push(Rc::new(mockup));
        editor
    }

    /// The mockup as it is now, including a drag that has not ended.
    pub fn state(&self) -> &Rc<Mockup> {
        self.draft.as_ref().unwrap_or(&self.history[self.now])
    }
    pub fn width(&self) -> i32 {
        self.state().source.width
    }
    pub fn height(&self) -> i32 {
        self.state().source.height
    }
    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        self.now > 0
    }
    pub fn can_redo(&self) -> bool {
        self.now + 1 < self.history.len()
    }
    pub fn selected(&self) -> Option<&MockupElement> {
        self.find(self.selected.as_deref()?)
    }
    /// Everything selected, the first one first.
    pub fn selection(&self) -> Vec<&MockupElement> {
        let Some(first) = self.selected() else { return vec![] };
        let also = self.also.iter().filter(|i| **i != first.id).filter_map(|i| self.find(i));
        std::iter::once(first).chain(also).collect()
    }
    pub fn hover(&self) -> Option<&MockupElement> {
        self.find(self.hover.as_deref()?)
    }
    /// Lines being snapped to during a drag.
    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }
    /// The loop being drawn, or the last one drawn while its note is open.
    pub fn ring(&self) -> Option<&[PixelPoint]> {
        self.ring.as_deref()
    }
    /// Image pixels per unit on the screen, so a grab or a snap feels the same at any zoom.
    pub fn unit(&self) -> f64 {
        self.unit
    }
    pub fn set_unit(&mut self, unit: f64) {
        self.unit = unit;
    }
    pub fn counts(&self) -> Counts {
        self.counts
    }
    pub fn find(&self, id: &str) -> Option<&MockupElement> {
        self.state().elements.iter().find(|e| e.id == id)
    }
    /// Where the source pixels of an image element come from: where it was the first time it was seen, so a moved or resized picture
    /// still shows itself and not what is now under it.
    pub fn homes(&self) -> &HashMap<String, PixelRect> {
        &self.homes
    }

    fn remember(&mut self, mockup: &Mockup) {
        for e in mockup.elements.iter().filter(|e| e.uses_source_pixels) {
            self.homes.entry(e.id.clone()).or_insert(e.bounds);
        }
    }

    // ---- History

    /// Says whether a new step was made: not when nothing changed, or when it joined the step before, as a held arrow key does.
    fn commit(&mut self, mockup: Mockup, merge_key: Option<String>) -> bool {
        self.draft = None;
        if mockup == *self.history[self.now] {
            return false;
        }
        // Holding an arrow key is one move, not thirty.
        let is_new = merge_key.is_none() || merge_key != self.merge_key || self.can_redo();
        self.now += is_new as usize;
        self.merge_key = merge_key;
        self.history.truncate(self.now);
        self.history.push(Rc::new(mockup));
        is_new
    }

    /// Fuse's change, as one step: undo gives back what the user had.
    pub fn replace(&mut self, mockup: Mockup) {
        self.cancel();
        self.remember(&mockup);
        self.commit(mockup, None);
        self.drop_gone();
    }
    pub fn undo(&mut self) {
        self.go(self.now.checked_sub(1));
    }
    pub fn redo(&mut self) {
        self.go(self.can_redo().then_some(self.now + 1));
    }
    fn go(&mut self, to: Option<usize>) {
        self.cancel();
        let Some(to) = to else { return };
        self.now = to;
        self.merge_key = None;
        self.drop_gone();
    }
    /// What is no longer on the page is no longer selected; without its first, nothing is, or the rest would come back with the next
    /// click.
    fn drop_gone(&mut self) {
        let page = self.state().clone();
        let is_there = |id: &String| page.elements.iter().any(|e| e.id == *id);
        self.selected = self.selected.take().filter(is_there);
        let has_first = self.selected.is_some();
        self.also.retain(|id| has_first && is_there(id));
    }

    // ---- Finding things

    pub fn is_background(&self, element: &MockupElement) -> bool {
        area(element.bounds) >= self.width() as f64 * self.height() as f64 * BACKGROUND_SHARE
    }

    /// Back to front, as they are drawn.
    pub fn in_drawing_order(&self) -> Vec<&MockupElement> {
        let mut all: Vec<_> = self.state().elements.iter().collect();
        all.sort_by_key(|e| e.z);
        all
    }

    /// The topmost element under the point, never the background.
    pub fn hit(&self, at: PixelPoint) -> Option<&MockupElement> {
        let is_hit = |e: &&MockupElement| !self.is_background(e) && e.bounds.contains(level(e, at)) && !self.is_turned_along(e);
        self.in_drawing_order().into_iter().rev().find(is_hit)
    }

    /// What lies on something turned is part of its picture, and no longer where its own box says.
    fn is_turned_along(&self, e: &MockupElement) -> bool {
        let state = self.state();
        let is_on = |p: &MockupElement| holds(p.bounds, e.bounds) && self.tree().around(&e.id).any(|a| a.id == p.id);
        state.is_live && e.angle == 0.0 && state.elements.iter().any(|p| p.angle != 0.0 && is_on(p))
    }

    /// The page as Fuse found it.
    fn tree(&self) -> &LiveTree {
        self.tree.get_or_init(|| LiveTree::new(&self.history[0]))
    }

    fn on(&self, top: &MockupElement) -> Vec<&MockupElement> {
        let tree = self.tree();
        let goes_along = |e: &&MockupElement| {
            holds(top.bounds, e.bounds) && (tree.around(&e.id).any(|a| a.id == top.id) || self.is_put_on(&e.id, &top.id))
        };
        self.state().elements.iter().filter(goes_along).collect()
    }

    /// It came to lie there by being moved itself, and not by the other being moved or pulled over it.
    fn is_put_on(&self, id: &str, top: &str) -> bool {
        for step in self.history[..=self.now].windows(2).rev() {
            let (Some(was), Some(now)) = (part(&step[0], id), part(&step[1], id)) else { return false };
            if !part(&step[0], top).is_some_and(|under| holds(under.bounds, was.bounds)) {
                return now.bounds != was.bounds;
            }
        }
        false
    }

    /// In a live page what lies on a thing goes with it, all the way down: what lay on it from the start, and what the user put there.
    /// Something it was only moved over stays where it is.
    fn family<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
        let mut family: HashSet<String> = ids.into_iter().map(str::to_owned).collect();
        if self.state().is_live {
            let tops: Vec<_> = family.iter().filter_map(|id| self.find(id)).collect();
            let along: Vec<_> = tops.into_iter().flat_map(|top| self.on(top)).map(|e| e.id.clone()).collect();
            family.extend(along);
        }
        family
    }
    fn selected_family(&self) -> HashSet<String> {
        self.family(self.selection().iter().map(|e| &*e.id))
    }

    /// A handle of the selected element under the point.
    pub fn handle_at(&self, at: PixelPoint) -> Option<Handle> {
        let selection = self.selection();
        let [element] = selection[..] else { return None };
        let at = level(element, at);
        let is_near = |p: PixelPoint, reach: f64| (p.x - at.x).abs() as f64 <= reach && (p.y - at.y).abs() as f64 <= reach;
        if self.state().is_live && is_near(self.knob(element), 7.0 * self.unit) {
            return Some(Handle::Turn);
        }
        handles(element.bounds).into_iter().find(|h| is_near(h.1, 6.0 * self.unit)).map(|h| Handle::Resize(h.0))
    }

    /// Turns the selected element: over the middle of its top edge, or inside it when there is no room above, or under it when its middle
    /// would then be covered. Before turning.
    pub fn knob(&self, e: &MockupElement) -> PixelPoint {
        let (top, height) = (e.bounds.y as f64, e.bounds.height as f64);
        let above = top - 26.0 * self.unit;
        let y = if above >= 0.0 || e.angle != 0.0 {
            above
        } else if height >= 48.0 * self.unit {
            top + 14.0 * self.unit
        } else {
            top + height + 26.0 * self.unit
        };
        PixelPoint::new(e.bounds.center().x, y as i32)
    }

    // ---- Pointer

    /// Says whether what is pointed at changed.
    pub fn point(&mut self, at: PixelPoint) -> bool {
        if self.press.is_some() {
            return false;
        }
        let hover = self.hit(at).map(|e| e.id.clone());
        let has_changed = hover != self.hover;
        self.hover = hover;
        has_changed
    }

    pub fn press(&mut self, at: PixelPoint, how: Press) {
        self.cancel();
        let handle = if how == Press::Loop { None } else { self.handle_at(at) };
        let hit = if how == Press::Loop { None } else { self.hit(at).cloned() };
        if let (Press::Add, Some(other)) = (how, &hit) {
            self.toggle(&other.id);
            return;
        }
        let gesture = match (handle, hit) {
            (Some(handle), _) => {
                let Some(held) = self.selected().cloned() else { return };
                match handle {
                    Handle::Turn => Gesture::Turn(held),
                    Handle::Resize(sides) => Gesture::Resize(held, sides),
                }
            }
            (None, Some(held)) => {
                // Taking hold of one of several moves them all.
                if !self.selection().iter().any(|e| e.id == held.id) {
                    self.also.clear();
                }
                if self.also.is_empty() {
                    self.selected = Some(held.id.clone());
                }
                Gesture::Move(held, self.selected_family())
            }
            // Empty paper, the background, the desk around the page, or asked for: a loop starts here.
            (None, None) => {
                self.selected = None;
                self.also.clear();
                let start = self.clamp(at);
                self.earlier = self.ring.replace(vec![start]);
                Gesture::Loop
            }
        };
        self.press = Some((at, gesture));
    }

    pub fn drag(&mut self, at: PixelPoint) {
        let Some((from, gesture)) = self.press.take() else { return };
        let (dx, dy) = (at.x - from.x, at.y - from.y);
        let is_slip = self.draft.is_none() && ((dx.abs() + dy.abs()) as f64) < 3.0 * self.unit;
        match &gesture {
            Gesture::Move(..) | Gesture::Turn(_) if is_slip => {}
            Gesture::Move(held, along) => {
                let to = self.moved(held, dx, dy, along);
                self.draft = Some(Rc::new(self.shift(along, to.x - held.bounds.x, to.y - held.bounds.y)));
            }
            Gesture::Turn(held) => {
                let (mx, my) = middle(held.bounds);
                // From where the knob is, which may be under it.
                let way = |p: PixelPoint| f64::atan2(p.y as f64 - my, p.x as f64 - mx).to_degrees();
                let mut angle = held.angle + way(at) - way(from);
                // Catches on straight and on the half corners.
                let near = (angle / 45.0).round_ties_even() * 45.0;
                if (angle - near).abs() <= 3.0 {
                    angle = near;
                }
                let angle = ((angle % 360.0 + 540.0) % 360.0 - 180.0).round_ties_even();
                let angle = if angle == -180.0 { 180.0 } else { angle };
                self.try_out(MockupElement { angle, ..held.clone() });
            }
            Gesture::Resize(held, sides) => {
                let bounds = if held.angle == 0.0 { self.resized(held, *sides, dx, dy) } else { self.resized_turned(held, *sides, dx, dy) };
                self.try_out(MockupElement { bounds, ..held.clone() });
            }
            Gesture::Loop => {
                let at = self.clamp(at);
                if let Some(ring) = self.ring.as_mut().filter(|r| r.last() != Some(&at)) {
                    ring.push(at);
                }
            }
        }
        self.press = Some((from, gesture));
    }
    fn try_out(&mut self, element: MockupElement) {
        self.draft = Some(Rc::new(with_one(&self.history[self.now], element)));
    }

    /// Says whether a loop was closed, for a note to open beside it.
    pub fn release(&mut self) -> bool {
        let Some((_, gesture)) = self.press.take() else { return false };
        self.guides.clear();
        if matches!(gesture, Gesture::Loop) {
            // A click on empty paper only puts the selection down. A note still open keeps its circle.
            let is_closed = self.ring.as_deref().is_some_and(|r| self.is_loop(r));
            let earlier = self.earlier.take();
            if !is_closed {
                self.ring = earlier;
            }
            return is_closed;
        }
        if let Some(draft) = self.draft.take()
            && self.commit(Rc::unwrap_or_clone(draft), None)
        {
            match gesture {
                Gesture::Turn(_) => self.counts.turns += 1,
                Gesture::Resize(..) => self.counts.resizes += 1,
                _ => self.counts.moves += 1,
            }
        }
        false
    }

    /// Drops a gesture that has not ended. A loop already closed stays.
    pub fn cancel(&mut self) {
        if matches!(self.press.take(), Some((_, Gesture::Loop))) {
            self.ring = self.earlier.take();
        }
        self.draft = None;
        self.guides.clear();
    }

    /// Back to the circle of a note that stays open.
    pub fn circle(&mut self, ring: &[PixelPoint]) {
        self.ring = (!ring.is_empty()).then(|| ring.to_vec());
    }

    /// The note it belonged to was closed or sent.
    pub fn forget_loop(&mut self) {
        self.ring = None;
        self.earlier = None;
    }

    fn clamp(&self, at: PixelPoint) -> PixelPoint {
        PixelPoint::new(at.x.clamp(0, self.width() - 1), at.y.clamp(0, self.height() - 1))
    }
    fn is_loop(&self, ring: &[PixelPoint]) -> bool {
        let area = bounds_of(ring);
        area.width.min(area.height) as f64 >= 12.0 * self.unit
    }

    // ---- Moving and resizing

    /// The page at the last step with these moved.
    fn shift(&self, ids: &HashSet<String>, mut dx: i32, mut dy: i32) -> Mockup {
        let page = &self.history[self.now];
        // Use one displacement for the whole group, always measured from the start of the drag.
        for e in page.elements.iter().filter(|e| ids.contains(&e.id)) {
            let center = e.bounds.center();
            dx = dx.clamp((-center.x).min(0), (self.width() - 1 - center.x).max(0));
            dy = dy.clamp((-center.y).min(0), (self.height() - 1 - center.y).max(0));
        }
        each(page, |e| {
            let bounds = if ids.contains(&e.id) { shifted(e.bounds, dx, dy) } else { e.bounds };
            MockupElement { bounds, ..e.clone() }
        })
    }

    fn moved(&mut self, held: &MockupElement, dx: i32, dy: i32, along: &HashSet<String>) -> PixelRect {
        let to = shifted(held.bounds, dx, dy);
        // What moves along is no line to snap to.
        let is_line = |e: &MockupElement| e.id != held.id && !(self.state().is_live && along.contains(&e.id));
        let (snap_x, guide_x) = self.snap(&[to.x, to.x + to.width / 2, to.right()], true, is_line);
        let (snap_y, guide_y) = self.snap(&[to.y, to.y + to.height / 2, to.bottom()], false, is_line);
        self.guides = guide_x.into_iter().chain(guide_y).collect();
        self.on_picture(shifted(to, snap_x, snap_y))
    }

    // Its middle always stays on the picture, so nothing can get lost.
    fn on_picture(&self, to: PixelRect) -> PixelRect {
        let on_picture = |at: i32, size: i32, limit: i32| at.clamp(-(size / 2), limit - 1 - size / 2);
        PixelRect { x: on_picture(to.x, to.width, self.width()), y: on_picture(to.y, to.height, self.height()), ..to }
    }

    fn resized(&mut self, held: &MockupElement, sides: Sides, dx: i32, dy: i32) -> PixelRect {
        let b = held.bounds;
        let mut guides = vec![];
        let mut edge = |at: i32, is_vertical: bool| {
            let (shift, guide) = self.snap(&[at], is_vertical, |e| e.id != held.id);
            guides.extend(guide);
            at + shift
        };
        let (mut left, mut top, mut right, mut bottom) = (b.x, b.y, b.right(), b.bottom());
        if sides.left {
            left = edge(left + dx, true).min(right - SMALLEST);
        }
        if sides.right {
            right = edge(right + dx, true).max(left + SMALLEST);
        }
        if sides.top {
            top = edge(top + dy, false).min(bottom - SMALLEST);
        }
        if sides.bottom {
            bottom = edge(bottom + dy, false).max(top + SMALLEST);
        }
        self.guides = guides;
        PixelRect::new(left, top, right - left, bottom - top)
    }

    /// A turned element grows along its own sides, and the side across from the one held stays where it is on the page.
    fn resized_turned(&mut self, held: &MockupElement, sides: Sides, dx: i32, dy: i32) -> PixelRect {
        let b = held.bounds;
        let (x, y) = turned(dx as f64, dy as f64, -held.angle);
        let (mut left, mut top, mut right, mut bottom) = (b.x as f64, b.y as f64, b.right() as f64, b.bottom() as f64);
        let smallest = SMALLEST as f64;
        if sides.left {
            left = (left + x).min(right - smallest);
        }
        if sides.right {
            right = (right + x).max(left + smallest);
        }
        if sides.top {
            top = (top + y).min(bottom - smallest);
        }
        if sides.bottom {
            bottom = (bottom + y).max(top + smallest);
        }
        self.guides.clear();
        let (mx, my) = middle(b);
        let (ox, oy) = turned((left + right) / 2.0 - mx, (top + bottom) / 2.0 - my, held.angle);
        let (w, h) = (right - left, bottom - top);
        PixelRect::new(round(mx + ox - w / 2.0), round(my + oy - h / 2.0), round(w), round(h))
    }

    /// The smallest shift that puts one of `lines` on an edge or middle of another element, within a few units.
    fn snap(&self, lines: &[i32], is_vertical: bool, is_line: impl Fn(&MockupElement) -> bool) -> (i32, Option<Guide>) {
        let reach = 6.0 * self.unit;
        let mut best: (i32, Option<Guide>) = (0, None);
        for other in self.state().elements.iter().filter(|e| is_line(e) && !self.is_background(e)) {
            let o = other.bounds;
            let targets = if is_vertical { [o.x, o.x + o.width / 2, o.right()] } else { [o.y, o.y + o.height / 2, o.bottom()] };
            for (line, at) in lines.iter().flat_map(|line| targets.map(|t| (line, t))) {
                let shift = at - line;
                let is_nearer = best.1.is_none() || shift.abs() < best.0.abs();
                if shift.abs() as f64 <= reach && is_nearer {
                    best = (shift, Some(Guide { is_vertical, at }));
                }
            }
        }
        best
    }

    /// Moves what is selected a few pixels, as one step however long the key is held.
    pub fn nudge(&mut self, dx: i32, dy: i32) {
        let Some(held) = self.selected().filter(|_| self.press.is_none()) else { return };
        let b = held.bounds;
        let target = self.on_picture(shifted(b, dx, dy));
        let ids: Vec<_> = self.selection().iter().map(|e| &*e.id).collect();
        let key = Some(format!("nudge {}", ids.join(" ")));
        if key != self.merge_key || self.can_redo() {
            self.nudged = self.selected_family();
        }
        let to = self.shift(&self.nudged, target.x - b.x, target.y - b.y);
        self.counts.moves += self.commit(to, key) as u32;
    }

    pub fn select(&mut self, id: Option<&str>) {
        self.also.clear();
        self.selected = id.and_then(|id| self.find(id)).map(|e| e.id.clone());
    }

    /// Puts one more into the selection, or takes it out of it.
    pub fn toggle(&mut self, id: &str) {
        if self.find(id).is_none() {
            return;
        }
        if self.selected.is_none() {
            self.selected = Some(id.to_owned());
        } else if self.selected.as_deref() == Some(id) {
            self.selected = (!self.also.is_empty()).then(|| self.also.remove(0));
        } else if let Some(place) = self.also.iter().position(|i| i == id) {
            self.also.remove(place);
        } else {
            self.also.push(id.to_owned());
        }
    }

    // ---- A live page

    pub fn recolour(&mut self, hex_code: &str) {
        let Some(colour) = art::parse(Some(hex_code)).filter(|_| self.press.is_none()) else { return };
        let to = Some(hex_code.to_owned());
        // Words that would drown in the new ground turn dark or light with it.
        let seen = |was: &Option<String>| match art::parse(was.as_deref()) {
            Some(ink) if ink::contrast(ink, colour) < 3.0 => Some(hex(art::readable(Some(colour)))),
            _ => was.clone(),
        };
        let all = &self.state().elements;
        let mut changed: HashMap<String, MockupElement> = HashMap::new();
        for e in self.selection().into_iter().filter(|e| e.kind != MockupKind::Image) {
            if is_ink(e) {
                changed.insert(e.id.clone(), MockupElement { text_hex: to.clone(), ..e.clone() });
                continue;
            }
            changed.insert(e.id.clone(), MockupElement { fill_hex: to.clone(), text_hex: seen(&e.text_hex), ..e.clone() });
            for on in all.iter().filter(|o| is_ink(o)) {
                let under = smallest(all.iter().filter(|p| p.kind != MockupKind::Image && holds(p.bounds, on.bounds)));
                let text_hex = seen(&on.text_hex);
                if !changed.contains_key(&on.id) && under.is_some_and(|p| p.id == e.id) && text_hex != on.text_hex {
                    changed.insert(on.id.clone(), MockupElement { text_hex, ..on.clone() });
                }
            }
        }
        if !changed.is_empty() {
            let to = with(self.state(), &changed);
            self.counts.recolours += self.commit(to, None) as u32;
        }
    }

    /// Takes the selection, and what lies on it, off the page.
    pub fn remove(&mut self) {
        if self.press.is_some() || self.selected.is_none() {
            return;
        }
        let gone = self.selected_family();
        let mut page = (**self.state()).clone();
        page.elements.retain(|e| !gone.contains(&e.id));
        // With only one group left, its new position is a move in its own right.
        page.arranged.retain_mut(|a| {
            if !a.ids.iter().any(|id| gone.contains(id)) {
                return true;
            }
            a.groups.retain_mut(|g| {
                g.retain(|id| !gone.contains(id));
                !g.is_empty()
            });
            if a.groups.len() < 2 {
                return false;
            }
            for i in (0..a.ids.len()).rev() {
                if gone.contains(&a.ids[i]) {
                    a.ids.remove(i);
                    if i < a.was.len() {
                        a.was.remove(i);
                    }
                    if i < a.put.len() {
                        a.put.remove(i);
                    }
                }
            }
            true
        });
        self.counts.removals += self.commit(page, None) as u32;
        self.select(None);
    }

    /// What a switch between a row and a column would arrange: the things selected, or those lying directly on the one selected.
    fn group(&self) -> Option<Group> {
        if !self.state().is_live {
            return None;
        }
        // One thing may be selected twice over: a card and something on it.
        let mut chosen = outermost(self.selection().into_iter().cloned().collect());
        if let [one] = &chosen[..] {
            chosen = outermost(self.on(one).into_iter().cloned().collect());
        }
        if chosen.len() < 2 {
            return None;
        }
        if let Some(switched) = self.switched(&chosen) {
            let is_row = !switched.is_column;
            return Some(Group { things: chosen.into_iter().map(|e| vec![e]).collect(), is_row });
        }
        let across = clumps(&chosen, |b| (b.x, b.right()));
        if across.len() > 1 {
            return Some(Group { things: across, is_row: true });
        }
        let down = clumps(&chosen, |b| (b.y, b.bottom()));
        (down.len() > 1).then_some(Group { things: down, is_row: false })
    }

    fn switched(&self, things: &[MockupElement]) -> Option<&MockupArrangement> {
        let ids: HashSet<_> = things.iter().map(|e| &e.id).collect();
        self.state().arranged.iter().find(|a| a.ids.iter().collect::<HashSet<_>>() == ids)
    }

    /// True when the selection is a row that can become a column, false for a column that can become a row, None for neither.
    pub fn is_row(&self) -> Option<bool> {
        self.group().map(|g| g.is_row)
    }

    /// Puts a row one under another, or a column side by side, with the same space between as before.
    pub fn arrange(&mut self) {
        let Some(Group { things, is_row }) = self.group().filter(|_| self.press.is_none()) else { return };
        let mut boxes: Vec<_> = things.iter().map(|t| union(&t.iter().map(|e| e.bounds).collect::<Vec<_>>())).collect();
        let before = union(&boxes);
        let mut gaps: Vec<_> = boxes.windows(2).map(|w| if is_row { w[1].x - w[0].right() } else { w[1].y - w[0].bottom() }).collect();
        gaps.sort_unstable();
        let gap = gaps[gaps.len() / 2].max(0);
        let all: Vec<_> = things.iter().flatten().cloned().collect();
        let back = self.switched(&all).cloned();
        let was = back.as_ref().map(|b| union(&b.was)).unwrap_or_default();
        let mut moved = HashMap::new();
        let (mut x, mut y) = (before.x, before.y);
        for (thing, place) in things.iter().zip(&mut boxes) {
            if let Some(back) = &back
                && let Some(old) = back.ids.iter().position(|id| *id == thing[0].id).and_then(|i| back.was.get(i))
            {
                (x, y) = (before.x + old.x - was.x, before.y + old.y - was.y);
            }
            let (dx, dy) = (x - place.x, y - place.y);
            for e in self.family(thing.iter().map(|e| &*e.id)).iter().filter_map(|id| self.find(id)) {
                moved.insert(e.id.clone(), MockupElement { bounds: shifted(e.bounds, dx, dy), ..e.clone() });
            }
            *place = shifted(*place, dx, dy);
            if is_row {
                y += place.height + gap;
            } else {
                x += place.width + gap;
            }
        }
        let after = union(&boxes);
        // The panel they lie on keeps the same room around them.
        if let [panel] = self.selection()[..] {
            let width = (panel.bounds.width + after.width - before.width).max(SMALLEST);
            let height = (panel.bounds.height + after.height - before.height).max(SMALLEST);
            moved.insert(panel.id.clone(), MockupElement { bounds: PixelRect { width, height, ..panel.bounds }, ..panel.clone() });
        }
        let mut page = with(self.state(), &moved);
        let ids = |things: &[MockupElement]| things.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        // One switched again no longer stands as it was told before. Switched back is as if never switched, also when only some of them are.
        let told = page.arranged.len();
        page.arranged.retain(|a| !a.ids.iter().any(|id| all.iter().any(|e| e.id == *id)));
        let found = |thing: &Vec<MockupElement>| {
            union(&thing.iter().filter_map(|e| Some(self.tree().before(&e.id)?.bounds)).collect::<Vec<_>>())
        };
        let is_as_found = || is_arranged(&things.iter().map(found).collect::<Vec<_>>(), is_row);
        if back.is_none() && (page.arranged.len() == told || !is_as_found()) {
            let put = self.homes_on(&page, &all);
            page.arranged.push(MockupArrangement {
                ids: ids(&all),
                is_column: is_row,
                was: all.iter().map(|e| e.bounds).collect(),
                groups: things.iter().map(|thing| ids(thing)).collect(),
                put,
            });
        }
        self.counts.arranges += self.commit(page, None) as u32;
    }
    /// Where each of these stands on the page, as if what it lies on had never moved.
    fn homes_on(&self, page: &Mockup, things: &[MockupElement]) -> Vec<PixelPoint> {
        let (tree, now) = (self.tree(), by_id(page));
        let home = |e: &MockupElement| {
            let (at, along) = (now[&*e.id].bounds, tree.along(&e.id, &now));
            PixelPoint::new(at.x - along.0, at.y - along.1)
        };
        things.iter().map(home).collect()
    }

    pub fn add_note(&mut self, note: MockupNote) {
        let mut page = (**self.state()).clone();
        page.notes.push(note);
        self.commit(page, None);
    }
    pub fn remove_note(&mut self, note: &MockupNote) {
        let mut page = (**self.state()).clone();
        if let Some(place) = page.notes.iter().position(|n| n == note) {
            page.notes.remove(place);
            self.commit(page, None);
        }
    }

    pub fn retype(&mut self, id: &str, text: &str) {
        let Some(e) = self.find(id).filter(|e| e.text.as_deref() != Some(text)) else { return };
        let page = with_one(self.state(), MockupElement { text: Some(text.to_owned()), ..e.clone() });
        self.counts.retypes += self.commit(page, None) as u32;
    }
    pub fn set_motion(&mut self, id: &str, motion: MockupMotion) {
        let Some(e) = self.find(id).filter(|e| e.motion != motion) else { return };
        let page = with_one(self.state(), MockupElement { motion, ..e.clone() });
        self.counts.motions_set += self.commit(page, None) as u32;
    }

    // ---- The loop

    /// The circled area, clamped to the picture.
    pub fn focus(&self) -> Option<PixelRect> {
        self.ring().map(bounds_of)
    }

    /// Elements inside or touching the loop: one with a corner or its middle inside it, or one the line passes over. An element much
    /// larger than the loop holds it rather than being circled, so it is left out.
    pub fn focus_ids_in(&self, ring: &[PixelPoint]) -> Vec<String> {
        if ring.len() < 3 {
            return vec![];
        }
        let around = bounds_of(ring);
        let most = 4.0 * around.width.max(1) as f64 * around.height.max(1) as f64;
        let circled = self.in_drawing_order().into_iter().filter(|e| area(e.bounds) <= most && touches(e.bounds, ring));
        circled.map(|e| e.id.clone()).collect()
    }
    #[cfg(test)]
    pub fn focus_ids(&self) -> Vec<String> {
        self.focus_ids_in(self.ring().unwrap_or_default())
    }
}

fn touches(r: PixelRect, ring: &[PixelPoint]) -> bool {
    let corners = [(r.x, r.y), (r.right(), r.y), (r.x, r.bottom()), (r.right(), r.bottom())].map(|(x, y)| PixelPoint::new(x, y));
    corners.into_iter().chain([r.center()]).any(|m| is_inside(m, ring)) || ring.iter().any(|p| r.contains(*p))
}

/// Even-odd rule; the loop is closed from its last point back to its first.
fn is_inside(p: PixelPoint, ring: &[PixelPoint]) -> bool {
    let next = ring.iter().cycle().skip(1);
    let crosses = |(a, b): &(&PixelPoint, &PixelPoint)| {
        (a.y > p.y) != (b.y > p.y) && (p.x as f64) < (b.x - a.x) as f64 * (p.y - a.y) as f64 / (b.y - a.y) as f64 + a.x as f64
    };
    ring.iter().zip(next).filter(crosses).count() % 2 == 1
}
