//! The editor over the whole monitor: the mockup fitted to the screen on a plain desk, its elements to move, resize and retype, a loop to
//! point Fuse at a spot, and in a corner only the copy button and the close button.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use fuse_contracts::*;
use fuse_ui::*;

use super::art::{MOTION_LENGTH, MOTION_STAGGER, MockupArt, Now, parse, to_rect, turn};
use super::brief::motion;
use super::colour_card::{ColourCard, paper};
use super::editor::{Editor, Press, handles};
use super::note_box::{BOX_WIDTH, NoteBox};
use super::pins::{NOTE_WIDTH, PIN, Pin, PinNote};
use crate::drawing::ink;
use crate::drawing::pixels::distance;
use crate::island::notch::is_side;
use crate::panels::controls::{Look, PaperButton, set_plain, spec};
use crate::panels::cord::{self, CordEnd};
use crate::panels::view::Act;
use crate::panels::words::get;
use crate::placement::MonitorArea;

const GAP: f64 = 56.0;
const STRIP_ROOM: f64 = 76.0;
/// Nothing on the desk comes closer to the edge of the screen.
const MARGIN: f64 = 8.0;
const DESK: Color = Color::rgb(0xDE, 0xDF, 0xD8);
const MOTIONS: [MockupMotion; 6] =
    [MockupMotion::None, MockupMotion::Fade, MockupMotion::SlideUp, MockupMotion::SlideLeft, MockupMotion::Scale, MockupMotion::Pop];

/// What only the window can do.
pub struct Outside {
    pub copy: Act,
    pub close: Act,
    /// The user drew a loop.
    pub circled: Act,
    /// Enter on the page: a note about the whole page.
    pub note_wanted: Act,
    pub note_closed: Act,
}

pub struct MockupView {
    pub el: El,
    me: Weak<Self>,
    pub art: MockupArt,
    editor: RefCell<Editor>,
    outside: Outside,
    face: El,
    strip: El,
    told: El,
    motion: PaperButton,
    /// Under what is selected on a live page.
    tools: El,
    colour: PaperButton,
    arrange: PaperButton,
    pub colours: ColourCard,
    pin_layer: El,
    pins: RefCell<Vec<Rc<Pin>>>,
    /// The user's own notes as they are pinned now.
    pinned: RefCell<Vec<MockupNote>>,
    pub pin_note: PinNote,
    /// Clicked open, so it stays when the pointer leaves.
    is_pin_note_held: Cell<bool>,
    over: El,
    note: RefCell<Option<Rc<NoteBox>>>,
    retyping: RefCell<Option<Retyping>>,
    ending: RefCell<Option<(CordEnd, El)>>,
    /// Units for one image pixel.
    scale: Cell<f64>,
    to_units: Cell<Matrix>,
    room: Cell<Size>,
    /// The button that went down on the page and is not up yet.
    held: Cell<Option<Button>>,
    playing: RefCell<Option<Playing>>,
    drawn: RefCell<Drawn>,
}

struct Retyping {
    id: String,
    paper: El,
    input: El,
}

struct Playing {
    since: Duration,
    /// None plays the whole page.
    only: Option<String>,
    _timer: Timer,
}

/// What was shown last, so that only what is different is drawn again.
#[derive(Default)]
struct Drawn {
    page: Option<Rc<Mockup>>,
    marks: Vec<Mark>,
}

/// Something drawn over the page: a frame, a guide, the loop.
#[derive(Clone, Debug, PartialEq)]
enum Mark {
    Frame {
        place: Rect,
        turn: Matrix,
        is_dashed: bool,
    },
    Handles {
        bounds: PixelRect,
        turn: Matrix,
        knob: Option<Point>,
    },
    Guide(Point, Point),
    /// Where the review found the flaw whose note is open.
    Flaw(Rect),
    Ring(Vec<Point>, bool),
}

impl Mark {
    /// In image pixels; `u` is one unit.
    fn covers(&self, u: f64) -> Rect {
        let place = match self {
            Mark::Frame { place, turn, .. } => turn.bounds(*place),
            Mark::Handles { bounds, turn, knob } => {
                let all = to_rect(*bounds);
                turn.bounds(knob.map_or(all, |knob| all.union(Rect::at(knob, Size::default()))))
            }
            Mark::Guide(from, to) => Rect::between(*from, *to),
            Mark::Flaw(place) => *place,
            Mark::Ring(line, _) => line.iter().skip(1).fold(Rect::at(line[0], Size::default()), |all, p| {
                let (from, to) = (all.origin(), pt(all.right(), all.bottom()));
                Rect::between(pt(from.x.min(p.x), from.y.min(p.y)), pt(to.x.max(p.x), to.y.max(p.y)))
            }),
        };
        place.grow(9.0 * u)
    }

