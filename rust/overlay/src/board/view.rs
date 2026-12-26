//! The frozen screenshot over the whole monitor, and the pointer and keys on it.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use fuse_contracts::{PixelPoint, PixelRect};
use fuse_ui::*;

use super::art::{NOTE_FONT, NOTE_WIDTH, to_rect};
use super::editor::Editor;
use super::model::{Item, Note, Patch};
use crate::drawing::fresh_eyes::FreshView;
use crate::drawing::hand::SlipKind;
use crate::drawing::ink;
use crate::panels::controls::{Field, Look, PaperButton, paper_input, set_slip};
use crate::panels::factory::BoardTool;
use crate::panels::view::Act;
use crate::panels::words;
use crate::placement::MonitorArea;

pub struct BoardView {
    pub el: El,
    me: Weak<Self>,
    /// The picture with everything on it, under the button and the note being written.
    face: El,
    over: El,
    editor: RefCell<Editor>,
    /// The size of the screenshot in pixels, and where it is on the screen.
    shot: (i32, i32, PixelRect),
    to_units: Cell<Matrix>,
    monitor: Cell<MonitorArea>,
    fill: Option<(El, PaperButton)>,
    /// The mouse went down on the picture and is not up yet.
    is_held: Cell<bool>,
    writing: RefCell<Option<Writing>>,
    drawn: RefCell<Drawn>,
    fresh: Cell<FreshView>,
    fresh_picture: RefCell<Option<Image>>,
    fresh_ended: RefCell<Option<Act>>,
    changed: RefCell<Option<Act>>,
}

struct Writing {
    field: Field,
    paper: El,
    old: Option<Note>,
    at: PixelPoint,
}

/// What was on the picture when it was drawn last, so that only what is different is drawn again.
#[derive(Default)]
struct Drawn {
    patches: Option<Rc<[Patch]>>,
    items: Vec<Item>,
    /// Each with whether it is dashed.
    frames: Vec<(Rect, bool)>,
}

impl BoardView {
    /// `fill`: asks for a generated filling of the hole a piece left. None when that is not possible.
    pub fn new(editor: Editor, shot: (i32, i32, PixelRect), monitor: MonitorArea, fill: Option<Rc<dyn Fn(i32)>>) -> Rc<Self> {
        Rc::new_cyclic(|me: &Weak<Self>| {
            let painter = me.clone();
            let face = drawing(Size::default(), move |_, canvas| {
                if let Some(me) = painter.upgrade() {
                    me.paint(canvas);
                }
            });
            let fill = fill.map(|fill| {
                let to = me.clone();
                let button = PaperButton::new(Look::Quiet, words::get("BoardFill"), move || {
                    if let Some(hole) = to.upgrade().and_then(|me| me.editor.borrow().hole()) {
                        fill(hole.piece);
                    }
                });
                let button = button.id("BoardFill");
                set_slip(&button.el, SlipKind::None);
                let edge = pen(ink::IRON, 2.0);
                let paper = card(Some(ink::PAPER.into()), Some(edge), 9.0, edges(6.0, 0.0, 6.0, 0.0), button.el.clone());
                // A press here is not a press on the picture.
                (paper.cursor(Some(Cursor::Hand)).on(is_press), button)
            });
            let over = free(fill.iter().map(|(paper, _)| paper.clone()));
            let (first, after) = (me.clone(), me.clone());
            let el = card(Some(ink::IRON.into()), None, 0.0, Edges::default(), layers([face.clone(), over.clone()]))
                .name(words::get("BoardHint"))
                .focusable(true)
                .ink(Some(ink::IRON))
                .on_first(move |_, event| first.upgrade().is_some_and(|me| me.on_key(event)))
                .on(move |_, event| after.upgrade().is_some_and(|me| me.on_pointer(event)));
            let view = Self {
                el,
                me: me.clone(),
                face,
                over,
                editor: RefCell::new(editor),
                shot,
                to_units: Cell::default(),
                monitor: Cell::new(monitor),
                fill,
                is_held: Cell::default(),
                writing: RefCell::default(),
                drawn: RefCell::default(),
                fresh: Cell::default(),
                fresh_picture: RefCell::default(),
                fresh_ended: RefCell::default(),
                changed: RefCell::default(),
            };
            view.place(monitor);
            view
        })
    }

