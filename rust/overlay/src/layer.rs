//! Everything drawn straight on the screen: the cursor's glow, the trail, marks, and the island Tia lives in.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use fuse_contracts::{MascotMood, MenuChoice, Outcome, PixelPoint, PixelRect, ScreenEdge};
use fuse_ui::{El, Image, Size, Timer, each_frame, every, now, pt};

use crate::drawing::marks::{CanvasMark, CanvasView, GLOW, glow};
use crate::drawing::tia::{PointDirection, Tia, tia};
use crate::island::moves::{HIT, IN, REST};
use crate::island::notch::is_side;
use crate::island::view::{EDGE_END, IslandEvent, IslandState, IslandView, idle_for, start_along};
use crate::placement::{self, MonitorArea, fit, monitor_at, overlap, px};
use crate::sounds::UiMoment;
use crate::stage::{Layer, Stage, StageEvent, Surface, Watch};

/// The brush's way out to the target and the stroke over it, half each.
pub const PAINT_TIME: Duration = Duration::from_millis(1300);
const EDGES: [ScreenEdge; 4] = [ScreenEdge::Top, ScreenEdge::Bottom, ScreenEdge::Left, ScreenEdge::Right];

#[derive(Clone, Debug, PartialEq)]
pub enum LayerEvent {
    TiaClicked,
    /// The island is somewhere else.
    TiaMoved,
    /// A keycap of the island's menu was pressed.
    Chosen(MenuChoice),
    /// Something happened that may have a sound.
    Moment(UiMoment),
    /// The user let the island go somewhere else: its edge, and how far along it, 0 to 1.
    IslandDropped(ScreenEdge, f64),
    /// Something worth a line in the log. Said once per spell, never per frame.
    Noted(String),
}

/// The brush on its way or painting.
struct Painting {
    id: u64,
    target: PixelRect,
    monitor: MonitorArea,
    started: Duration,
    done: Box<dyn FnOnce()>,
}

/// The island sliding along its edge, in screen pixels.
#[derive(Clone, Copy)]
struct Slide {
    from: i32,
    to: i32,
    time: Duration,
    started: Duration,
}

/// A monitor's drawing and the window it is in.
type Sheet = (Rc<CanvasView>, Rc<dyn Surface>);

pub struct ScreenLayer {
    me: Weak<Self>,
    stage: Rc<dyn Stage>,
    tia: El,
    island: Rc<IslandView>,
    canvases: RefCell<Vec<Sheet>>,
    tia_surface: Rc<dyn Surface>,
    glow_surface: Rc<dyn Surface>,
    listener: RefCell<Rc<dyn Fn(LayerEvent)>>,

    marks: RefCell<Vec<CanvasMark>>,
    trail: RefCell<Option<Rc<CanvasView>>>,
    trail_bounds: Cell<Option<PixelRect>>,
    last_loop: Cell<Option<PixelRect>>,

    is_pointing: Cell<bool>,
    paint: RefCell<Option<Painting>>,
    /// What the brush is about, kept until pointing ends.
    painted: Cell<Option<(PixelRect, MonitorArea)>>,
    next_paint: Cell<u64>,
    /// A guide step's target, which the island keeps off while it is painted.
    clear: Cell<Option<PixelRect>>,

    mood: Cell<MascotMood>,
    at: Cell<Option<PixelPoint>>,
    along: Cell<f64>,
    slide: Cell<Option<Slide>>,
    /// Where the pointer took hold of the island, and the island's middle then.
    grab: Cell<Option<(PixelPoint, PixelPoint)>>,
    is_glowing: Cell<bool>,
    has_panel: Cell<bool>,
    is_away: Cell<bool>,
    is_tia_shown: Cell<bool>,
    is_cursor_lost: Cell<bool>,
    is_ticking: Cell<bool>,
    frames: RefCell<Option<Timer>>,
    _follow: Timer,
    _events: RefCell<Option<Watch>>,
}