    fn draw(&self, canvas: &mut Canvas, u: f64) {
        match self {
            Mark::Frame { place, turn, is_dashed } => canvas.with_transform(*turn, |canvas| {
                let place = place.grow(2.0 * u);
                let (under, over) = if *is_dashed { (4.0, 2.0) } else { (3.0, 1.2) };
                let line = pen(ink::ORANGE, over * u).flat();
                canvas.stroke_rect(place, &pen(ink::IRON, under * u));
                canvas.stroke_rect(place, &if *is_dashed { line.dashed(&[3.0, 2.0]) } else { line });
            }),
            Mark::Handles { bounds, turn, knob } => canvas.with_transform(*turn, |canvas| {
                let edge = pen(ink::IRON, 1.6 * u);
                for (_, at) in handles(*bounds) {
                    let place = rect(at.x as f64 - 4.0 * u, at.y as f64 - 4.0 * u, 8.0 * u, 8.0 * u);
                    canvas.fill_rect(place, ink::PAPER);
                    canvas.stroke_rect(place, &edge);
                }
                if let Some(knob) = *knob {
                    let edge_of = if knob.y > bounds.bottom() as f64 { bounds.bottom() } else { bounds.y };
                    canvas.line(knob, pt(knob.x, edge_of as f64), &edge);
                    canvas.fill_ellipse(knob, 5.5 * u, 5.5 * u, ink::ORANGE);
                    canvas.stroke_ellipse(knob, 5.5 * u, 5.5 * u, &edge);
                }
            }),
            Mark::Guide(from, to) => canvas.line(*from, *to, &pen(ink::ORANGE, 1.2 * u).flat().dashed(&[4.0, 3.0])),
            Mark::Flaw(place) => canvas.stroke_rect(*place, &pen(ink::IRON, 2.5 * u).flat().dashed(&[3.0, 2.0])),
            Mark::Ring(line, is_closed) => {
                let line = Path::lines(line, *is_closed);
                canvas.stroke(&line, &pen(ink::IRON, 5.0 * u));
                canvas.stroke(&line, &pen(ink::ORANGE, 3.0 * u));
            }
        }
    }
}

fn point(p: PixelPoint) -> Point {
    pt(p.x as f64, p.y as f64)
}

/// The page's own colours, the most used first, no two alike.
pub fn palette(page: &Mockup) -> Vec<String> {
    let mut used: Vec<(&String, usize)> = vec![];
    for hex in page.elements.iter().flat_map(|e| [&e.fill_hex, &e.text_hex]).flatten() {
        match used.iter_mut().find(|(h, _)| *h == hex) {
            Some((_, count)) => *count += 1,
            None => used.push((hex, 1)),
        }
    }
    used.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let mut palette: Vec<(String, Color)> = vec![];
    for hex in [&page.background_hex].into_iter().chain(used.into_iter().map(|(hex, _)| hex)) {
        let color = parse(Some(hex)).filter(|c| palette.iter().all(|p| distance(p.1, *c) > 24));
        palette.extend(color.map(|c| (hex.clone(), c)));
    }
    palette.truncate(10);
    palette.into_iter().map(|p| p.0).collect()
}

/// Kept on the desk, and at its left or top when it is larger than that.
fn within(at: f64, least: f64, size: f64, room: f64) -> f64 {
    at.clamp(least, (room - size - MARGIN).max(least))
}

