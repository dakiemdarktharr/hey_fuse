//! Fuse's home: a black notch grown out of an edge of the screen, the top one until the user drags it elsewhere. It changes shape for what
//! it shows, always the same way round: the old content goes, the shape moves in three phases (a pull up into the edge, the drop, a
//! settle), and the new content comes in from a blur. Content never travels with the shape.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use fuse_contracts::{MenuChoice, ScreenEdge};
use fuse_ui::{
    Align, Button, Cursor, El, Event, Font, Matrix, Place, Point, Rect, Size, Stack, Text, TextSpec, Timer, after, each_frame, every, free,
    layers, now, pt, row, text,
};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetLocaleInfoEx, GetTimeFormatEx, LOCALE_SSHORTTIME, TIME_FORMAT_FLAGS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{HSTRING, PCWSTR};

use super::keycap::Keycap;
use super::moves::{HIT, IN, IslandMove, REST, between};
use super::notch::{self, Notch, SHOULDER, from_top, is_side, notch, turn};
use crate::drawing::{ink, tia};
use crate::panels::words;
use crate::sounds::UiMoment;

/// What the island is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandState {
    /// Tia and the time; hovering adds "Ask Fuse".
    Idle,
    /// The three ways to start, as keycaps. Also while the keys are held.
    Menu,
    /// The shape of a panel, which lies over it; Tia sits at its left.
    Panel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IslandEvent {
    /// The resting pill was pressed, moved while held, and let go.
    Grabbed,
    DragMoved,
    Dropped,
    Clicked,
    /// A keycap was pressed, by click or its key.
    Chosen(MenuChoice),
    /// The shape needs a larger or smaller surface.
    RoomChanged,
    /// A move of the island, as it hits: after the wind-up, at the start of the strong part. At once when nothing moves.
    Moved(UiMoment),
}

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Units. The surface is wide and tall enough for the largest shape and its overshoot.
pub const SURFACE: Size = Size::new(560.0, 96.0);
const SIDE_SURFACE: f64 = 240.0;
/// On the top and bottom edges: Tia, the time and a finger's room at each end, no more.
pub const IDLE: Size = Size::new(112.0, 34.0);
pub const HOVER: Size = Size::new(178.0, 34.0);
/// On the left and right edges the same things stand on top of each other.
const SIDE_IDLE: Size = Size::new(46.0, 78.0);
const SIDE_HOVER: Size = Size::new(46.0, 112.0);
/// The menu's height on the top edge, and the room round its keycaps; its width is what they need.
pub const MENU_HEIGHT: f64 = 64.0;
const MENU_END: f64 = 14.0;
pub const NOTE_ROOM: f64 = 22.0;
/// How near the end of an edge a shape may come, its shoulder included.
pub const EDGE_END: f64 = SHOULDER + 4.0;
const IDLE_TIA: f64 = 26.0;
const MENU_TIA: f64 = 40.0;
const PANEL_TIA: f64 = 30.0;
/// Room on a panel's left for Tia, and how far down she sits on a tall one.
pub const TIA_ROOM: f64 = 50.0;
pub const PANEL_TIA_TOP: f64 = 8.0;

/// How far past the peek shape the pointer may stray, and for how long it must stay out, before the peek closes.
pub const LEAVE_MARGIN: f64 = 8.0;
pub const LEAVE_AFTER: Duration = ms(120);
/// How often the pointer is looked for while the peek is open: closely only as it may be leaving. Resting on the shape it will be heard
/// leaving; the slow look is for a leave that Windows never tells, as when another window comes over the island.
pub const CLOSELY: Duration = ms(30);
pub const RESTING: Duration = Duration::from_secs(1);

pub fn idle_for(edge: ScreenEdge) -> Size {
    if is_side(edge) { SIDE_IDLE } else { IDLE }
}
pub fn hover_for(edge: ScreenEdge) -> Size {
    if is_side(edge) { SIDE_HOVER } else { HOVER }
}

/// Where along an edge a shape starts: centred on the anchor, moved as little as it takes to keep it and its tail within the surface.
pub fn start_along(length: f64, anchor: f64, surface: f64, end: f64, tail: f64) -> f64 {
    let (low, high) = (end, surface - end - length - tail);
    if high < low { ((surface - length - tail) / 2.0).max(0.0) } else { (anchor - length / 2.0).clamp(low, high) }
}

/// The pointer is over this shape as it is drawn, shoulders included. Nothing is past the screen's last row, so a pointer pushed against
/// the edge counts as on it.
pub fn is_over(place: Rect, p: Point, edge: ScreenEdge) -> bool {
    let turned = turn(edge, place.size());
    let Some(back) = from_top(edge, place.size()).inverse() else { return false };
    let local = back.apply(pt(p.x - place.x, p.y - place.y));
    let shoulder = notch::shoulder(turned.h);
    // Along the edge's own row the shape runs from the tip of one shoulder to the other.
    if local.y < 1.0 {
        return local.x >= -shoulder && local.x <= turned.w + shoulder;
    }
    notch::outline(turned, ScreenEdge::Top).contains(local)
}