/// Where the resting island's top left corner goes on this monitor: flush with its edge, this far along it. A taskbar on that edge keeps
/// the screen's edge for itself, so there the island hangs from the taskbar's inner edge instead, and never covers its buttons.
pub fn island_spot(m: &MonitorArea, edge: ScreenEdge, at: f64) -> PixelPoint {
    let size = idle_for(edge);
    let (width, height, end) = (px(size.w, m), px(size.h, m), px(EDGE_END, m));
    let (bounds, work) = (m.bounds, m.work);
    let along = |from: i32, room: i32| from + fit((room as f64 * at) as i32, end, room - end);
    match edge {
        ScreenEdge::Top => PixelPoint::new(along(bounds.x, bounds.width - width), work.y),
        ScreenEdge::Bottom => PixelPoint::new(along(bounds.x, bounds.width - width), work.bottom() - height),
        ScreenEdge::Left => PixelPoint::new(work.x, along(work.y, work.height - height)),
        ScreenEdge::Right => PixelPoint::new(work.right() - width, along(work.y, work.height - height)),
    }
}

/// The edge and the place along it nearest to a point: where an island dragged there goes. The edge it is on now is left only for one that
/// is clearly nearer, so it does not flicker between two in a corner, and the middle of an edge holds it a little.
pub fn nearest(point: PixelPoint, m: &MonitorArea, current: ScreenEdge) -> (ScreenEdge, f64) {
    let (bounds, work) = (m.bounds, m.work);
    let away = |edge: &ScreenEdge| {
        let hold = if *edge == current { px(24.0, m) } else { 0 };
        let off = match edge {
            ScreenEdge::Top => point.y - work.y,
            ScreenEdge::Bottom => work.bottom() - point.y,
            ScreenEdge::Left => point.x - work.x,
            ScreenEdge::Right => work.right() - point.x,
        };
        off - hold
    };
    let edge = EDGES.into_iter().min_by_key(away).unwrap_or_default();
    let size = idle_for(edge);
    let (from, length, room, held) =
        if is_side(edge) { (work.y, px(size.h, m), work.height, point.y) } else { (bounds.x, px(size.w, m), bounds.width, point.x) };
    let free = room - length;
    let at = if free <= 0 { 0.5 } else { ((held - length / 2 - from) as f64 / free as f64).clamp(0.0, 1.0) };
    (edge, if (at - 0.5).abs() * (free as f64) < px(14.0, m) as f64 { 0.5 } else { at })
}

/// Where along its edge the island goes, as a shift from home in screen pixels: 0 unless a step's target, with 12 px to spare, meets it.
/// Then the nearer side that leaves the whole island on the screen; 0 when neither does.
pub fn aside(island: PixelRect, target: PixelRect, m: &MonitorArea, edge: ScreenEdge) -> i32 {
    if is_side(edge) {
        // The same thing seen sideways.
        let turned = |r: PixelRect| PixelRect::new(r.y, r.x, r.height, r.width);
        let area = turned(m.work);
        return aside(turned(island), turned(target), &MonitorArea { bounds: area, work: area, scale: m.scale }, ScreenEdge::Top);
    }
    let spare = px(12.0, m);
    let near = PixelRect::new(target.x - spare, target.y - spare, target.width + 2 * spare, target.height + 2 * spare);
    if !overlap(island, near) {
        return 0;
    }
    // Its shoulders flare past its sides, and stay on the screen.
    let end = px(EDGE_END, m);
    let fits = |by: &i32| island.x + by >= m.bounds.x + end && island.right() + by <= m.bounds.right() - end;
    [near.x - island.right(), near.right() - island.x].into_iter().filter(fits).min_by_key(|by| by.abs()).unwrap_or(0)
}

/// How far along a slide is, 0 to 1, at a point of its time: a small pull back (to -4% by a fifth of the time), a strong move past the end
/// (103.5% by 62%), and a relaxed settle.
pub fn along(time: f64) -> f64 {
    match time.clamp(0.0, 1.0) {
        t if t < 0.2 => -0.04 * IN.at(t / 0.2),
        t if t < 0.62 => -0.04 + 1.075 * HIT.at((t - 0.2) / 0.42),
        t => 1.035 - 0.035 * REST.at((t - 0.62) / 0.38),
    }
}