impl MockupView {
    pub fn new(editor: Editor, art: MockupArt, monitor: MonitorArea, outside: Outside) -> Rc<Self> {
        Rc::new_cyclic(|me: &Weak<Self>| {
            let with = |act: fn(&Self)| {
                let me = me.clone();
                move || {
                    if let Some(me) = me.upgrade() {
                        act(&me);
                    }
                }
            };
            let painter = me.clone();
            let face = drawing(Size::default(), move |_, canvas| {
                if let Some(me) = painter.upgrade() {
                    me.paint(canvas);
                }
            });

            let told = text(spec("", ink::body(13.0), true)).max_width(420.0).down(Place::Center).margin(edges(4.0, 0.0, 14.0, 0.0));
            let told = told.id("MockupTell").role(Role::Status);
            told.show(false);
            let copy = PaperButton::new(Look::Quiet, get("CopyForAi"), with(|me| (me.outside.copy)())).id("CopyForAi").down(Place::Center);
            let close = PaperButton::new(Look::Close, get("Close"), with(|me| (me.outside.close)())).id("Close").down(Place::Center);
            let close = close.margin(12.0, 0.0, 0.0, 0.0);
            // At the right end however long its line gets.
            let strip = paper(8.0, edges(14.0, 4.0, 8.0, 4.0), row(0.0, [told.clone(), copy.el, close.el]));
            let strip = strip.place(Place::End, Place::Start).margin(edges(18.0, 16.0, 18.0, 0.0));

            let motion = PaperButton::new(Look::Chip, "", with(Self::next_motion)).id("Motion");
            motion.el.show(false);
            let colour = PaperButton::new(Look::Chip, get("LiveColour"), with(Self::toggle_colours)).id("Colour");
            let arrange = PaperButton::new(Look::Chip, "", with(|me| me.edit(Editor::arrange))).id("Arrange");
            let remove = PaperButton::new(Look::Chip, get("LiveRemove"), with(|me| me.edit(Editor::remove))).id("Remove");
            let tools = row(8.0, [colour.el.clone(), arrange.el.clone(), remove.el]);
            tools.show(false);
            let picks = me.clone();
            let colours = ColourCard::new(&palette(editor.state()), move |hex| {
                if let Some(me) = picks.upgrade() {
                    me.edit(|e| e.recolour(hex));
                }
            });
            colours.el.show(false);
            let chips = free([motion.el.clone(), tools.clone(), colours.el.clone()]);

            let removes = me.clone();
            let pin_note = PinNote::new(move |note| {
                if let Some(me) = removes.upgrade() {
                    me.close_pin_note();
                    me.edit(|e| e.remove_note(note));
                }
            });
            let pin_layer = free([]);
            let over = free([pin_note.el.clone()]);
            let (first, after) = (me.clone(), me.clone());
            let all = layers([face.clone(), strip.clone(), chips, pin_layer.clone(), over.clone()]);
            let el = card(Some(DESK.into()), None, 0.0, Edges::default(), all)
                .name(get("Mockup"))
                .focusable(true)
                .ink(Some(ink::IRON))
                .on_first(move |_, event| first.upgrade().is_some_and(|me| me.on_key_event(event)))
                .on(move |_, event| after.upgrade().is_some_and(|me| me.on_pointer(event)));
            let view = Self {
                el,
                me: me.clone(),
                art,
                editor: RefCell::new(editor),
                outside,
                face,
                strip,
                told,
                motion,
                tools,
                colour,
                arrange,
                colours,
                pin_layer,
                pins: RefCell::default(),
                pinned: RefCell::default(),
                pin_note,
                is_pin_note_held: Cell::default(),
                over,
                note: RefCell::default(),
                retyping: RefCell::default(),
                ending: RefCell::default(),
                scale: Cell::new(1.0),
                to_units: Cell::default(),
                room: Cell::default(),
                held: Cell::default(),
                playing: RefCell::default(),
                drawn: RefCell::default(),
            };
            view.place(monitor);
            view
        })
    }

    /// Looks at the work.
    pub fn see<R>(&self, look: impl FnOnce(&Editor) -> R) -> R {
        look(&self.editor.borrow())
    }
    /// Changes it, and shows what became of it.
    pub fn edit<R>(&self, change: impl FnOnce(&mut Editor) -> R) -> R {
        let made = change(&mut self.editor.borrow_mut());
        self.show_notes();
        self.draw();
        made
    }

    /// Fits the mockup into the monitor below the strip, never larger than two physical pixels per image pixel.
    pub fn place(&self, monitor: MonitorArea) {
        let room = Size::new(monitor.bounds.width as f64 / monitor.scale, monitor.bounds.height as f64 / monitor.scale);
        let (w, h) = self.see(|e| (e.width() as f64, e.height() as f64));
        let fits = ((room.w - GAP * 2.0) / w).min((room.h - STRIP_ROOM - GAP) / h);
        let scale = fits.min(2.0 / monitor.scale).max(0.05);
        self.editor.borrow_mut().set_unit(1.0 / scale);
        let (x, y) = ((room.w - w * scale) / 2.0, STRIP_ROOM + (room.h - STRIP_ROOM - GAP - h * scale) / 2.0);
        self.scale.set(scale);
        self.room.set(room);
        self.to_units.set(Matrix::new(scale, 0.0, 0.0, scale, x, y));
        self.place_pins();
        self.finish_retyping();
        if let Some(note) = self.note() {
            self.place_note(&note);
        }
        self.face.invalidate_paint();
        self.draw();
    }
    #[cfg(test)]
    /// Image pixels to units on this view.
    pub fn to_units(&self) -> Matrix {
        self.to_units.get()
    }
    pub fn to_image(&self, units: Point) -> PixelPoint {
        let p = self.to_units.get().inverse().map_or(Point::default(), |m| m.apply(units));
        PixelPoint::new(p.x.floor() as i32, p.y.floor() as i32)
    }
    fn to_view(&self, r: PixelRect) -> Rect {
        self.to_units.get().bounds(to_rect(r))
    }
    fn page(&self) -> PixelRect {
        self.see(|e| PixelRect::new(0, 0, e.width(), e.height()))
    }

