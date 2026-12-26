//! What the user does on the board, without any window. All points are image pixels.

use std::rc::Rc;

use fuse_contracts::{PixelPoint, PixelRect};
use fuse_ui::{Image, Rect, pt};

use super::art::{BoardArt, to_rect};
use super::model::*;
use crate::drawing::hole_fill;
use crate::drawing::pixels::Pixels;
use crate::panels::factory::BoardTool;
use crate::panels::words;
use crate::placement::fit;

/// Something Windows found in the screenshot that is still where it was. Lifted only when the user moves or deletes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub bounds: PixelRect,
}

/// What the pointer is on: an item of the board, or an element still in the picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Item(i32),
    Element(Rc<Element>),
}

/// The hole a piece left, at home on its layer.
pub struct Hole {
    pub layer: Option<Rc<Piece>>,
    pub home: PixelRect,
    pub piece: i32,
}

impl Hole {
    /// Where it is on the board now.
    pub fn on_board(&self) -> PixelRect {
        let (dx, dy) = self.layer.as_ref().map_or((0, 0), |l| (l.dx(), l.dy()));
        PixelRect { x: self.home.x + dx, y: self.home.y + dy, ..self.home }
    }
}

pub struct Editor {
    pub art: BoardArt,
    pub region: PixelRect,
    elements: Vec<Rc<Element>>,
    history: Vec<State>,
    now: usize,
    last_id: i32,
    merge: Option<String>,

    draft: Option<State>,
    press: Option<PixelPoint>,
    pressed: Option<Target>,
    stroke: Vec<PixelPoint>,
    lifted: Option<(State, i32)>,

    pub tool: BoardTool,
    pub selected: Option<Target>,
    pub hover: Option<Target>,
    pub marquee: Option<PixelRect>,
}

/// The first one with the smallest area.
fn smallest<T>(all: impl Iterator<Item = T>, area: impl Fn(&T) -> i64) -> Option<T> {
    all.min_by_key(|t| area(t))
}
fn shared(a: PixelRect, b: PixelRect) -> i64 {
    a.intersect(b).map_or(0, PixelRect::area)
}

impl Editor {
    /// `region`: what the user circled. Elements elsewhere, or as large as the region itself, are background.
    pub fn new(art: BoardArt, region: PixelRect, elements: Vec<Element>) -> Self {
        let region = region.intersect(art.whole()).unwrap_or_default();
        let mut kept: Vec<Rc<Element>> = vec![];
        // A control and the text inside it often have the same bounds; the last one listed is the innermost.
        for element in elements.into_iter().rev() {
            let Some(bounds) = element.bounds.intersect(art.whole()) else { continue };
            let both = shared(bounds, region);
            let is_part = both > 0 && (both as f64) < region.area() as f64 * 0.85;
            if bounds.width >= 6 && bounds.height >= 6 && is_part && kept.iter().all(|k| k.bounds != bounds) {
                kept.push(Element { bounds, ..element }.into());
            }
        }
        Self {
            art,
            region,
            elements: kept,
            history: vec![State::empty()],
            now: 0,
            last_id: 0,
            merge: None,
            draft: None,
            press: None,
            pressed: None,
            stroke: vec![],
            lifted: None,
            tool: BoardTool::Select,
            selected: None,
            hover: None,
            marquee: None,
        }
    }

    /// What is on the board now, including a drag that has not ended.
    pub fn state(&self) -> &State {
        self.draft.as_ref().unwrap_or(&self.history[self.now])
    }
    pub fn can_undo(&self) -> bool {
        self.now > 0
    }
    pub fn can_redo(&self) -> bool {
        self.now + 1 < self.history.len()
    }

    pub fn choose(&mut self, tool: BoardTool) {
        self.cancel();
        (self.tool, self.selected, self.hover) = (tool, None, None);
    }

    // ---- History

    fn commit(&mut self, state: State, merge: Option<String>) {
        self.draft = None;
        if state.is_same(&self.history[self.now]) {
            return;
        }
        // Holding an arrow key is one move, not thirty.
        if merge.is_none() || merge != self.merge || self.can_redo() {
            self.now += 1;
        }
        self.merge = merge;
        self.history.truncate(self.now);
        self.history.push(state);
    }

    /// Puts back a board the user closed earlier, as one step: Undo gives the clean board.
    pub fn restore(&mut self, state: State) {
        self.cancel();
        let ids = state.items.iter().map(Item::id).chain(state.deleted.iter().map(|p| p.id));
        self.last_id = ids.fold(self.last_id, i32::max);
        self.commit(state, None);
    }