impl ScreenLayer {
    pub fn new(stage: Rc<dyn Stage>) -> Outcome<Rc<Self>> {
        let tia = tia().id("Tia");
        let island = IslandView::new(tia.clone());
        let tia_surface = stage.create(island.root().clone(), Layer::Tia)?;
        let glow_surface = stage.create(glow(), Layer::Glow)?;
        let layer = Rc::new_cyclic(|me: &Weak<Self>| {
            let follower = me.clone();
            Self {
                me: me.clone(),
                stage: stage.clone(),
                tia,
                island,
                canvases: RefCell::default(),
                tia_surface,
                glow_surface,
                listener: RefCell::new(Rc::new(|_| ())),
                marks: RefCell::default(),
                trail: RefCell::default(),
                trail_bounds: Cell::default(),
                last_loop: Cell::default(),
                is_pointing: Cell::default(),
                paint: RefCell::default(),
                painted: Cell::default(),
                next_paint: Cell::default(),
                clear: Cell::default(),
                mood: Cell::new(MascotMood::Hidden),
                at: Cell::default(),
                along: Cell::new(0.5),
                slide: Cell::default(),
                grab: Cell::default(),
                is_glowing: Cell::default(),
                has_panel: Cell::default(),
                is_away: Cell::default(),
                is_tia_shown: Cell::default(),
                is_cursor_lost: Cell::default(),
                is_ticking: Cell::default(),
                frames: RefCell::default(),
                // The island lives on the screen the pointer is on, while nothing is open on it.
                _follow: every(Duration::from_secs(1), move || {
                    if let Some(layer) = follower.upgrade() {
                        layer.follow_pointer();
                    }
                }),
                _events: RefCell::default(),
            }
        });
        layer.use_motion();
        let me = layer.me.clone();
        layer.island.listen(move |event| {
            if let Some(layer) = me.upgrade() {
                layer.heard(event);
            }
        });
        let me = layer.me.clone();
        layer.island.set_pointer(move || {
            let layer = me.upgrade()?;
            let (cursor, surface, scale) = (layer.stage.cursor()?, layer.tia_surface.bounds(), layer.monitor().scale);
            Some(pt((cursor.x - surface.x) as f64 / scale, (cursor.y - surface.y) as f64 / scale))
        });
        let me = layer.me.clone();
        let events = stage.on_event(Rc::new(move |event| {
            let Some(layer) = me.upgrade() else { return };
            match event {
                StageEvent::DisplayChanged => layer.display_changed(),
                StageEvent::SettingsChanged => {
                    layer.use_motion();
                    layer.island.tick();
                }
                StageEvent::Noted(line) => layer.emit(LayerEvent::Noted(line.clone())),
            }
        }));
        *layer._events.borrow_mut() = Some(events);
        Ok(layer)
    }

    pub fn listen(&self, listener: impl Fn(LayerEvent) + 'static) {
        *self.listener.borrow_mut() = Rc::new(listener);
    }
    fn emit(&self, event: LayerEvent) {
        let listener = self.listener.borrow().clone();
        listener(event);
    }
    fn heard(&self, event: IslandEvent) {
        match event {
            IslandEvent::Clicked => self.emit(LayerEvent::TiaClicked),
            IslandEvent::Chosen(choice) => self.emit(LayerEvent::Chosen(choice)),
            IslandEvent::Moved(moment) => self.emit(LayerEvent::Moment(moment)),
            IslandEvent::Grabbed => self.grab.set(self.stage.cursor().map(|at| (at, self.tia_body().center()))),
            IslandEvent::DragMoved => self.drag(),
            IslandEvent::Dropped => self.drop_island(),
            IslandEvent::RoomChanged => {
                let Some(at) = self.at.get() else { return };
                self.place_island(at);
                // A step's line can make the island wider over its target: it steps further aside.
                if self.clear.get().is_some() {
                    self.step_aside();
                }
            }
        }
    }