    // ---- Drawing

    fn marks(&self) -> Vec<Mark> {
        let editor = self.editor.borrow();
        let frame = |e: &MockupElement, is_dashed| Mark::Frame { place: to_rect(e.bounds), turn: turn(e), is_dashed };
        let mut marks = vec![];
        let selected = editor.selected();
        if let Some(hover) = editor.hover().filter(|h| selected.is_none_or(|s| s.id != h.id)) {
            marks.push(frame(hover, false));
        }
        if let Some(s) = selected.filter(|_| self.retyping.borrow().is_none()) {
            let all = editor.selection();
            marks.extend(all.iter().skip(1).map(|e| frame(e, true)));
            marks.push(frame(s, true));
            if all.len() == 1 {
                let knob = editor.state().is_live.then(|| point(editor.knob(s)));
                marks.push(Mark::Handles { bounds: s.bounds, turn: turn(s), knob });
            }
        }
        let (w, h) = (editor.width() as f64, editor.height() as f64);
        marks.extend(editor.guides().iter().map(|guide| {
            let at = guide.at as f64;
            if guide.is_vertical { Mark::Guide(pt(at, 0.0), pt(at, h)) } else { Mark::Guide(pt(0.0, at), pt(w, at)) }
        }));
        marks.extend(self.pin_note.pin().map(|open| Mark::Flaw(to_rect(open.flaw.bounds))));
        if let Some(ring) = editor.ring().filter(|r| r.len() > 1) {
            marks.push(Mark::Ring(ring.iter().map(|p| point(*p)).collect(), self.note.borrow().is_some()));
        }
        marks
    }

    fn draw(&self) {
        let new = Drawn { page: Some(self.see(|e| e.state().clone())), marks: self.marks() };
        let old = self.drawn.replace(new);
        {
            let new = self.drawn.borrow();
            let is_same = matches!((&old.page, &new.page), (Some(a), Some(b)) if Rc::ptr_eq(a, b));
            if !is_same {
                self.face.invalidate_paint();
            } else if old.marks != new.marks {
                let (u, to_units) = (1.0 / self.scale.get(), self.to_units.get());
                let gone = old.marks.iter().filter(|m| !new.marks.contains(m));
                let come = new.marks.iter().filter(|m| !old.marks.contains(m));
                gone.chain(come).for_each(|m| self.face.invalidate_part(to_units.bounds(m.covers(u))));
            }
        }
        let is_over = self.see(|e| e.hover().is_some());
        self.el.set_cursor(Some(if is_over { Cursor::Move } else { Cursor::Cross }));
        self.place_tools();
    }

    fn paint(&self, canvas: &mut Canvas) {
        let editor = self.editor.borrow();
        let u = editor.unit();
        let page = to_rect(PixelRect::new(0, 0, editor.width(), editor.height()));
        let (playing, retyping) = (self.playing.borrow(), self.retyping.borrow());
        let now = Now {
            playing: playing.as_ref().map(|p| (now() - p.since).as_secs_f64()),
            only: playing.as_ref().and_then(|p| p.only.as_deref()),
            hidden: retyping.as_ref().map(|r| &*r.id),
        };
        canvas.with_transform(self.to_units.get(), |canvas| {
            // A soft cast under the page, then the page.
            canvas.fill_rect(page.shift(pt(4.0 * u, 6.0 * u)), ink::SOFT_CAST);
            canvas.with_clip(page, |canvas| self.art.draw(canvas, editor.state(), &editor.in_drawing_order(), editor.homes(), now));
            self.drawn.borrow().marks.iter().for_each(|mark| mark.draw(canvas, u));
        });
    }

    // ---- What can be done with the selection