    /// Looks at the work.
    pub fn see<R>(&self, look: impl FnOnce(&Editor) -> R) -> R {
        look(&self.editor.borrow())
    }
    /// Changes it, and shows and tells what became of it.
    pub fn edit<R>(&self, change: impl FnOnce(&mut Editor) -> R) -> R {
        let made = change(&mut self.editor.borrow_mut());
        self.draw();
        let told = self.changed.borrow().clone();
        if let Some(told) = told {
            told();
        }
        made
    }
    pub fn on_change(&self, told: Act) {
        *self.changed.borrow_mut() = Some(told);
    }

    #[cfg(test)]
    /// How the board is being looked at. Anything but normal covers the work, so a press there goes back to normal.
    pub fn fresh_view(&self) -> FreshView {
        self.fresh.get()
    }
    /// Told when a press on the board ended a fresh view.
    pub fn on_fresh_view_ended(&self, told: Act) {
        *self.fresh_ended.borrow_mut() = Some(told);
    }
    pub fn show_fresh_view(&self, view: FreshView) {
        self.fresh.set(view);
        self.make_fresh();
        self.face.invalidate_paint();
        self.place_fill();
    }
    /// The area with everything on it, made into a picture and shown the chosen way.
    fn make_fresh(&self) {
        let view = self.fresh.get();
        let made = (view != FreshView::Normal).then(|| {
            let editor = self.editor.borrow();
            editor.art.flatten_part(editor.state(), editor.region).ok().map(|p| view.apply(&p))
        });
        *self.fresh_picture.borrow_mut() = made.flatten();
    }

    /// The window has moved to, or is now drawn at, another scale.
    pub fn place(&self, monitor: MonitorArea) {
        self.monitor.set(monitor);
        let (width, height, on) = self.shot;
        let (sx, sy) = (on.width as f64 / width as f64 / monitor.scale, on.height as f64 / height as f64 / monitor.scale);
        let (x, y) = ((on.x - monitor.bounds.x) as f64 / monitor.scale, (on.y - monitor.bounds.y) as f64 / monitor.scale);
        self.to_units.set(Matrix::new(sx, 0.0, 0.0, sy, x, y));
        self.face.invalidate_paint();
        self.draw();
    }
    /// The monitor in units.
    fn room(&self) -> Size {
        let m = self.monitor.get();
        Size::new(m.bounds.width as f64 / m.scale, m.bounds.height as f64 / m.scale)
    }

    pub fn to_image(&self, units: Point) -> PixelPoint {
        let p = self.to_units.get().inverse().map_or(Point::default(), |m| m.apply(units));
        let (width, height, _) = self.shot;
        PixelPoint::new((p.x.floor() as i32).clamp(0, width - 1), (p.y.floor() as i32).clamp(0, height - 1))
    }

    // ---- Drawing

    fn draw(&self) {
        let editor = self.editor.borrow();
        let (state, unit) = (editor.state(), editor.art.unit);
        let hidden = self.writing.borrow().as_ref().and_then(|w| w.old.as_ref().map(|o| o.id));
        let items: Vec<_> = state.items.iter().filter(|i| Some(i.id()) != hidden).cloned().collect();
        let mut frames = vec![];
        if editor.hover != editor.selected {
            frames.extend(editor.bounds_of(editor.hover.as_ref()).map(|r| (r, false)));
        }
        frames.extend(editor.bounds_of(editor.selected.as_ref()).map(|r| (r, true)));
        frames.extend(editor.marquee.map(|r| (to_rect(r), true)));

        let new = Drawn { patches: Some(state.patches.clone()), items, frames };
        let old = self.drawn.replace(new);
        let new = self.drawn.borrow();
        let again = |part: Rect| self.face.invalidate_part(self.to_units.get().bounds(part));
        let is_same_base = matches!((&old.patches, &new.patches), (Some(a), Some(b)) if Rc::ptr_eq(a, b));
        if !is_same_base {
            self.face.invalidate_paint();
        }
        // Something lifted out from between others changes nothing about them, so only what came, went or changed is drawn again.
        let is_in = |all: &[Item], item: &Item| all.iter().any(|i| i.is_same(item));
        let gone = old.items.iter().filter(|i| !is_in(&new.items, i));
        let come = new.items.iter().filter(|i| !is_in(&old.items, i));
        gone.chain(come).for_each(|i| again(editor.art.drawn(i)));
        if old.frames != new.frames {
            old.frames.iter().chain(&new.frames).for_each(|(r, _)| again(r.grow(7.0 * unit)));
        }

        self.el.set_cursor(Some(match editor.tool {
            BoardTool::Text => Cursor::Text,
            BoardTool::Select if editor.hover.is_some() => Cursor::Move,
            _ => Cursor::Cross,
        }));
        drop((new, editor));
        // Undo and the keys still change the work under a fresh view.
        if self.fresh.get() != FreshView::Normal {
            self.make_fresh();
            self.face.invalidate_paint();
        }
        self.place_fill();
    }