    pub fn undo(&mut self) {
        self.cancel();
        if self.can_undo() {
            self.go_to(self.now - 1);
        }
    }
    pub fn redo(&mut self) {
        self.cancel();
        if self.can_redo() {
            self.go_to(self.now + 1);
        }
    }
    fn go_to(&mut self, step: usize) {
        self.now = step;
        self.merge = None;
        self.hover = None;
        if let Some(Target::Item(id)) = self.selected
            && self.state().find(id).is_none()
        {
            self.selected = None;
        }
    }

    // ---- Finding things

    /// The piece an element is part of now: the smallest one lifted from around it. Deleted pieces count, because they took it along.
    fn layer_of<'a>(&self, state: &'a State, element: &Element) -> Option<&'a Rc<Piece>> {
        let around = |p: &&Rc<Piece>| shared(p.home, element.bounds) as f64 >= element.bounds.area() as f64 * 0.9;
        smallest(state.pieces().chain(state.deleted.iter()).filter(around), |p| p.home.area())
    }
    /// The smallest element still on this layer here.
    fn element_on(&self, state: &State, layer: Option<&Piece>, home: PixelPoint) -> Option<Target> {
        let here = self.elements.iter().filter(|e| e.bounds.contains(home)).filter(|e| {
            let own = self.layer_of(state, e);
            own.map(|o| o.id) == layer.map(|l| l.id) && own.is_none_or(|o| (e.bounds.area() as f64) < o.home.area() as f64 * 0.95)
        });
        smallest(here, |e| e.bounds.area()).cloned().map(Target::Element)
    }

    pub fn hit(&self, at: PixelPoint) -> Option<Target> {
        let state = self.state();
        // What is selected stays in hand, even with something smaller on it.
        if let Some(Target::Item(id)) = self.selected
            && state.find(id).is_some_and(|held| self.art.touches(held, at))
        {
            return self.selected.clone();
        }
        let Some(item) = state.items.iter().rev().find(|i| self.art.touches(i, at)) else { return self.element_on(state, None, at) };
        let inside = item.piece().and_then(|p| self.element_on(state, Some(p), PixelPoint::new(at.x - p.dx(), at.y - p.dy())));
        Some(inside.unwrap_or(Target::Item(item.id())))
    }

    /// Where a target is on the board now.
    pub fn bounds_of(&self, target: Option<&Target>) -> Option<Rect> {
        match target? {
            Target::Item(id) => self.state().find(*id).map(|i| self.art.bounds(i)),
            Target::Element(element) => {
                let (dx, dy) = self.layer_of(self.state(), element).map_or((0, 0), |l| (l.dx(), l.dy()));
                Some(to_rect(element.bounds).shift(pt(dx as f64, dy as f64)))
            }
        }
    }

    // ---- Lifting

    fn lift(&mut self, state: State, target: Option<Target>) -> Option<(State, i32)> {
        match target? {
            Target::Item(id) => Some((state, id)),
            Target::Element(element) => {
                let layer = self.layer_of(&state, &element).cloned();
                self.lift_part(state, layer, element.bounds, Some(&element.name))
            }
        }
    }

    /// None when nothing would be left around the piece, or when there is no memory for its picture: then it simply stays where it is.
    fn lift_part(&mut self, state: State, layer: Option<Rc<Piece>>, home: PixelRect, name: Option<&str>) -> Option<(State, i32)> {
        let home = home.intersect(layer.as_ref().map_or(self.art.whole(), |l| l.home))?;
        const M: i32 = hole_fill::MARGIN;
        let around = PixelRect::new(home.x - M, home.y - M, home.width + M * 2, home.height + M * 2);
        let own = layer.as_deref();
        let around = self.art.crop(&state, own, around, None, |_| {}).ok()?;
        let fill = hole_fill::render(&Pixels::of(&around))?.to_image();
        let picture = self.art.crop(&state, own, home, None, |_| {}).ok()?;
        self.last_id += 1;
        let id = self.last_id;
        // Holes inside the piece go with it.
        let patches = own.map_or(&state.patches, |l| &l.patches);
        let (inside, mut left): (Vec<_>, Vec<_>) = patches.iter().cloned().partition(|p| p.area.intersect(home) == Some(p.area));
        left.push(Patch { piece: id, area: home, fill });
        let (dx, dy) = own.map_or((0, 0), |l| (l.dx(), l.dy()));
        let piece = Piece {
            id,
            name: name.filter(|n| !n.trim().is_empty()).map(str::to_owned),
            home,
            layer: own.map(|l| l.id),
            picture,
            patches: inside.into(),
            at: PixelPoint::new(home.x + dx, home.y + dy),
        };
        let state = match own {
            None => State { patches: left.into(), ..state },
            Some(l) => state.with(Item::Piece(Piece { patches: left.into(), ..l.clone() }.into())),
        };
        Some((state.lift(piece), id))
    }

    // ---- Pointer

    /// True when the pointer is on something else now.
    pub fn point(&mut self, at: PixelPoint) -> bool {
        let hover = if self.tool == BoardTool::Select { self.hit(at) } else { None };
        let is_new = hover != self.hover;
        self.hover = hover;
        is_new
    }

    pub fn press(&mut self, at: PixelPoint) {
        self.cancel();
        self.press = Some(at);
        match self.tool {
            BoardTool::Select => {
                self.selected = self.hit(at);
                self.pressed = self.selected.clone();
            }
            BoardTool::Pen => {
                self.stroke = vec![at];
                self.last_id += 1;
                self.draft = Some(self.state().with(Item::Pen { id: self.last_id, points: Rc::new([at]) }));
            }
            _ => {}
        }
    }

    /// True when something looks different now.
    pub fn drag(&mut self, at: PixelPoint) -> bool {
        let Some(from) = self.press else { return false };
        let (dx, dy) = (at.x - from.x, at.y - from.y);
        let start = self.history[self.now].clone();
        match self.tool {
            BoardTool::Pen if self.stroke.last() != Some(&at) => {
                self.stroke.push(at);
                self.draft = Some(start.with(Item::Pen { id: self.last_id, points: self.stroke.as_slice().into() }));
            }
            BoardTool::Arrow => {
                self.draft = self.is_far(dx, dy, 8.0).then(|| start.with(Item::Arrow { id: self.last_id + 1, from, to: at }));
            }
            BoardTool::Select if self.pressed.is_none() => {
                let across = PixelRect::new(from.x.min(at.x), from.y.min(at.y), dx.abs(), dy.abs());
                self.marquee = Some(across.intersect(self.art.whole()).unwrap_or_default());
            }
            BoardTool::Select if self.draft.is_some() || self.is_far(dx, dy, 3.0) => {
                if self.lifted.is_none() {
                    self.lifted = self.lift(start, self.pressed.clone());
                }
                let Some((state, id)) = self.lifted.clone() else { return false };
                self.selected = Some(Target::Item(id));
                self.draft = Some(self.moved(&state, id, dx, dy));
            }
            _ => return false,
        }
        true
    }

    pub fn release(&mut self) {
        if self.press.is_none() {
            return;
        }
        if let Some(cut) = self.marquee {
            let size = 8.0 * self.art.unit;
            if cut.width as f64 >= size && cut.height as f64 >= size {
                self.cut_out(cut);
            }
        } else if let Some(draft) = self.draft.take() {
            if self.tool == BoardTool::Arrow {
                self.last_id += 1;
            }
            self.commit(draft, None);
        }
        self.cancel();
    }

    fn cut_out(&mut self, area: PixelRect) {
        let state = self.state().clone();
        let layer = state.pieces().rfind(|p| p.bounds().contains(area.center())).cloned();
        let (dx, dy) = layer.as_ref().map_or((0, 0), |l| (l.dx(), l.dy()));
        let home = PixelRect { x: area.x - dx, y: area.y - dy, ..area };
        if let Some((state, id)) = self.lift_part(state, layer, home, None) {
            self.commit(state, None);
            self.selected = Some(Target::Item(id));
        }
    }

    /// Drops a gesture that has not ended.
    pub fn cancel(&mut self) {
        (self.press, self.draft, self.lifted, self.marquee, self.pressed) = (None, None, None, None, None);
        self.stroke.clear();
    }

    fn is_far(&self, dx: i32, dy: i32, units: f64) -> bool {
        (dx as f64).hypot(dy as f64) >= units * self.art.unit
    }

    /// The middle of an item always stays on the picture, so nothing can get lost.
    fn moved(&self, state: &State, id: i32, dx: i32, dy: i32) -> State {
        let Some(item) = state.find(id) else { return state.clone() };
        let c = self.art.bounds(item).center();
        let (cx, cy) = (c.x as i32, c.y as i32);
        state.moved(id, fit(dx, -cx, self.art.width() - 1 - cx), fit(dy, -cy, self.art.height() - 1 - cy))
    }

    // ---- Keys and notes

    /// What is selected, lifted if it still lies in the picture. None in the middle of a press.
    fn take_selected(&mut self) -> Option<(State, i32)> {
        if self.press.is_some() {
            return None;
        }
        self.lift(self.state().clone(), self.selected.clone())
    }
    pub fn nudge(&mut self, dx: i32, dy: i32) {
        let Some((state, id)) = self.take_selected() else { return };
        self.selected = Some(Target::Item(id));
        let state = self.moved(&state, id, dx, dy);
        self.commit(state, Some(format!("nudge {id}")));
    }
    pub fn delete(&mut self) {
        let Some((state, id)) = self.take_selected() else { return };
        self.commit(state.without(id), None);
        // Still known by its id, so its hole can be filled better.
        self.selected = Some(Target::Item(id));
    }

    pub fn note_at(&self, at: PixelPoint) -> Option<Note> {
        self.state().items.iter().rev().filter(|i| self.art.touches(i, at)).find_map(|i| match i {
            Item::Note(n) => Some(n.clone()),
            _ => None,
        })
    }
    /// Adds a note, changes one, or removes it when the text is empty.
    pub fn write(&mut self, old: Option<&Note>, at: PixelPoint, text: &str) {
        let text = text.trim();
        let state = match old {
            Some(old) if text.is_empty() => self.state().without(old.id),
            Some(old) if old.text != text => self.state().with(Item::Note(Note { text: text.into(), ..old.clone() })),
            None if !text.is_empty() => {
                self.last_id += 1;
                self.state().with(Item::Note(Note { id: self.last_id, at, text: text.into() }))
            }
            _ => return,
        };
        self.commit(state, None);
    }

    // ---- Holes

    /// The hole left by what is selected, or by what was just deleted.
    pub fn hole(&self) -> Option<Hole> {
        let Some(Target::Item(id)) = self.selected.as_ref().filter(|_| self.press.is_none()) else { return None };
        let (state, piece) = (self.state(), *id);
        let of = |patches: &[Patch]| patches.iter().find(|p| p.piece == piece).map(|p| p.area);
        if let Some(home) = of(&state.patches) {
            return Some(Hole { layer: None, home, piece });
        }
        state.pieces().find_map(|layer| Some(Hole { layer: Some(layer.clone()), home: of(&layer.patches)?, piece }))
    }
    /// False when the hole was undone in the meantime.
    pub fn fill(&mut self, piece: i32, fill: &Image) -> bool {
        let Some(painted) = self.state().repaint(piece, fill) else { return false };
        self.cancel();
        self.commit(painted, None);
        true
    }

    // ---- The list for the model

    /// One plain sentence for each thing that is different, in the order it was first touched.
    pub fn describe(&self) -> Vec<String> {
        let state = self.state();
        let mut said: Vec<_> = state.deleted.iter().map(|p| (p.id, words::fill("ChangeDeleted", &[&name_of(p)]))).collect();
        said.extend(state.items.iter().filter_map(|item| {
            let sentence = match item {
                Item::Piece(p) => words::fill("ChangeMoved", &[&name_of(p), &way(p.dx(), p.dy())?]),
                Item::Pen { .. } => {
                    let r = self.art.bounds(item);
                    words::fill("ChangePen", &[&(r.x as i32), &(r.y as i32), &(r.right() as i32), &(r.bottom() as i32)])
                }
                Item::Arrow { from, to, .. } => words::fill("ChangeArrow", &[&from.x, &from.y, &to.x, &to.y]),
                Item::Note(n) => words::fill("ChangeNote", &[&n.at.x, &n.at.y, &on_one_line(&n.text)]),
            };
            Some((item.id(), sentence))
        }));
        said.sort_by_key(|s| s.0);
        said.into_iter().map(|s| s.1).collect()
    }
}

/// How far something went, in words. None when it did not.
fn way(dx: i32, dy: i32) -> Option<String> {
    let along = |by: i32, plus: &str, minus: &str| (by != 0).then(|| words::fill(if by > 0 { plus } else { minus }, &[&by.abs()]));
    match (along(dx, "ToRight", "ToLeft"), along(dy, "ToDown", "ToUp")) {
        (Some(across), Some(down)) => Some(words::fill("And", &[&across, &down])),
        (across, down) => across.or(down),
    }
}
fn name_of(piece: &Piece) -> String {
    let Some(name) = &piece.name else { return words::fill("CutPiece", &[&piece.home.x, &piece.home.y]) };
    let name = on_one_line(name);
    let name = name.trim();
    let start: String = name.chars().take(60).collect();
    if start.len() < name.len() { format!("\"{}…\"", start.trim_end()) } else { format!("\"{name}\"") }
}
fn on_one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\r', '\n', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'], " ")
}