    /// Under the selected element: its motion's name, or on a live page what can be done with it.
    fn place_tools(&self) {
        let editor = self.editor.borrow();
        let is_live = editor.state().is_live;
        let chips = if is_live { &self.tools } else { &self.motion.el };
        let is_noting = editor.ring().is_some() && self.note.borrow().is_some();
        let Some(selected) = editor.selected().filter(|_| self.retyping.borrow().is_none() && !is_noting) else {
            chips.show(false);
            self.colours.el.show(false);
            return;
        };
        let chosen = editor.selection();
        if is_live {
            let has_colour = chosen.iter().any(|c| c.kind != MockupKind::Image);
            self.colour.el.show(has_colour);
            if !has_colour {
                self.colours.el.show(false);
            }
            self.arrange.el.show(editor.is_row().is_some());
            self.arrange.set_text(get(if editor.is_row() == Some(true) { "LiveColumn" } else { "LiveRow" }));
        } else {
            self.motion.set_text(motion(selected.motion));
        }
        chips.show(true);
        let (size, room) = (chips.measure(Size::INFINITE), self.room.get());
        // What a turned thing covers is its corners' box.
        let covers = |e: &MockupElement| self.to_units.get().bounds(turn(e).bounds(to_rect(e.bounds)));
        let place = chosen.iter().skip(1).fold(covers(chosen[0]), |all, e| all.union(covers(e)));
        let below = place.bottom() + 10.0;
        let y = if below + size.h <= room.h - MARGIN { below } else { (place.y - 10.0 - size.h).max(STRIP_ROOM) };
        let x = within(place.x, MARGIN, size.w, room.w);
        chips.set_at(pt(x, y));
        let card = self.colours.el.measure(Size::INFINITE);
        let below = y + size.h + MARGIN;
        let y = if below + card.h <= room.h - MARGIN { below } else { (y - MARGIN - card.h).max(MARGIN) };
        self.colours.el.set_at(pt(within(x, MARGIN, card.w, room.w), y));
    }

    fn are_colours_open(&self) -> bool {
        self.colours.el.get_visibility() == Visibility::Visible
    }
    fn toggle_colours(&self) {
        self.colours.el.show(!self.are_colours_open());
        self.place_tools();
    }

    /// A click gives the element the next motion and plays it.
    fn next_motion(&self) {
        let Some((id, now)) = self.see(|e| e.selected().map(|e| (e.id.clone(), e.motion))) else { return };
        let at = MOTIONS.iter().position(|m| *m == now).unwrap_or(0);
        let next = MOTIONS[(at + 1) % MOTIONS.len()];
        self.edit(|e| e.set_motion(&id, next));
        if next != MockupMotion::None {
            self.play(Some(id));
        }
    }
    /// Plays the entrances: of one element, or of the whole page in drawing order.
    pub fn play(&self, only: Option<String>) {
        let others = if only.is_none() { self.see(|e| e.state().elements.len()) } else { 1 };
        let length = MOTION_LENGTH + MOTION_STAGGER * others as f64;
        let me = self.me.clone();
        let timer = each_frame(move |time| {
            let Some(me) = me.upgrade() else { return false };
            me.face.invalidate_paint();
            let goes_on = time.as_secs_f64() <= length;
            if !goes_on {
                // Not while it runs: this is what holds it.
                let over = me.playing.take();
                later(move || drop(over));
            }
            goes_on
        });
        *self.playing.borrow_mut() = Some(Playing { since: now(), only, _timer: timer });
        self.face.invalidate_paint();
    }
    #[cfg(test)]
    pub fn is_playing(&self) -> bool {
        self.playing.borrow().is_some()
    }

    // ---- Pins

    pub fn pins(&self) -> Vec<Rc<Pin>> {
        self.pins.borrow().clone()
    }
    /// The review's flaws, numbered as they were there. They stay where they were found, whatever moves over them.
    pub fn show_flaws(&self, flaws: &[DesignFlaw]) {
        self.close_pin_note();
        self.pins.take().iter().for_each(|old| self.pin_layer.remove(&old.el));
        flaws.iter().for_each(|flaw| self.add_pin(flaw.clone(), None));
        self.pinned.take();
        self.show_notes();
        self.place_pins();
    }
    fn add_pin(&self, flaw: DesignFlaw, note: Option<usize>) {
        let number = self.pins.borrow().len() + 1;
        let with = |act: fn(&Self, &Rc<Pin>)| {
            let me = self.me.clone();
            move || {
                let pin = me.upgrade().and_then(|me| me.pins.borrow().get(number - 1).cloned().map(|pin| (me.clone(), pin)));
                if let Some((me, pin)) = pin {
                    act(&me, &pin);
                }
            }
        };
        let click = with(|me, pin| {
            if me.is_pin_note_held.get() && me.is_open(pin) {
                me.close_pin_note();
            } else {
                me.open_pin_note(pin);
                me.is_pin_note_held.set(true);
            }
        });
        let enter = with(|me, pin| {
            if !me.is_pin_note_held.get() {
                me.open_pin_note(pin);
            }
        });
        let leave = with(|me, pin| {
            if !me.is_pin_note_held.get() && me.is_open(pin) {
                me.close_pin_note();
            }
        });
        let pin = Pin::new(number, flaw, note, click);
        let _: El = pin.el.clone().on(move |_, event| {
            match event {
                Event::Enter => enter(),
                Event::Leave => leave(),
                _ => {}
            }
            false
        });
        self.pin_layer.add(pin.el.clone());
        self.pins.borrow_mut().push(pin);
    }
    fn is_open(&self, pin: &Rc<Pin>) -> bool {
        self.pin_note.pin().is_some_and(|open| Rc::ptr_eq(&open, pin))
    }