    fn paint(&self, canvas: &mut Canvas) {
        let editor = self.editor.borrow();
        let drawn = self.drawn.borrow();
        let (art, state) = (&editor.art, editor.state());
        canvas.with_transform(self.to_units.get(), |canvas| {
            art.draw_base(canvas, state);
            let (all, area) = (to_rect(art.whole()), to_rect(editor.region));
            for part in [
                rect(0.0, 0.0, all.w, area.y),
                rect(0.0, area.bottom(), all.w, all.h - area.bottom()),
                rect(0.0, area.y, area.x, area.h),
                rect(area.right(), area.y, all.w - area.right(), area.h),
            ] {
                canvas.fill_rect(part, ink::SHADE);
            }
            for item in drawn.items.iter().filter(|i| canvas.is_dirty(art.drawn(i))).collect::<Vec<_>>() {
                art.draw_item(canvas, item);
            }
            if let Some(fresh) = &*self.fresh_picture.borrow() {
                canvas.image(fresh, area, None, 1.0);
            }
            // The selection frame belongs to the work, not to a picture of it.
            if self.fresh.get() == FreshView::Normal {
                drawn.frames.iter().for_each(|(place, is_dashed)| frame(canvas, *place, *is_dashed, art.unit));
            }
        });
    }

    fn place_fill(&self) {
        let Some((paper, _)) = &self.fill else { return };
        // A fresh view covers the hole it belongs to.
        let hole = self.editor.borrow().hole().filter(|_| self.fresh.get() == FreshView::Normal);
        paper.show(hole.is_some());
        let Some(hole) = hole else { return };
        let size = paper.measure(Size::INFINITE);
        let place = self.to_units.get().bounds(to_rect(hole.on_board()));
        let room = self.room();
        // Under the hole, or above it at the bottom of the screen.
        let below = place.bottom() + 10.0;
        let y = if below + size.h <= room.h - 60.0 { below } else { (place.y - 10.0 - size.h).max(10.0) };
        paper.set_at(pt(place.x.clamp(10.0, (room.w - size.w - 10.0).max(10.0)), y));
    }

    pub fn show_filling(&self, is_busy: bool) {
        let Some((_, button)) = &self.fill else { return };
        button.set_text(words::get(if is_busy { "BoardFilling" } else { "BoardFill" }));
        button.el.set_enabled(!is_busy);
        self.place_fill();
    }

    // ---- Pointer

    fn on_pointer(&self, event: &Event) -> bool {
        match event {
            Event::Down { at, button: Button::Left, clicks, .. } => self.pressed(*at, *clicks),
            Event::Move { at, .. } => {
                let at = self.to_image(*at);
                if self.is_held.get() {
                    if self.editor.borrow_mut().drag(at) {
                        self.edit(|_| ());
                    }
                } else if self.editor.borrow_mut().point(at) {
                    self.draw();
                }
            }
            Event::Up { button: Button::Left, .. } if self.is_held.take() => {
                self.edit(Editor::release);
                self.el.release_capture();
            }
            // Taken away, for example by Alt+Tab in the middle of a drag: what is done so far counts. After an ordinary release nothing
            // is left to do.
            Event::CaptureLost if self.is_held.take() => self.edit(Editor::release),
            _ => return false,
        }
        true
    }
    fn pressed(&self, at: Point, clicks: u32) {
        if self.fresh.get() != FreshView::Normal {
            self.show_fresh_view(FreshView::Normal);
            let told = self.fresh_ended.borrow().clone();
            if let Some(told) = told {
                told();
            }
            return;
        }
        let at = self.to_image(at);
        self.finish_writing();
        self.el.focus();
        let is_on_note = || clicks == 2 && self.editor.borrow().note_at(at).is_some();
        let tool = self.see(|e| e.tool);
        if tool == BoardTool::Text || tool == BoardTool::Select && is_on_note() {
            self.start_writing(at);
            return;
        }
        self.el.capture();
        self.is_held.set(true);
        self.edit(|e| e.press(at));
    }