    pub fn island(&self) -> &Rc<IslandView> {
        &self.island
    }
    pub fn tia(&self) -> &Tia {
        self.tia.widget().expect("made as Tia")
    }
    pub fn is_pointing(&self) -> bool {
        self.is_pointing.get()
    }
    pub fn is_glowing(&self) -> bool {
        self.is_glowing.get()
    }
    /// Hidden because a fullscreen app is in front.
    pub fn is_away(&self) -> bool {
        self.is_away.get()
    }
    pub fn marks(&self) -> Vec<CanvasMark> {
        self.marks.borrow().clone()
    }
    pub fn canvases(&self) -> Vec<Rc<CanvasView>> {
        self.canvases.borrow().iter().map(|c| c.0.clone()).collect()
    }
    pub fn has_panel(&self) -> bool {
        self.has_panel.get()
    }
    /// Keeps Tia where she is while a panel hangs on her, and visible even when the app hid her.
    pub fn set_has_panel(&self, has_panel: bool) {
        if self.has_panel.replace(has_panel) != has_panel {
            self.show_tia();
        }
    }
    pub fn monitor(&self) -> MonitorArea {
        monitor_at(&self.stage.monitors(), self.at.get().unwrap_or_else(|| self.pointer()))
    }

    /// The cursor, or Tia when Windows will not give it (lock screen, a UAC prompt): nothing is placed by a cursor read that failed.
    fn pointer(&self) -> PixelPoint {
        if let Some(cursor) = self.stage.cursor() {
            self.is_cursor_lost.set(false);
            return cursor;
        }
        if !self.is_cursor_lost.replace(true) {
            let line = "Windows did not give the cursor position (lock screen, UAC prompt or another desktop); panels are placed beside Tia until it does.";
            self.emit(LayerEvent::Noted(line.into()));
        }
        self.at.get().unwrap_or_else(|| placement::primary(&self.stage.monitors()).work.center())
    }

    // ---- Where the island is

    /// The island at rest, in screen pixels: what panels hang below and what is kept clear of.
    pub fn tia_body(&self) -> PixelRect {
        let at = self.placed();
        self.body(at, &self.monitor())
    }
    fn body(&self, at: PixelPoint, m: &MonitorArea) -> PixelRect {
        let size = idle_for(self.island.edge());
        PixelRect::new(at.x, at.y, px(size.w, m), px(size.h, m))
    }
    /// How far along its edge the island sits, 0 to 1. The edge itself is the island's own.
    pub fn island_at(&self) -> f64 {
        self.along.get()
    }
    /// Puts the island on this edge, this far along it, on whichever screen it is on.
    pub fn settle(&self, edge: ScreenEdge, at: f64) {
        let at = if at.is_nan() { 0.5 } else { at.clamp(0.0, 1.0) };
        if self.island.is_dragged() || (edge, at) == (self.island.edge(), self.along.get()) {
            return;
        }
        self.along.set(at);
        self.slide.set(None);
        self.island.set_edge(edge);
        if self.at.get().is_some() {
            self.place_island(self.spot(&self.monitor()));
        }
    }
    fn spot(&self, m: &MonitorArea) -> PixelPoint {
        island_spot(m, self.island.edge(), self.along.get())
    }

    fn drag(&self) {
        let (Some((taken_at, middle)), Some(cursor)) = (self.grab.get(), self.stage.cursor()) else { return };
        let (dx, dy) = (cursor.x - taken_at.x, cursor.y - taken_at.y);
        if !self.island.is_dragged() {
            // A click with an unsteady hand is still a click.
            if dx.abs().max(dy.abs()) < px(5.0, &self.monitor()) {
                return;
            }
            self.slide.set(None);
            self.island.set_dragged(true);
        }
        let monitor = monitor_at(&self.stage.monitors(), cursor);
        let before = self.island.edge();
        // It keeps the place under the pointer it was taken by; on another edge it is held by its middle.
        let held = if is_side(before) { PixelPoint::new(cursor.x, middle.y + dy) } else { PixelPoint::new(middle.x + dx, cursor.y) };
        let (mut edge, mut at) = nearest(held, &monitor, before);
        if edge != before {
            (edge, at) = nearest(cursor, &monitor, before);
            self.grab.set(Some((cursor, cursor)));
        }
        self.along.set(at);
        self.island.set_edge(edge);
        self.place_island(self.spot(&monitor));
    }
    fn drop_island(&self) {
        self.grab.set(None);
        if self.island.is_dragged() {
            self.island.set_dragged(false);
            self.emit(LayerEvent::IslandDropped(self.island.edge(), self.along.get()));
        }
    }