    /// The user's own notes, numbered on from the flaws.
    fn show_notes(&self) {
        let state = self.see(|e| e.state().clone());
        if *self.pinned.borrow() == state.notes {
            return;
        }
        *self.pinned.borrow_mut() = state.notes.clone();
        self.close_pin_note();
        // Taken out first: a pin that goes from under the pointer is told so at once, and looks at the pins.
        let gone: Vec<_> = self.pins.borrow_mut().extract_if(.., |pin| pin.note.is_some()).collect();
        gone.iter().for_each(|pin| self.pin_layer.remove(&pin.el));
        for (index, note) in state.notes.iter().enumerate() {
            let bounds = note.area.unwrap_or(self.page());
            let flaw = DesignFlaw { title: note.text.clone(), severity: FlawSeverity::Major, bounds, ..Default::default() };
            self.add_pin(flaw, Some(index));
        }
        self.place_pins();
    }

    /// Each pin at the top left corner of its flaw, half outside it so it covers little of it, and always on the view.
    fn place_pins(&self) {
        let room = self.room.get();
        // Move only colliding pins, including ones clamped to the same edge. Done pins stay clickable.
        let (right, bottom) = ((room.w - PIN).max(0.0), (room.h - PIN).max(0.0));
        let free = |place: Rect, placed: &[Point]| {
            let x = (place.x - PIN / 2.0).clamp(0.0, right);
            let y = (place.y - PIN / 2.0).clamp(0.0, bottom);
            for distance in 0..=((right + bottom) / PIN) as i32 {
                for dy in -distance..=distance {
                    let top = y + dy as f64 * PIN;
                    if !(0.0..=bottom).contains(&top) {
                        continue;
                    }
                    let dx = (distance - dy.abs()) as f64 * PIN;
                    for left in [x + dx, x - dx] {
                        let overlaps = |p: &Point| (p.x - left).abs() < PIN - 0.001 && (p.y - top).abs() < PIN - 0.001;
                        if (0.0..=right).contains(&left) && !placed.iter().any(overlaps) {
                            return pt(left, top);
                        }
                    }
                }
            }
            pt(x, y)
        };
        let mut placed = Vec::new();
        for pin in &*self.pins.borrow() {
            let at = free(self.to_view(pin.flaw.bounds), &placed);
            placed.push(at);
            pin.el.set_at(at);
        }
        if let Some(open) = self.pin_note.pin() {
            self.place_pin_note(&open);
        }
    }
    fn open_pin_note(&self, pin: &Rc<Pin>) {
        self.is_pin_note_held.set(false);
        self.pin_note.show(pin);
        self.place_pin_note(pin);
        self.draw();
    }
    /// Beside the flaw, never over it: right of it, else left of it, else under it.
    fn place_pin_note(&self, pin: &Pin) {
        let size = self.pin_note.el.measure(Size::new(NOTE_WIDTH, f64::INFINITY));
        let (area, room) = (self.to_view(pin.flaw.bounds), self.room.get());
        let (right, left) = (area.right() + 12.0, area.x - 12.0 - size.w);
        let (x, y) = if right + size.w <= room.w - MARGIN {
            (right, area.y)
        } else if left >= MARGIN {
            (left, area.y)
        } else {
            (area.x, area.bottom() + 12.0)
        };
        self.pin_note.el.set_at(pt(within(x, MARGIN, size.w, room.w), within(y, MARGIN, size.h, room.h)));
    }
    fn close_pin_note(&self) {
        self.is_pin_note_held.set(false);
        if self.pin_note.pin().is_some() {
            self.pin_note.hide();
            self.draw();
        }
    }

    // ---- Telling

    /// The strip stands at the end of the screen the island is not at, so the island never covers its words.
    pub fn keep_clear_of(&self, edge: ScreenEdge, at: f64) {
        let is_island_right = edge == ScreenEdge::Right || !is_side(edge) && at > 0.5;
        self.strip.set_across(if is_island_right { Place::Start } else { Place::End });
    }
    #[cfg(test)]
    pub fn strip(&self) -> &El {
        &self.strip
    }
    /// One line in the strip; None takes it away.
    pub fn tell(&self, line: Option<&str>) {
        set_plain(&self.told, line.unwrap_or_default());
        self.told.show(line.is_some());
    }
    #[cfg(test)]
    pub fn told(&self) -> Option<String> {
        crate::panels::controls::said(&self.told).filter(|_| self.told.get_visibility() == Visibility::Visible)
    }

    // ---- Pointer