    // ---- Notes

    pub fn start_writing(&self, at: PixelPoint) {
        let old = self.editor.borrow().note_at(at);
        let at = old.as_ref().map_or(at, |o| o.at);
        // Typed in units at the size it will have on the picture.
        let field = paper_input(words::get("BoardNote"), NOTE_FONT).id("BoardNote");
        field.widget().max_length.set(300);
        field.widget().takes_enter.set(true);
        field.set_text(old.as_ref().map_or("", |o| &o.text));
        let inside = field.el.clone().width(NOTE_WIDTH);
        let me = self.me.clone();
        let paper = card(Some(ink::PAPER.into()), Some(pen(ink::IRON, 2.0)), 0.0, edges(8.0, 0.0, 8.0, 4.0), inside).on(is_press).on_first(
            move |_, event| {
                let (Event::KeyDown { key, mods, .. }, Some(me)) = (event, me.upgrade()) else { return false };
                match *key {
                    Key::ENTER if !mods.shift => me.finish_writing(),
                    Key::ESCAPE => drop(me.stop_writing()),
                    _ => return false,
                }
                me.el.focus();
                true
            },
        );
        let (place, room) = (self.to_units.get().apply(pt(at.x as f64, at.y as f64)), self.room());
        paper.set_at(pt(place.x.clamp(0.0, (room.w - NOTE_WIDTH - 20.0).max(0.0)), place.y.clamp(0.0, (room.h - 60.0).max(0.0))));
        self.over.add(paper.clone());
        let input = field.input.clone();
        *self.writing.borrow_mut() = Some(Writing { field, paper, old, at });
        self.draw();
        input.focus();
        input.widget::<Input>().expect("made as one").select_all(&input);
    }
    #[cfg(test)]
    /// The box of the note being written.
    pub fn writing(&self) -> Option<Field> {
        self.writing.borrow().as_ref().map(|w| w.field.clone())
    }
    /// Keeps what has been typed.
    pub fn finish_writing(&self) {
        if let Some(w) = self.stop_writing() {
            self.edit(|e| e.write(w.old.as_ref(), w.at, &w.field.text()));
        }
    }
    fn stop_writing(&self) -> Option<Writing> {
        let w = self.writing.borrow_mut().take()?;
        self.over.remove(&w.paper);
        self.draw();
        Some(w)
    }

    // ---- Keys

    /// Keys that work wherever the keyboard is, on the picture or in the panel.
    pub fn on_shared_key(&self, key: Key, mods: Mods) -> bool {
        if self.writing.borrow().is_some() {
            return false;
        }
        let (z, y) = (Key::char('Z'), Key::char('Y'));
        match (key, mods.ctrl && !mods.alt, mods.shift) {
            (k, true, false) if k == z => self.edit(Editor::undo),
            (k, true, false) if k == y => self.edit(Editor::redo),
            (k, true, true) if k == z => self.edit(Editor::redo),
            (Key::DELETE, ..) => self.edit(Editor::delete),
            _ => return false,
        }
        true
    }
    fn on_key(&self, event: &Event) -> bool {
        let Event::KeyDown { key, mods, .. } = event else { return false };
        if self.writing.borrow().is_some() || self.fill.as_ref().is_some_and(|(_, button)| button.el.is_focused()) {
            return false;
        }
        let step = if mods.shift { 10 } else { 2 };
        let (dx, dy) = match *key {
            Key::LEFT => (-step, 0),
            Key::RIGHT => (step, 0),
            Key::UP => (0, -step),
            Key::DOWN => (0, step),
            _ => return self.on_shared_key(*key, *mods),
        };
        self.edit(|e| e.nudge(dx, dy));
        true
    }
}

fn is_press(_: &El, event: &Event) -> bool {
    matches!(event, Event::Down { button: Button::Left, .. })
}

fn frame(canvas: &mut Canvas, place: Rect, is_dashed: bool, u: f64) {
    let place = place.grow(3.0 * u);
    let (under, over) = if is_dashed { (5.0, 2.5) } else { (3.5, 1.5) };
    let line = pen(ink::ORANGE, over * u).flat();
    canvas.stroke_rounded(place, 4.0 * u, &pen(ink::IRON, under * u));
    canvas.stroke_rounded(place, 4.0 * u, &if is_dashed { line.dashed(&[3.0, 2.0]) } else { line });
}