    /// To the screen of the window the user is working in, or of the pointer when there is none, unless something is open on this one or
    /// the user called Fuse here: from the moment the keys go down until what they asked for is done or let go.
    pub fn follow_pointer(&self) {
        let is_called = matches!(self.mood.get(), MascotMood::Listening | MascotMood::Thinking);
        if !self.is_busy()
            && !is_called
            && let Some(working) = self.stage.working_window().or_else(|| self.stage.cursor())
        {
            self.follow_monitor(working);
        }
        let Some(at) = self.at.get() else { return };
        // A game, a video or a slideshow filling the screen hides the resting island; calling Fuse brings it back.
        let is_away = !self.is_busy() && self.stage.is_fullscreen_in_front(&self.monitor());
        if self.is_away.replace(is_away) == is_away {
            return;
        }
        if is_away {
            self.tia_surface.hide();
            self.is_tia_shown.set(false);
        } else {
            self.place_island(at);
        }
    }
    fn is_busy(&self) -> bool {
        self.is_glowing() || self.has_panel() || self.painted.get().is_some() || self.island.is_dragged()
    }
    fn follow_monitor(&self, to: PixelPoint) {
        let monitor = monitor_at(&self.stage.monitors(), to);
        if self.slide.get().is_some() {
            // Sliding home after a guide step: let it get there. Called away to another screen, the slide's places mean nothing any more.
            if monitor == self.monitor() {
                return;
            }
            self.slide.set(None);
        }
        let spot = self.spot(&monitor);
        if self.at.get() != Some(spot) {
            self.place_island(spot);
        }
    }

    // ---- The cursor's glow and the trail

    pub fn set_glow(&self, is_on: bool) {
        if self.is_glowing.replace(is_on) == is_on {
            return;
        }
        if !is_on {
            self.glow_surface.hide();
            if !self.has_panel() {
                self.island.show(IslandState::Idle, false);
            }
            return;
        }
        self.end_pointing();
        if self.is_away()
            && let Some(at) = self.at.get()
        {
            self.place_island(at);
        }
        // Called on another screen: she comes to it, and shows what can be done.
        if let Some(cursor) = self.stage.cursor() {
            self.follow_monitor(cursor);
        }
        // Over an open panel the island keeps that panel's shape. Lighting up has its own sound, so the menu opens quietly.
        if !self.has_panel() {
            self.island.show(IslandState::Menu, true);
        }
        self.emit(LayerEvent::Moment(UiMoment::KeysHeld));
        self.follow_cursor();
        self.tick();
    }
    fn follow_cursor(&self) {
        // Nothing to follow while Windows hides the cursor from Fuse.
        let Some(cursor) = self.stage.cursor() else { return };
        let size = px(GLOW, &monitor_at(&self.stage.monitors(), cursor));
        self.glow_surface.show(PixelRect::new(cursor.x - size / 2, cursor.y - size / 2, size, size));
    }

    /// Where the last trail was drawn, until it is taken: the area the answer is about, for the wait not to cover it.
    pub fn last_loop(&self) -> Option<PixelRect> {
        self.last_loop.get()
    }
    pub fn set_last_loop(&self, area: Option<PixelRect>) {
        self.last_loop.set(area);
    }
    pub fn add_trail(&self, points: &[PixelPoint]) {
        let Some(first) = points.first() else { return };
        let start = self.trail_bounds.get().unwrap_or(PixelRect::new(first.x, first.y, 1, 1));
        let bounds = points.iter().fold(start, |b, p| {
            let (x, y) = (b.x.min(p.x), b.y.min(p.y));
            PixelRect::new(x, y, b.right().max(p.x + 1) - x, b.bottom().max(p.y + 1) - y)
        });
        self.trail_bounds.set(Some(bounds));
        // A loop belongs to the monitor it started on.
        let known = self.trail.borrow().clone();
        let Some(trail) = known.or_else(|| self.canvas(&monitor_at(&self.stage.monitors(), *first))) else { return };
        trail.add_trail(points);
        *self.trail.borrow_mut() = Some(trail);
        self.refresh();
    }
    /// The trail did not make a loop: it fades with a hint, clear of Tia.
    pub fn miss_trail(&self, hint: &str) {
        if let Some(trail) = self.trail.take() {
            trail.miss_trail(hint, &[self.tia_body()]);
        }
        self.trail_bounds.set(None);
        self.last_loop.set(None);
        self.refresh();
    }
    pub fn clear_trail(&self) {
        if let Some(trail) = self.trail.take() {
            trail.clear_trail();
        }
        if let Some(bounds) = self.trail_bounds.take() {
            self.last_loop.set(Some(bounds));
        }
        self.refresh();
    }