    fn on_pointer(&self, event: &Event) -> bool {
        match event {
            Event::Down { at, button: button @ (Button::Left | Button::Right), clicks, mods } => self.pressed(*at, *button, *clicks, *mods),
            Event::Move { at, .. } => {
                let at = self.to_image(*at);
                if self.held.get().is_some() {
                    self.edit(|e| e.drag(at));
                } else if self.editor.borrow_mut().point(at) {
                    self.draw();
                }
            }
            Event::Up { button, .. } if self.held.get() == Some(*button) => {
                self.held.set(None);
                self.el.release_capture();
                self.release();
            }
            // Taken away in the middle of a drag: what is done so far counts.
            Event::CaptureLost if self.held.take().is_some() => self.release(),
            _ => return false,
        }
        true
    }
    fn pressed(&self, at: Point, button: Button, clicks: u32, mods: Mods) {
        if self.held.get().is_some() {
            return;
        }
        self.finish_retyping();
        let at = self.to_image(at);
        let is_left = button == Button::Left;
        if is_left {
            self.close_pin_note();
        }
        self.el.focus();
        let words = || self.see(|e| e.hit(at).filter(|h| can_retype(h, e.state().is_live)).cloned());
        if let Some(element) = (is_left && clicks == 2).then(words).flatten() {
            return self.start_retyping(&element);
        }
        self.el.capture();
        self.held.set(Some(button));
        // The right button always draws a loop, even starting on an element.
        let how = if !is_left || mods.alt {
            Press::Loop
        } else if mods.shift && self.see(|e| e.state().is_live) {
            Press::Add
        } else {
            Press::Plain
        };
        self.edit(|e| e.press(at, how));
    }
    pub fn release(&self) {
        if self.edit(Editor::release) {
            (self.outside.circled)();
        }
    }

    // ---- The note

    pub fn note(&self) -> Option<Rc<NoteBox>> {
        self.note.borrow().clone()
    }
    pub fn open_note(&self, note: &Rc<NoteBox>) {
        self.close_note();
        *self.note.borrow_mut() = Some(note.clone());
        self.over.add(note.el.clone());
        self.place_note(note);
        self.draw();
    }
    /// Beside the loop, on whichever side has room; with no loop, at the top left of the page.
    fn place_note(&self, note: &NoteBox) {
        let size = note.el.measure(Size::new(BOX_WIDTH, f64::INFINITY));
        let page = self.to_view(self.page());
        let area = self.see(Editor::focus).map_or(Rect::at(page.origin(), Size::default()), |focus| self.to_view(focus));
        let room = self.room.get();
        let (right, left) = (area.right() + 16.0, area.x - 16.0 - size.w);
        let x = if right + size.w <= room.w - MARGIN {
            right
        } else if left >= MARGIN {
            left
        } else {
            within(area.x, MARGIN, size.w, room.w)
        };
        note.el.set_at(pt(x, within(area.y, STRIP_ROOM, size.h, room.h)));
    }
    pub fn close_note(&self) {
        if let Some(note) = self.note.take() {
            self.over.remove(&note.el);
            self.draw();
        }
    }

    /// The last moment of the wait, laid over where the cord was.
    pub fn end_cord(&self, end: CordEnd, is_motion_on: bool) {
        let Some(note) = self.note().filter(|_| is_motion_on) else { return };
        let (Some(cord), Some(at)) = (note.cord(), note.el.find("Cord")) else { return };
        if let Some(host) = self.el.host() {
            host.lay_out();
        }
        let Some(to_view) = at.to(&self.over) else { return };
        let me = self.me.clone();
        let el = cord::ending(end, cord.burnt(), move || {
            if let Some(me) = me.upgrade() {
                me.drop_ending();
            }
        });
        el.set_at(to_view.apply(cord::BOMB) - cord::ENDING_BOMB);
        self.drop_ending();
        self.over.add(el.clone());
        *self.ending.borrow_mut() = Some((end, el));
    }
    fn drop_ending(&self) {
        let over = self.ending.take();
        if let Some((_, el)) = over {
            self.over.remove(&el);
        }
    }
    #[cfg(test)]
    pub fn ending(&self) -> Option<CordEnd> {
        self.ending.borrow().as_ref().map(|e| e.0)
    }

    // ---- Retyping