type Switch = Box<dyn FnOnce(&IslandView)>;

/// A move under way.
struct Moving {
    plan: IslandMove,
    leaving: Option<El>,
    arriving: Option<El>,
    /// Runs once the old content is gone, to put the new in its place.
    switch: Option<Switch>,
    moment: Option<UiMoment>,
    is_switched: bool,
    has_landed: bool,
    /// How much the leaving and the arriving content showed as the move began: less than all, and more than nothing, when it cut another
    /// short.
    left: f64,
    came: f64,
    started: Duration,
}

pub struct IslandView {
    me: Weak<Self>,
    root: El,
    pill: El,
    idle: El,
    idle_line: El,
    ask: El,
    clock: El,
    menu: El,
    /// One line under the keycaps, such as a key another app has taken.
    note: El,
    idle_tia: El,
    menu_tia: El,
    panel_tia: El,
    tia: El,
    keys: Vec<(Keycap, MenuChoice)>,

    state: Cell<IslandState>,
    is_hovered: Cell<bool>,
    is_held: Cell<bool>,
    is_dragged: Cell<bool>,
    is_motion_on: Cell<bool>,
    /// Frames are stepped by the clock; tests and pictures pose them by hand.
    is_driven: Cell<bool>,
    /// Where it ends up, and where a move has it now.
    shape: Cell<Size>,
    drawn: Cell<Size>,
    surface: Cell<Size>,
    /// What hangs after the shape along a side edge and has to stay on the screen too, as the Ask list does.
    tail: Cell<f64>,
    anchor: Cell<Option<f64>>,

    pointer: RefCell<Rc<dyn Fn() -> Option<Point>>>,
    time: RefCell<Rc<dyn Fn() -> SYSTEMTIME>>,
    locale: RefCell<Option<&'static str>>,
    listener: RefCell<Rc<dyn Fn(IslandEvent)>>,

    watch: RefCell<Option<(Duration, Timer)>>,
    out_since: Cell<Option<Duration>>,
    morph_ends: Cell<Duration>,
    moving: RefCell<Option<Moving>>,
    frames: RefCell<Option<Timer>>,
    settle: RefCell<Option<Timer>>,
    hop: RefCell<Option<Timer>>,
    tick: RefCell<Option<Timer>>,
    next_tick: Cell<Duration>,
}

fn line(said: &str, size: f64, weight: u16) -> El {
    text(TextSpec {
        text: said.to_owned(),
        font: Font { weight, ..ink::body(size) },
        runs: vec![],
        max_width: f64::INFINITY,
        align: Align::Left,
        wrap: false,
        line_height: None,
        max_lines: None,
    })
    .down(Place::Center)
}

fn slot(size: f64) -> El {
    free([]).width(size).height(size).down(Place::Center)
}

fn change_text(el: &El, change: impl FnOnce(&mut TextSpec)) {
    el.widget::<Text>().expect("made as text").change(el, change);
}

fn said(el: &El) -> String {
    el.widget::<Text>().expect("made as text").said()
}

fn turn_stack(el: &El, is_row: bool, gap: f64) {
    el.widget::<Stack>().expect("made as a row").turn(el, is_row, gap);
}

fn look(content: &El, opacity: f64, blur: f64) {
    content.set_opacity(opacity);
    content.set_blur(if blur < 0.3 { 0.0 } else { blur });
}