    // ---- Marks

    /// One area seen another way at a time. None takes it away.
    pub fn show_view(&self, area: PixelRect, picture: Option<Image>) {
        let home = picture.is_some().then(|| monitor_at(&self.stage.monitors(), area.center()));
        if let Some(canvas) = home.and_then(|m| self.canvas(&m)) {
            canvas.show_view(area, picture);
        }
        self.canvases().iter().filter(|c| Some(*c.monitor()) != home).for_each(|c| c.show_view(area, None));
        self.refresh();
    }
    pub fn show_marks(&self, marks: Vec<CanvasMark>) {
        let monitors = self.stage.monitors();
        for monitor in monitors.iter() {
            let own: Vec<_> = marks.iter().filter(|m| monitor_at(&monitors, m.target.center()) == *monitor).cloned().collect();
            let is_known = self.canvases().iter().any(|c| c.monitor() == monitor);
            if (is_known || !own.is_empty())
                && let Some(canvas) = self.canvas(monitor)
            {
                canvas.show_marks(&own);
            }
        }
        *self.marks.borrow_mut() = marks;
        self.refresh();
    }
    fn canvas(&self, m: &MonitorArea) -> Option<Rc<CanvasView>> {
        if let Some(known) = self.canvases().into_iter().find(|c| c.monitor() == m) {
            return Some(known);
        }
        let view = CanvasView::new(*m);
        let surface = match self.stage.create(view.root().clone(), Layer::Canvas) {
            Ok(surface) => surface,
            Err(e) => {
                self.emit(LayerEvent::Noted(format!("Nothing can be drawn over the screen: {e}")));
                return None;
            }
        };
        let me = self.me.clone();
        view.on_faded(move || {
            if let Some(layer) = me.upgrade() {
                layer.refresh();
            }
        });
        self.canvases.borrow_mut().push((view.clone(), surface));
        Some(view)
    }
    /// A canvas with nothing on it is hidden, so an idle Fuse costs nothing to compose.
    fn refresh(&self) {
        for (view, surface) in self.canvases.borrow().iter() {
            if view.is_empty() {
                surface.hide();
            } else if !surface.is_visible() || surface.bounds() != view.monitor().bounds {
                surface.show(view.monitor().bounds);
            }
        }
    }

    // ---- Tia

    pub fn mood(&self) -> MascotMood {
        self.mood.get()
    }
    pub fn set_mood(&self, mood: MascotMood) {
        self.mood.set(mood);
        // Talking or thinking on does not undo pointing; these three do.
        if matches!(mood, MascotMood::Hidden | MascotMood::Happy | MascotMood::Confused) {
            self.end_pointing();
        }
        self.show_tia();
    }
    fn show_tia(&self) {
        // She is always home in the island; at rest she is simply idle.
        let mood = if self.mood() == MascotMood::Hidden { MascotMood::Idle } else { self.mood() };
        self.tia().show(&self.tia, mood, PointDirection::default());
        self.place_island(self.placed());
    }
    fn placed(&self) -> PixelPoint {
        self.at.get().unwrap_or_else(|| {
            let at = self.spot(&monitor_at(&self.stage.monitors(), self.pointer()));
            self.at.set(Some(at));
            at
        })
    }