    pub fn start_retyping(&self, element: &MockupElement) {
        self.finish_retyping();
        let place = self.to_view(element.bounds);
        let size = if element.font_size > 0.0 { element.font_size } else { (element.bounds.height as f64 * 0.5).max(10.0) };
        let is_bold = element.bold || matches!(element.kind, MockupKind::Title | MockupKind::Button);
        let font = Font { weight: if is_bold { 700 } else { 400 }, ..ink::body((size * self.scale.get()).max(9.0)) };
        let field = input(font, ink::ORANGE.alpha(115)).ink(Some(ink::IRON)).id("MockupRetype");
        let widget = field.widget::<Input>().expect("just made");
        let takes_lines = element.kind == MockupKind::Text;
        widget.takes_enter.set(takes_lines);
        widget.set_text(&field, element.text.as_deref().unwrap_or_default());
        let me = self.me.clone();
        let inside = card(Some(ink::PAPER.into()), Some(pen(ink::ORANGE, 2.0)), 0.0, Edges::all(4.0), field.clone())
            .width(place.w.max(60.0))
            .min_height(place.h)
            .on(|_, event| matches!(event, Event::Down { button: Button::Left, .. }))
            .on_first(move |_, event| {
                let (Event::KeyDown { key, mods, .. }, Some(me)) = (event, me.upgrade()) else { return false };
                match *key {
                    Key::ENTER if !(takes_lines && mods.shift) => me.finish_retyping(),
                    Key::ESCAPE => drop(me.stop_retyping()),
                    _ => return false,
                }
                me.el.focus();
                true
            });
        inside.set_at(pt(place.x - 4.0, place.y - 4.0));
        self.over.add(inside.clone());
        *self.retyping.borrow_mut() = Some(Retyping { id: element.id.clone(), paper: inside, input: field.clone() });
        self.face.invalidate_paint();
        self.draw();
        field.focus();
        field.widget::<Input>().expect("just made").select_all(&field);
    }
    #[cfg(test)]
    /// The box the words of an element are being retyped in.
    pub fn retyping(&self) -> Option<El> {
        self.retyping.borrow().as_ref().map(|r| r.input.clone())
    }
    /// Keeps what was typed.
    pub fn finish_retyping(&self) {
        if let Some(r) = self.stop_retyping() {
            let words = r.input.widget::<Input>().expect("made as one").text();
            self.edit(|e| e.retype(&r.id, &words));
        }
    }
    fn stop_retyping(&self) -> Option<Retyping> {
        let r = self.retyping.take()?;
        self.over.remove(&r.paper);
        self.face.invalidate_paint();
        self.draw();
        Some(r)
    }

    // ---- Keys

    fn on_key_event(&self, event: &Event) -> bool {
        let Event::KeyDown { key, mods, .. } = event else { return false };
        let focused = self.el.host().and_then(|h| h.focused()).filter(|e| *e != self.el);
        // Typing in the note or over an element is not a key on the page.
        let is_typing = focused.as_ref().is_some_and(|e| e.widget::<Input>().is_some());
        // A button or a pin that has the keyboard is pressed with these.
        let is_pressing = focused.is_some() && matches!(*key, Key::ENTER | Key::SPACE);
        self.retyping.borrow().is_none() && !is_typing && !is_pressing && self.on_key(*key, *mods)
    }
    /// Keys on the page: undo and redo, arrows to nudge, Space to play, Enter for a note about the whole page, Esc to put things down.
    pub fn on_key(&self, key: Key, mods: Mods) -> bool {
        let (z, y) = (Key::char('Z'), Key::char('Y'));
        let (is_live, is_any) = self.see(|e| (e.state().is_live, e.selected().is_some()));
        let is_ctrl = mods.ctrl && !mods.alt;
        let step = if mods.shift { 10 } else { 1 };
        let nudge = |dx: i32, dy: i32| self.edit(|e| e.nudge(dx, dy));
        match key {
            k if k == z && is_ctrl && !mods.shift => self.edit(Editor::undo),
            k if is_ctrl && (k == y && !mods.shift || k == z) => self.edit(Editor::redo),
            Key::LEFT if is_any => nudge(-step, 0),
            Key::RIGHT if is_any => nudge(step, 0),
            Key::UP if is_any => nudge(0, -step),
            Key::DOWN if is_any => nudge(0, step),
            Key::DELETE if is_live && is_any => self.edit(Editor::remove),
            Key::ESCAPE if self.are_colours_open() => self.colours.el.show(false),
            Key::SPACE if !is_live => self.play(None),
            Key::ENTER => (self.outside.note_wanted)(),
            Key::ESCAPE if self.pin_note.pin().is_some() => self.close_pin_note(),
            Key::ESCAPE if self.note.borrow().is_some() => (self.outside.note_closed)(),
            Key::ESCAPE if is_any => self.edit(|e| e.select(None)),
            _ => return false,
        }
        true
    }
}

/// A panel on a live page is only known by the words on it.
fn can_retype(e: &MockupElement, is_live: bool) -> bool {
    e.text.is_some()
        && !matches!(e.kind, MockupKind::Image | MockupKind::Icon | MockupKind::Line)
        && !(is_live && e.kind == MockupKind::Box)
}