impl IslandView {
    pub fn new(tia: El) -> Rc<Self> {
        let island = Rc::new_cyclic(|me: &Weak<Self>| {
            let key = |id, word, key, choice| {
                let me = me.clone();
                let press = move || {
                    if let Some(island) = me.upgrade() {
                        island.emit(IslandEvent::Chosen(choice));
                    }
                };
                (Keycap::new(id, words::get(word), key, press), choice)
            };
            let keys = vec![
                key("IslandAdjust", "IslandAdjustKey", "1", MenuChoice::Adjust),
                key("IslandAsk", "IslandAskKey", "2", MenuChoice::Ask),
                key("IslandTerms", "IslandTermsKey", "3", MenuChoice::Terms),
            ];
            keys[0].0.set_selected(true);
            let ask = line(words::get("IslandAsk"), 13.0, 700);
            ask.show(false);
            let clock = line("", 13.0, 600).id("IslandClock");
            let note = line("", 12.0, 400).opacity(0.75).id("IslandNote");
            note.show(false);
            let (idle_tia, menu_tia, panel_tia) = (slot(IDLE_TIA), slot(MENU_TIA), slot(PANEL_TIA).at(pt(12.0, 0.0)));
            let idle_line = row(8.0, [idle_tia.clone(), ask.clone(), clock.clone()]).place(Place::Center, Place::Center);
            let idle = layers([idle_line.clone()]).height(IDLE.h);
            let caps = keys.iter().map(|(k, _)| k.el.clone().down(Place::Center));
            let menu = row(10.0, [menu_tia.clone()].into_iter().chain(caps)).height(MENU_HEIGHT);
            menu.show(false);
            let inside = free([idle.clone(), menu.clone(), note.clone(), panel_tia.clone()]).clips(true);
            let pill = notch(inside).id("Island").name("Fuse").cursor(Some(Cursor::Hand)).ink(Some(ink::PAPER));
            Self {
                me: me.clone(),
                root: free([pill.clone()]),
                pill,
                idle,
                idle_line,
                ask,
                clock,
                menu,
                note,
                idle_tia,
                menu_tia,
                panel_tia,
                tia,
                keys,
                state: Cell::new(IslandState::Idle),
                is_hovered: Cell::default(),
                is_held: Cell::default(),
                is_dragged: Cell::default(),
                is_motion_on: Cell::new(true),
                is_driven: Cell::new(true),
                shape: Cell::new(IDLE),
                drawn: Cell::new(IDLE),
                surface: Cell::new(SURFACE),
                tail: Cell::default(),
                anchor: Cell::default(),
                pointer: RefCell::new(Rc::new(|| None)),
                // SAFETY: a plain question.
                time: RefCell::new(Rc::new(|| unsafe { GetLocalTime() })),
                locale: RefCell::default(),
                listener: RefCell::new(Rc::new(|_| ())),
                watch: RefCell::default(),
                out_since: Cell::default(),
                morph_ends: Cell::default(),
                moving: RefCell::default(),
                frames: RefCell::default(),
                settle: RefCell::default(),
                hop: RefCell::default(),
                tick: RefCell::default(),
                next_tick: Cell::default(),
            }
        });
        let me = island.me.clone();
        let _ = island.pill.clone().on(move |_, event| me.upgrade().is_some_and(|i| i.heard(event)));
        island.tia.set_hit(fuse_ui::HitTest::Nothing);
        island.seat(&island.idle_tia, IDLE_TIA);
        island.draw(IDLE);
        island.tick();
        island
    }

    /// The whole surface: what the island's window shows.
    pub fn root(&self) -> &El {
        &self.root
    }
    #[cfg(test)]
    pub fn pill(&self) -> &El {
        &self.pill
    }
    #[cfg(test)]
    pub fn tia(&self) -> &El {
        &self.tia
    }
    pub fn keys(&self) -> impl Iterator<Item = &Keycap> {
        self.keys.iter().map(|k| &k.0)
    }
    pub fn state(&self) -> IslandState {
        self.state.get()
    }
    pub fn is_hovered(&self) -> bool {
        self.is_hovered.get()
    }
    /// The size the pill is going to: where it ends up, not where an animation has it now.
    pub fn shape(&self) -> Size {
        self.shape.get()
    }
    /// The black shape's size as it is drawn now.
    pub fn drawn(&self) -> Size {
        self.drawn.get()
    }
    /// The surface must be this large for the shape it is going to and its overshoot.
    pub fn surface(&self) -> Size {
        self.surface.get()
    }
    #[cfg(test)]
    pub fn clock(&self) -> String {
        said(&self.clock)
    }
    #[cfg(test)]
    pub fn shows_ask_label(&self) -> bool {
        self.ask.get_visibility() == fuse_ui::Visibility::Visible
    }
    pub fn listen(&self, listener: impl Fn(IslandEvent) + 'static) {
        *self.listener.borrow_mut() = Rc::new(listener);
    }
    /// Where the pointer is, in this view's units, or None when Windows will not say.
    pub fn set_pointer(&self, pointer: impl Fn() -> Option<Point> + 'static) {
        *self.pointer.borrow_mut() = Rc::new(pointer);
    }
    pub fn is_motion_on(&self) -> bool {
        self.is_motion_on.get()
    }
    pub fn set_motion_on(&self, is_on: bool) {
        self.is_motion_on.set(is_on);
    }
    #[cfg(test)]
    pub fn set_driven(&self, is_driven: bool) {
        self.is_driven.set(is_driven);
    }

    fn emit(&self, event: IslandEvent) {
        let listener = self.listener.borrow().clone();
        listener(event);
    }

    /// The keycaps' keys choose now, as they do while the keys that called Fuse are held. Only then are they drawn.
    pub fn set_keys_work(&self, work: bool) {
        self.keys().for_each(|k| k.set_shows_key(work));
    }

    /// The menu's line under its keycaps.
    pub fn note(&self) -> Option<String> {
        self.has_note().then(|| said(&self.note))
    }
    fn has_note(&self) -> bool {
        self.note.get_visibility() == fuse_ui::Visibility::Visible
    }
    /// What a click on the resting island does, as the line under the pointer says it.
    pub fn set_offer(&self, word: &str) {
        change_text(&self.ask, |t| t.text = words::get(word).to_owned());
    }
    pub fn set_note(&self, note: Option<&str>) {
        if note == self.note().as_deref() {
            return;
        }
        change_text(&self.note, |t| t.text = note.unwrap_or_default().to_owned());
        self.note.show(note.is_some());
        if self.state() == IslandState::Menu {
            self.morph(self.menu_shape(), None, None, None, Some(Box::new(Self::lay)), false);
        }
    }