    fn place_island(&self, at: PixelPoint) {
        let has_moved = self.at.replace(Some(at)) != Some(at);
        if self.is_busy() {
            self.is_away.set(false);
        }
        let m = self.monitor();
        if !self.is_away() {
            // Along its edge the surface stays on the screen, so near a corner the island is held off its middle.
            let (body, edge, surface) = (self.body(at, &m), self.island.edge(), self.island.surface());
            let (width, height, middle) = (px(surface.w, &m), px(surface.h, &m), body.center());
            let x = fit(middle.x - width / 2, m.bounds.x, m.bounds.right() - width);
            let y = fit(middle.y - height / 2, m.work.y, m.work.bottom() - height);
            let anchor = if is_side(edge) { middle.y - y } else { middle.x - x };
            self.island.set_anchor(anchor as f64 / m.scale);
            self.tia_surface.show(match edge {
                ScreenEdge::Top => PixelRect::new(x, body.y, width, height),
                ScreenEdge::Bottom => PixelRect::new(x, body.bottom() - height, width, height),
                ScreenEdge::Left => PixelRect::new(body.x, y, width, height),
                ScreenEdge::Right => PixelRect::new(body.right() - width, y, width, height),
            });
            // Out of the edge as it first shows, and each time it comes back.
            if !self.is_tia_shown.replace(true) {
                self.island.appear();
            }
        }
        if !has_moved {
            return;
        }
        // The cord comes out of her, wherever she goes.
        if self.paint.borrow().is_none()
            && let Some((target, monitor)) = self.painted.get()
            && let Some(canvas) = self.canvas(&monitor)
        {
            canvas.show_brush(target, self.cord_start(), 1.0);
        }
        self.emit(LayerEvent::TiaMoved);
    }
    /// Tia's feet in the island, where the brush's cord comes out.
    fn cord_start(&self) -> PixelPoint {
        self.placed();
        let (m, feet, surface) = (self.monitor(), self.island.tia_feet(), self.tia_surface.bounds());
        PixelPoint::new(surface.x + px(feet.x, &m), surface.y + px(feet.y, &m))
    }

    // ---- Pointing

    /// Tia stays where she is; her cord carries a brush out to the target and paints over it. `done` runs when the stroke is down, or when
    /// something else takes its place before that: whoever waits is never left hanging. The answer names it for [`Self::cancel_pointing`].
    pub fn point_at(&self, target: PixelRect, done: impl FnOnce() + 'static) -> u64 {
        self.end_pointing();
        self.placed();
        let monitor = monitor_at(&self.stage.monitors(), target.center());
        let id = self.next_paint.replace(self.next_paint.get() + 1);
        self.painted.set(Some((target, monitor)));
        self.clear.set(Some(target));
        *self.paint.borrow_mut() = Some(Painting { id, target, monitor, started: now(), done: Box::new(done) });
        self.show_tia();
        self.step_aside();
        // Without motion the stroke is simply there.
        if self.stage.is_motion_on() {
            self.step_paint(0.0);
            self.tick();
        } else {
            self.step_paint(1.0);
        }
        id
    }
    /// Puts the brush away if this one is still on its way.
    pub fn cancel_pointing(&self, id: u64) {
        let is_under_way = self.paint.borrow().as_ref().is_some_and(|p| p.id == id);
        if is_under_way {
            self.end_pointing();
        }
    }
    pub fn end_pointing(&self) {
        let paint = self.paint.take();
        if self.clear.take().is_some() {
            self.step_aside();
        }
        let was_painted = self.painted.take().is_some();
        if self.is_pointing.replace(false) || was_painted {
            self.canvases().iter().for_each(|c| c.hide_brush());
            self.refresh();
            self.show_tia();
        }
        if let Some(paint) = paint {
            (paint.done)();
        }
    }
    /// From 0, the brush leaving her, to 1, the stroke down.
    pub fn step_paint(&self, progress: f64) {
        let Some((target, monitor)) = self.paint.borrow().as_ref().map(|p| (p.target, p.monitor)) else { return };
        if let Some(canvas) = self.canvas(&monitor) {
            canvas.show_brush(target, self.cord_start(), progress);
        }
        self.refresh();
        if progress < 1.0 {
            return;
        }
        self.is_pointing.set(true);
        let paint = self.paint.take();
        self.show_tia();
        if let Some(paint) = paint {
            (paint.done)();
        }
    }