    /// What the keycaps need on this edge, and the line under them when there is one.
    pub fn menu_shape(&self) -> Size {
        let keys: Vec<Size> = self.keys().map(|k| k.el.measure(Size::INFINITE)).collect();
        let note = self.note.measure(Size::INFINITE);
        let under = |room: f64| if self.has_note() { room } else { 0.0 };
        if is_side(self.edge()) {
            let widest = keys.iter().map(|k| k.w).fold(note.w, f64::max);
            let tall = MENU_TIA + keys.iter().map(|k| k.h + 8.0).sum::<f64>();
            Size::new(widest + 2.0 * MENU_END, tall + 2.0 * MENU_END + under(note.h + 6.0))
        } else {
            let wide = (MENU_TIA + keys.iter().map(|k| k.w + 10.0).sum::<f64>()).max(note.w);
            Size::new((wide + 2.0 * MENU_END).min(SURFACE.w - 2.0 * EDGE_END), MENU_HEIGHT + under(NOTE_ROOM))
        }
    }

    // ---- The clock

    #[cfg(test)]
    /// What the clock reads instead of this PC's time.
    pub fn set_time(&self, time: impl Fn() -> SYSTEMTIME + 'static) {
        *self.time.borrow_mut() = Rc::new(time);
        self.tick();
    }
    #[cfg(test)]
    /// Whose way of writing the time the clock uses. None: the one set in Windows, as the taskbar's clock does.
    pub fn set_locale(&self, locale: Option<&'static str>) {
        *self.locale.borrow_mut() = locale;
    }
    /// Shows the time now, and again as the minute turns.
    pub fn tick(&self) {
        let time = self.time.borrow().clone()();
        let shown = short_time(&time, *self.locale.borrow());
        change_text(&self.clock, |t| t.text = shown);
        // A little into the next minute, so a timer that fires early does not show the old one for a minute more.
        let gone = time.wSecond as u64 * 1000 + time.wMilliseconds as u64;
        let wait = ms(60_000u64.saturating_sub(gone) + 30);
        self.next_tick.set(wait);
        *self.tick.borrow_mut() = Some(after(wait, self.with_me(Self::tick)));
        self.lay();
    }
    #[cfg(test)]
    pub fn next_tick(&self) -> Duration {
        self.next_tick.get()
    }
    /// Something to do later, if the island is still there.
    fn with_me(&self, act: impl Fn(&Self) + 'static) -> impl Fn() + 'static {
        let me = self.me.clone();
        move || {
            if let Some(island) = me.upgrade() {
                act(&island);
            }
        }
    }

    // ---- Where it is

    fn notch(&self) -> &Notch {
        self.pill.widget().expect("the pill is a notch")
    }
    /// The edge of the screen it grows out of.
    pub fn edge(&self) -> ScreenEdge {
        self.notch().edge()
    }
    /// On another edge it stands there at rest at once, then drops out of it.
    pub fn set_edge(&self, edge: ScreenEdge) {
        if edge == self.edge() {
            return;
        }
        if let Some(moving) = self.moving.take() {
            self.cut_short(moving);
        }
        self.notch().set_edge(&self.pill, edge);
        let is_side = is_side(edge);
        turn_stack(&self.idle_line, !is_side, if is_side { 3.0 } else { 8.0 });
        turn_stack(&self.menu, !is_side, if is_side { 8.0 } else { 10.0 });
        self.idle.set_height((!is_side).then_some(IDLE.h));
        self.menu.set_height((!is_side).then_some(MENU_HEIGHT));
        for line in [&self.ask, &self.clock] {
            change_text(line, |t| {
                t.font.size = if is_side { 12.0 } else { 13.0 };
                t.line_height = is_side.then_some(14.0);
                // "8:09 PM" and "Ask Fuse" stand as two short lines.
                t.wrap = is_side;
                t.align = if is_side { Align::Center } else { Align::Left };
            });
            line.set_max(Size::new(if is_side { 38.0 } else { f64::INFINITY }, f64::INFINITY));
        }
        change_text(&self.note, |t| t.wrap = is_side);
        self.note.set_max(Size::new(if is_side { 130.0 } else { f64::INFINITY }, f64::INFINITY));
        let shape = if self.state() == IslandState::Menu { self.menu_shape() } else { idle_for(edge) };
        self.shape.set(shape);
        self.set_room(shape);
        self.draw(shape);
        if self.is_motion_on() {
            self.appear();
        }
    }

    /// Where along the surface the island is held; its middle until said otherwise. Shapes are centred on it as far as the surface goes.
    pub fn set_anchor(&self, anchor: f64) {
        if self.anchor.replace(Some(anchor)) != Some(anchor) {
            self.draw(self.drawn());
        }
    }

    /// A shape the pill takes, where it sits in this view.
    fn place_of(&self, shape: Size) -> Rect {
        let (edge, room) = (self.edge(), self.surface());
        let along = if is_side(edge) { room.h } else { room.w };
        let tail = if self.state() == IslandState::Panel { self.tail.get() } else { 0.0 };
        let start = start_along(turn(edge, shape).w, self.anchor.get().unwrap_or(along / 2.0), along, EDGE_END, tail);
        let at = match edge {
            ScreenEdge::Top => pt(start, 0.0),
            ScreenEdge::Bottom => pt(start, room.h - shape.h),
            ScreenEdge::Left => pt(0.0, start),
            ScreenEdge::Right => pt(room.w - shape.w, start),
        };
        Rect::at(at, shape)
    }

    /// The black shape at this size, at its place along the edge.
    fn draw(&self, shape: Size) {
        self.drawn.set(shape);
        self.pill.set_width(Some(shape.w));
        self.pill.set_height(Some(shape.h));
        self.pill.set_at(self.place_of(shape).origin());
        self.lay();
    }

    /// Every state's content keeps its own size and stays centred on the shape, so nothing reflows while the shape changes; the pill's edge
    /// simply uncovers it.
    fn lay(&self) {
        let shape = self.drawn();
        for content in [&self.idle, &self.menu, &self.note] {
            let own = content.measure(Size::INFINITE);
            content.set_at(pt((shape.w - own.w) / 2.0, (shape.h - own.h) / 2.0));
        }
        // With a note the keycaps keep their row at the top and the line sits under them.
        if self.has_note() {
            let (menu, is_side) = (self.menu.desired(), is_side(self.edge()));
            let (menu_top, note_top) =
                if is_side { (MENU_END, MENU_END + menu.h + 6.0) } else { ((MENU_HEIGHT - menu.h) / 2.0, MENU_HEIGHT - 6.0) };
            self.menu.set_at(pt(self.menu.get_at().x, menu_top));
            self.note.set_at(pt(self.note.get_at().x, note_top));
        }
    }

    /// Tia, sized for the slot she sits in. She is one view, so she moves between slots.
    fn seat(&self, slot: &El, size: f64) {
        let parent = self.tia.parent();
        if parent.as_ref() != Some(slot) {
            if let Some(old) = parent {
                old.remove(&self.tia);
            }
            slot.add(self.tia.clone());
        }
        let scale = size / tia::BODY.w;
        self.tia.set_transform(Matrix::scale(scale, scale));
        self.tia.set_at(pt(-tia::ROOM.left * scale, -tia::ROOM.top * scale));
    }
    fn slot(&self) -> (&El, f64) {
        match self.state() {
            IslandState::Idle => (&self.idle_tia, IDLE_TIA),
            IslandState::Menu => (&self.menu_tia, MENU_TIA),
            IslandState::Panel => (&self.panel_tia, PANEL_TIA),
        }
    }
    /// Where Tia's feet are, from the surface's top left corner: where a cord out of her starts.
    pub fn tia_feet(&self) -> Point {
        if let Some(host) = self.root.host() {
            host.lay_out();
        }
        let (slot, size) = self.slot();
        if slot.size().w > 0.0 {
            return slot.to_window().apply(pt(size / 2.0, size * 0.92));
        }
        let rest = self.place_of(idle_for(self.edge()));
        pt(rest.center().x, rest.bottom())
    }

    // ---- What it shows

    /// What the island shows now: its resting line, the menu, or Tia beside a panel. It leaves first when the shape changes.
    pub fn content(&self) -> &El {
        match self.state() {
            IslandState::Idle => &self.idle,
            IslandState::Menu => &self.menu,
            IslandState::Panel => &self.panel_tia,
        }
    }

    /// Takes the shape of the panel lying over it. A panel that grows or shrinks calls this again.
    /// `moment`: a new panel and what it is, for its sound; None when the same panel only changes size, which is silent.
    /// `tail`: how much hangs below the shape on a side edge, drawn by the panel itself.
    pub fn hold(&self, shape: Size, moment: Option<UiMoment>, tail: f64) {
        let is_tail_new = self.tail.replace(tail) != tail;
        let is_opening = self.state() != IslandState::Panel;
        if !is_opening && shape == self.shape() {
            if is_tail_new {
                self.draw(self.drawn());
            }
            return;
        }
        let leaving = is_opening.then(|| self.content().clone());
        if is_opening {
            self.state.set(IslandState::Panel);
            self.is_hovered.set(false);
        }
        let moment = moment.unwrap_or(if is_opening { UiMoment::PanelOpened } else { UiMoment::PanelResized });
        // A panel growing or shrinking keeps Tia where she is; only a new one hides her while the shape moves.
        let arriving = is_opening.then(|| self.panel_tia.clone());
        let switch = move |island: &Self| {
            if is_opening {
                [&island.ask, &island.idle, &island.menu].iter().for_each(|e| e.show(false));
                island.seat(&island.panel_tia, PANEL_TIA);
                island.panel_tia.show(true);
            }
            // One line high, she sits in its middle; on a taller one she stays at the top beside its first line.
            let top = if shape.h <= 60.0 { (shape.h - PANEL_TIA) / 2.0 } else { PANEL_TIA_TOP };
            island.panel_tia.set_at(pt(12.0, top));
        };
        self.morph(shape, Some(moment), leaving, arriving, Some(Box::new(switch)), false);
    }

    /// The resting line or the menu. `is_quiet`: the move makes no sound of its own, as when held keys open the menu.
    pub fn show(&self, state: IslandState, is_quiet: bool) {
        if state == self.state() || state == IslandState::Panel {
            return;
        }
        let leaving = self.content().clone();
        self.state.set(state);
        self.is_hovered.set(false);
        let is_menu = state == IslandState::Menu;
        let shape = if is_menu { self.menu_shape() } else { idle_for(self.edge()) };
        let moment = if is_menu { UiMoment::MenuOpened } else { UiMoment::IslandClosed };
        let switch = move |island: &Self| {
            island.ask.show(false);
            island.panel_tia.show(false);
            island.idle.show(!is_menu);
            island.menu.show(is_menu);
            let (slot, size) = island.slot();
            island.seat(slot, size);
            island.lay();
        };
        let arriving = self.content().clone();
        self.morph(shape, (!is_quiet).then_some(moment), Some(leaving), Some(arriving), Some(Box::new(switch)), false);
    }

    /// Drops out of the edge from nothing: as Fuse starts, and when the island comes back after hiding.
    pub fn appear(&self) {
        let (to, arriving, edge) = (self.shape(), self.content().clone(), self.edge());
        self.draw(turn(edge, Size::new(turn(edge, to).w * 0.55, 0.0)));
        arriving.set_opacity(0.0);
        self.morph(to, None, None, Some(arriving), None, true);
    }

    // ---- The mouse

    fn heard(&self, event: &Event) -> bool {
        match event {
            // Pressed and moved, the resting island is dragged; pressed and let go, it is clicked.
            Event::Down { button: Button::Left, .. } if self.state() == IslandState::Idle => {
                self.is_held.set(true);
                self.pill.capture();
                self.emit(IslandEvent::Grabbed);
                true
            }
            Event::Move { .. } if self.is_held.get() => {
                self.emit(IslandEvent::DragMoved);
                true
            }
            Event::Up { button: Button::Left, .. } if self.is_held.get() => {
                let was_dragged = self.is_dragged.get();
                self.let_go();
                self.pill.release_capture();
                if !was_dragged {
                    self.click();
                }
                true
            }
            // Taken away, as by Alt+Tab or a UAC prompt: it stays where it was dragged to.
            Event::CaptureLost => {
                self.let_go();
                false
            }
            // Every move, not only entering: a pointer that comes in over a shoulder, as one sliding along the top of the screen does, is
            // already inside when it reaches the body.
            Event::Enter | Event::Leave | Event::Move { .. } => {
                self.sense();
                false
            }
            _ => false,
        }
    }
    fn let_go(&self) {
        if self.is_held.replace(false) {
            self.emit(IslandEvent::Dropped);
        }
    }
    /// Only the resting pill answers a click.
    pub fn click(&self) {
        if self.state() == IslandState::Idle {
            self.emit(IslandEvent::Clicked);
        }
    }

    pub fn is_dragged(&self) -> bool {
        self.is_dragged.get()
    }
    /// Being dragged, it neither peeks nor closes.
    pub fn set_dragged(&self, is_dragged: bool) {
        self.is_dragged.set(is_dragged);
        if is_dragged {
            self.watch(None);
            self.hover(false);
        }
    }

    /// How often the pointer is being looked for now; None when it is not.
    pub fn watching(&self) -> Option<Duration> {
        self.watch.borrow().as_ref().map(|w| w.0)
    }
    fn watch(&self, pace: Option<Duration>) {
        if self.watching() != pace {
            *self.watch.borrow_mut() = pace.map(|p| (p, every(p, self.with_me(Self::sense))));
        }
    }

    /// The pill grows and shrinks under the pointer, so its own enter and leave cannot decide the peek: it opens only over the resting pill,
    /// closes only once the pointer has been clear of the peek shape for a moment, and nothing is decided while the shape is still moving.
    pub fn sense(&self) {
        if self.state() != IslandState::Idle || self.is_dragged() {
            return self.watch(None);
        }
        let time = now();
        if time < self.morph_ends.get() {
            return self.watch(Some(CLOSELY));
        }
        let (at, edge) = (self.pointer.borrow().clone()(), self.edge());
        if !self.is_hovered() {
            self.out_since.set(None);
            if at.is_none_or(|p| !is_over(self.place_of(idle_for(edge)), p, edge)) {
                return self.watch(None);
            }
            self.hover(true);
            return self.watch(Some(CLOSELY));
        }
        let peek = self.place_of(hover_for(edge));
        if let Some(p) = at.filter(|p| peek.grow(LEAVE_MARGIN).contains(*p)) {
            self.out_since.set(None);
            return self.watch(Some(if is_over(peek, p, edge) { RESTING } else { CLOSELY }));
        }
        self.watch(Some(CLOSELY));
        let since = self.out_since.get().unwrap_or(time);
        self.out_since.set(Some(since));
        if time - since >= LEAVE_AFTER {
            self.out_since.set(None);
            self.hover(false);
        }
    }

    pub fn hover(&self, is_on: bool) {
        if self.state() != IslandState::Idle || is_on == self.is_hovered() || is_on && self.is_dragged() {
            return;
        }
        self.is_hovered.set(is_on);
        let edge = self.edge();
        let (shape, moment) = if is_on { (hover_for(edge), UiMoment::IslandHovered) } else { (idle_for(edge), UiMoment::IslandLeft) };
        let switch = move |island: &Self| {
            island.ask.show(is_on);
            island.lay();
        };
        let idle = Some(self.idle.clone());
        self.morph(shape, Some(moment), idle.clone(), idle, Some(Box::new(switch)), false);
    }

    // ---- Moving

    #[cfg(test)]
    /// The move under way, if the shape is moving: for what lies over the island, which comes in when its content may.
    pub fn plan(&self) -> Option<IslandMove> {
        self.moving.borrow().as_ref().map(|m| m.plan)
    }
    /// How long until new content may come in: zero when nothing is moving.
    pub fn content_delay(&self) -> Duration {
        let moving = self.moving.borrow();
        moving.as_ref().map_or(Duration::ZERO, |m| m.plan.content_in().saturating_sub(now() - m.started))
    }

    /// Changes shape: the old content blurs out, the shape moves, then the new content blurs in. The same content may leave and come back,
    /// as the resting line does when it widens.
    fn morph(
        &self,
        to: Size,
        moment: Option<UiMoment>,
        mut leaving: Option<El>,
        mut arriving: Option<El>,
        switch: Option<Switch>,
        is_appearing: bool,
    ) {
        let mut left = leaving.as_ref().map_or(0.0, El::get_opacity);
        let mut came = 0.0;
        // A move under way finishes its swap first. What it was bringing in shows as much as it did, never more: cut short before it came,
        // it must not flash.
        if let Some(before) = self.moving.take() {
            let coming = before.arriving.clone();
            let seen = coming.as_ref().filter(|_| before.is_switched).map_or(0.0, El::get_opacity);
            // Only the shape changes, as for a line under the menu: what was coming still comes. Otherwise it is what leaves now.
            if leaving.is_none() && arriving.is_none() {
                (arriving, came) = (coming, seen);
            } else if coming.is_some() {
                (leaving, left) = (coming, seen);
            }
            self.cut_short(before);
        }
        let from = self.drawn();
        let edge = self.edge();
        self.shape.set(to);
        // The move is the same on every edge, told along it and away from it.
        let has_old = left > 0.0 && leaving.as_ref().is_some_and(|e| e.get_visibility() == fuse_ui::Visibility::Visible);
        let plan = IslandMove { from: turn(edge, from), to: turn(edge, to), has_old, is_appearing };
        let is_moving = self.is_motion_on();
        self.resize(from.max(to), to, if is_moving { plan.end() } else { Duration::ZERO });
        if !is_moving {
            if let Some(switch) = switch {
                switch(self);
            }
            leaving.iter().chain(&arriving).for_each(|content| look(content, 1.0, 0.0));
            self.draw(to);
            if let Some(moment) = moment {
                self.emit(IslandEvent::Moved(moment));
            }
            return;
        }
        if let Some(new) = arriving.as_ref().filter(|a| leaving.as_ref() != Some(a)) {
            new.set_opacity(came);
        }
        self.morph_ends.set(now() + plan.end());
        *self.moving.borrow_mut() = Some(Moving {
            plan,
            leaving,
            arriving,
            switch,
            moment,
            is_switched: false,
            has_landed: came > 0.0,
            left,
            came,
            started: now(),
        });
        self.pose(Duration::ZERO);
        if self.is_driven.get() {
            let me = self.me.clone();
            let frames = each_frame(move |t| {
                me.upgrade().is_some_and(|island| {
                    island.pose(t);
                    island.moving.borrow().is_some()
                })
            });
            *self.frames.borrow_mut() = Some(frames);
        }
    }

    /// Puts everything where the move has it at this moment.
    pub fn pose(&self, t: Duration) {
        let Some(mut moving) = self.moving.take() else { return };
        self.step(&mut moving, t);
        if t < moving.plan.end() {
            *self.moving.borrow_mut() = Some(moving);
            return;
        }
        *self.frames.borrow_mut() = None;
        self.draw(turn(self.edge(), moving.plan.to));
        if let Some(content) = &moving.arriving {
            look(content, 1.0, 0.0);
        }
    }
    fn step(&self, moving: &mut Moving, t: Duration) {
        let plan = moving.plan;
        self.draw(turn(self.edge(), plan.shape_at(t)));
        if t >= plan.strike()
            && let Some(moment) = moving.moment.take()
        {
            self.emit(IslandEvent::Moved(moment));
        }
        if !moving.is_switched {
            let old = plan.old_at(t);
            if let Some(content) = &moving.leaving {
                look(content, old.opacity * moving.left, old.blur);
            }
            if t < plan.shape_start() {
                return;
            }
            moving.is_switched = true;
            if let Some(content) = moving.leaving.as_ref().filter(|l| moving.arriving.as_ref() != Some(l)) {
                content.show(false);
            }
            if let Some(switch) = moving.switch.take() {
                switch(self);
            }
        }
        if let Some(content) = &moving.arriving {
            let new = plan.new_at(t);
            look(content, moving.came + (1.0 - moving.came) * new.opacity, (1.0 - moving.came) * new.blur);
            if !moving.has_landed && t >= plan.content_in() {
                moving.has_landed = true;
                self.do_hop();
            }
        }
    }
    /// Another move takes over: the swap is done now, and the shape stays where it got to.
    fn cut_short(&self, mut moving: Moving) {
        *self.frames.borrow_mut() = None;
        if let Some(switch) = moving.switch.take() {
            switch(self);
        }
        if let Some(moment) = moving.moment.take() {
            self.emit(IslandEvent::Moved(moment));
        }
        self.lay();
    }

    /// Large enough for the move at once, then just large enough for where it ended.
    fn resize(&self, during: Size, after_it: Size, time: Duration) {
        *self.settle.borrow_mut() = None;
        self.set_room(if time.is_zero() { after_it } else { during });
        if !time.is_zero() {
            *self.settle.borrow_mut() = Some(after(time, self.with_me(move |island| island.set_room(after_it))));
        }
    }
    /// The surface for this shape: room past it for the overshoot, and along a side edge for its shoulders too.
    fn set_room(&self, shape: Size) {
        let room = if is_side(self.edge()) {
            Size::new((shape.w * 1.06 + 14.0).max(SURFACE.h), (shape.h * 1.06 + 2.0 * (EDGE_END + self.tail.get())).max(SIDE_SURFACE))
        } else {
            Size::new(SURFACE.w, (shape.h * 1.06 + 14.0).max(SURFACE.h))
        };
        let old = self.surface();
        if (room.w - old.w).abs() < 0.5 && (room.h - old.h).abs() < 0.5 {
            return;
        }
        self.surface.set(room);
        self.draw(self.drawn());
        self.emit(IslandEvent::RoomChanged);
    }

    /// Tia squashes, hops and lands with the new shape.
    fn do_hop(&self) {
        let (slot, size) = self.slot();
        let slot = slot.clone();
        let feet = pt(size / 2.0, size);
        *self.hop.borrow_mut() = Some(fuse_ui::animate(ms(560), move |t| {
            let wide =
                between(&[(1.0, 0.0, None), (1.1, 0.22, Some(IN)), (0.93, 0.55, Some(HIT)), (1.04, 0.8, Some(REST)), (1.0, 1.0, None)], t);
            let tall =
                between(&[(1.0, 0.0, None), (0.84, 0.22, Some(IN)), (1.1, 0.55, Some(HIT)), (0.96, 0.8, Some(REST)), (1.0, 1.0, None)], t);
            let lift =
                between(&[(0.0, 0.0, None), (2.0, 0.22, Some(IN)), (-6.0, 0.55, Some(HIT)), (0.0, 0.8, Some(REST)), (0.0, 1.0, None)], t);
            slot.set_transform(if t < 1.0 { Matrix::scale_at(wide, tall, feet).then(Matrix::shift(0.0, lift)) } else { Matrix::IDENTITY });
        }));
    }
}

/// The time without seconds, as Windows' own clock writes it.
fn short_time(time: &SYSTEMTIME, locale: Option<&str>) -> String {
    let name = locale.map(HSTRING::from);
    let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let (mut pattern, mut shown) = ([0u16; 80], [0u16; 80]);
    // SAFETY: both write no further than the buffers given, and end what they write with a zero.
    unsafe {
        GetLocaleInfoEx(name, LOCALE_SSHORTTIME, Some(&mut pattern));
        GetTimeFormatEx(name, TIME_FORMAT_FLAGS(0), Some(time), PCWSTR(pattern.as_ptr()), Some(&mut shown));
    }
    let end = shown.iter().position(|c| *c == 0).unwrap_or(0);
    String::from_utf16_lossy(&shown[..end])
}

#[cfg(test)]
mod tests;