    fn tick(&self) {
        if self.is_ticking.replace(true) {
            return;
        }
        let me = self.me.clone();
        *self.frames.borrow_mut() = Some(each_frame(move |_| me.upgrade().is_some_and(|layer| layer.frame())));
    }
    fn frame(&self) -> bool {
        if self.is_glowing() {
            self.follow_cursor();
        }
        let painting = self.paint.borrow().as_ref().map(|p| p.started);
        if let Some(started) = painting {
            self.step_paint((now() - started).as_secs_f64() / PAINT_TIME.as_secs_f64());
        }
        if let Some(slide) = self.slide.get() {
            let progress = (now() - slide.started).as_secs_f64() / slide.time.as_secs_f64();
            if progress >= 1.0 {
                self.slide.set(None);
            }
            let by = (slide.to - slide.from) as f64 * along(progress);
            self.place_island(self.moved_to(slide.from + by.round_ties_even() as i32));
        }
        let goes_on = self.is_glowing() || self.paint.borrow().is_some() || self.slide.get().is_some();
        self.is_ticking.set(goes_on);
        goes_on
    }

    /// Where the island is with this shape, in screen pixels: what a panel lies over. `tail` is what hangs below the shape and has to stay
    /// on the screen too, in units.
    pub fn rect_for(&self, shape: Size, tail: f64) -> PixelRect {
        self.rect_at(self.placed(), shape, tail)
    }
    fn rect_at(&self, at: PixelPoint, shape: Size, tail: f64) -> PixelRect {
        let m = self.monitor();
        let body = self.body(at, &m);
        // Rounded up: a panel whose place is even a fraction of a unit too small is cut off.
        let (width, height) = ((shape.w * m.scale - 1e-6).ceil() as i32, (shape.h * m.scale - 1e-6).ceil() as i32);
        let (bounds, work, middle) = (m.bounds, m.work, body.center());
        let start = |length: i32, middle: i32, from: i32, room: i32| {
            let units = |v: i32| v as f64 / m.scale;
            from + (start_along(units(length), units(middle - from), units(room), EDGE_END, tail) * m.scale).round_ties_even() as i32
        };
        match self.island.edge() {
            ScreenEdge::Top => PixelRect::new(start(width, middle.x, bounds.x, bounds.width), body.y, width, height),
            ScreenEdge::Bottom => PixelRect::new(start(width, middle.x, bounds.x, bounds.width), body.bottom() - height, width, height),
            ScreenEdge::Left => PixelRect::new(body.x, start(height, middle.y, work.y, work.height), width, height),
            ScreenEdge::Right => PixelRect::new(body.right() - width, start(height, middle.y, work.y, work.height), width, height),
        }
    }

    /// Off the step's target, or home when there is none, in three phases.
    fn step_aside(&self) {
        let Some(at) = self.at.get() else { return };
        let (m, edge) = (self.monitor(), self.island.edge());
        let home = self.spot(&m);
        let axis = |p: PixelPoint| if is_side(edge) { p.y } else { p.x };
        let shift = self.clear.get().map_or(0, |target| aside(self.rect_at(home, self.island.shape(), 0.0), target, &m, edge));
        let (from, to) = (axis(at), axis(home) + shift);
        if to == self.slide.get().map_or(from, |s| s.to) {
            return;
        }
        if !self.stage.is_motion_on() {
            self.slide.set(None);
            return self.place_island(self.moved_to(to));
        }
        // As long as the island's own move over the same distance.
        let units = (to - from).abs() as f64 / m.scale;
        let time = Duration::from_secs_f64((480.0 + units * 0.25).min(720.0) / 1000.0);
        self.slide.set(Some(Slide { from, to, time, started: now() }));
        self.tick();
    }
    /// The island moved along its edge to this pixel.
    fn moved_to(&self, to: i32) -> PixelPoint {
        let at = self.placed();
        if is_side(self.island.edge()) { PixelPoint::new(at.x, to) } else { PixelPoint::new(to, at.y) }
    }

    fn display_changed(&self) {
        // The old places mean nothing on the new arrangement; marks are drawn again, pointing is not.
        self.end_pointing();
        self.canvases.borrow_mut().clear();
        *self.trail.borrow_mut() = None;
        self.slide.set(None);
        self.show_marks(self.marks());
        if self.at.get().is_some() {
            self.place_island(self.spot(&self.monitor()));
        }
    }
    fn use_motion(&self) {
        let is_on = self.stage.is_motion_on();
        self.tia().set_motion_on(&self.tia, is_on);
        self.island.set_motion_on(is_on);
    }
}

#[cfg(test)]
mod tests;
