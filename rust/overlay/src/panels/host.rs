//! The one window that holds whichever panel is open. It covers all the room on its side of the island and the panel lies over the island,
//! so text can grow without the window moving. The empty part is fully see-through and lets clicks through.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use fuse_contracts::{Outcome, PixelRect, ScreenEdge};
use fuse_ui::*;
use windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS;

use super::cord::{self, CordEnd};
use super::view::{MOST_WIDE, PanelView};
use crate::drawing::ink;
use crate::island::notch::{self, is_side};
use crate::island::view::{EDGE_END, IslandState};
use crate::layer::ScreenLayer;
use crate::placement::px;
use crate::sounds::UiMoment;
use crate::stage::{KeyWatch, Layer, Stage, StageEvent, Surface, Watch};

/// For shadows and slips that stick out of the panel.
pub const MARGIN: f64 = 24.0;

pub struct PanelHost {
    me: Weak<Self>,
    stage: Rc<dyn Stage>,
    layer: Rc<ScreenLayer>,
    surface: Rc<dyn Surface>,
    root: El,
    backing: El,
    current: RefCell<Option<Rc<PanelView>>>,
    watches: RefCell<Vec<Watch>>,
    next_ending: Cell<Option<CordEnd>>,
    /// The last moment of the wait, laid over the panel that replaced it while it plays.
    ending: RefCell<Option<(CordEnd, El)>>,
    is_opening: Cell<bool>,
    /// The panel's size when the island last took its shape.
    held: Cell<Size>,
    placed: Cell<PixelRect>,
    showing: RefCell<Rc<dyn Fn()>>,
    noted: RefCell<Rc<dyn Fn(String)>>,
    _events: RefCell<Option<Watch>>,
}

/// Where a wait was as its panel went: how it ends, where on the screen, and how much had burnt.
struct LastBurn {
    end: CordEnd,
    bomb: Point,
    burnt: f64,
}

impl PanelHost {
    pub fn new(stage: Rc<dyn Stage>, layer: Rc<ScreenLayer>) -> Outcome<Rc<Self>> {
        let root = layers([]);
        let surface = stage.create(root.clone(), Layer::Panel)?;
        let host = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            stage,
            layer,
            surface,
            root,
            backing: El::new(Backing::default()).place(Place::Start, Place::Start),
            current: RefCell::default(),
            watches: RefCell::default(),
            next_ending: Cell::default(),
            ending: RefCell::default(),
            is_opening: Cell::default(),
            held: Cell::default(),
            placed: Cell::default(),
            showing: RefCell::new(Rc::new(|| ())),
            noted: RefCell::new(Rc::new(|_| ())),
            _events: RefCell::default(),
        });
        let me = host.me.clone();
        // Who took the keyboard is known only after this message.
        host.surface.on_deactivated(Rc::new(move || {
            let me = me.clone();
            later(move || {
                if let Some(host) = me.upgrade() {
                    host.left_behind();
                }
            });
        }));
        let me = host.me.clone();
        host.surface.on_put_away(Rc::new(move || {
            if let Some(host) = me.upgrade() {
                host.put_away();
            }
        }));
        let me = host.me.clone();
        host.surface.host().on_laid_out(move || {
            if let Some(host) = me.upgrade() {
                host.resized();
            }
        });
        let me = host.me.clone();
        let events = host.stage.on_event(Rc::new(move |event| {
            if let (StageEvent::DisplayChanged, Some(host)) = (event, me.upgrade()) {
                host.place();
            }
        }));
        *host._events.borrow_mut() = Some(events);
        Ok(host)
    }

    /// A panel is about to show: whatever else hangs on the island, such as the menu, makes way for it.
    pub fn on_showing(&self, showing: impl Fn() + 'static) {
        *self.showing.borrow_mut() = Rc::new(showing);
    }
    pub fn on_noted(&self, noted: impl Fn(String) + 'static) {
        *self.noted.borrow_mut() = Rc::new(noted);
    }
    pub fn current(&self) -> Option<Rc<PanelView>> {
        self.current.borrow().clone()
    }
    /// Holds every panel, for whoever listens to what happens in them.
    pub fn root(&self) -> &El {
        &self.root
    }
    #[cfg(test)]
    /// Where the panel is, in screen pixels.
    pub fn placed(&self) -> PixelRect {
        self.placed.get()
    }
    /// The wait on the open panel ends this way when the next panel takes its place.
    pub fn end_cord(&self, end: CordEnd) {
        self.next_ending.set(Some(end));
    }
    #[cfg(test)]
    pub fn ending(&self) -> Option<CordEnd> {
        self.ending.borrow().as_ref().map(|e| e.0)
    }
    /// The user is done here; the app they came from gets the keyboard back.
    pub fn release_focus(&self) {
        self.surface.release_focus();
    }

    fn left_behind(&self) {
        let Some(panel) = self.current().filter(|p| p.closes_on_outside_click) else { return };
        // Files are dragged in from Explorer, so going there must not close the box they are meant for.
        if !self.surface.is_active() && !(panel.takes_files && self.stage.is_explorer_in_front()) {
            panel.close();
        }
    }

    /// With Alt+F4 the window is gone already; the panel in it ends as with Esc, or the island would go on holding its shape.
    fn put_away(&self) {
        let Some(panel) = self.current() else { return };
        panel.escape();
        // One that Esc does not close, such as an installation under way, comes back.
        if self.current().is_some_and(|now| Rc::ptr_eq(&now, &panel)) {
            self.place();
        }
    }

    pub fn show(&self, panel: Option<Rc<PanelView>>, takes_focus: bool) {
        let end = self.next_ending.take();
        let before = self.current();
        if match (&panel, &before) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        } {
            return;
        }
        if panel.is_some() {
            let showing = self.showing.borrow().clone();
            showing();
        }
        let is_moving = self.stage.is_motion_on();
        let last = end.filter(|_| panel.is_some() && is_moving).and_then(|end| self.last_burn(before.as_deref()?, end));
        *self.ending.borrow_mut() = None;
        let had_focus = self.surface.is_active() && self.root.has_focus_inside();
        *self.current.borrow_mut() = panel.clone();
        let watches = self.watches.take();
        drop(watches);
        self.layer.set_has_panel(panel.is_some());
        let Some(panel) = panel else {
            self.root.set_children([]);
            let is_glowing = self.layer.is_glowing();
            self.layer.island().show(if is_glowing { IslandState::Menu } else { IslandState::Idle }, is_glowing);
            self.surface.hide();
            return;
        };
        panel.appear();
        self.root.set_children([self.backing.clone(), panel.el.clone()]);
        self.is_opening.set(true);
        self.surface.keep_app_in_front(panel.borrowed_keys.is_some());
        self.borrow_keys(&panel);
        self.place();
        if let Some(last) = last {
            self.explode(last);
        }
        if takes_focus {
            self.surface.activate();
        }
        if takes_focus || had_focus {
            // Keys still being typed for the old panel must not press a button on the new one, so then the panel itself gets them.
            panel.first_focus.as_ref().filter(|_| takes_focus).unwrap_or(&panel.el).focus();
        }
        if is_moving {
            // Every new panel waits for the shape, even after another panel.
            panel.play_opening(self.layer.island().content_delay());
        }
        if let Some(opened) = &panel.opened {
            opened(is_moving);
        }
    }

    fn borrow_keys(&self, panel: &Rc<PanelView>) {
        let Some(keys) = &panel.borrowed_keys else { return };
        self.surface.release_focus();
        let of = Rc::downgrade(panel);
        let pressed = Rc::new(move |key| {
            let act = of.upgrade().and_then(|p| p.borrowed_keys.as_ref()?.iter().find(|k| k.0 == key).map(|k| k.1.clone()));
            if let Some(act) = act {
                act();
            }
        });
        let codes: Vec<Key> = keys.iter().map(|k| k.0).collect();
        let mut watches = vec![];
        match self.stage.watch_keys(KeyWatch { keys: &codes, also_held: HOT_KEY_MODIFIERS(0), pressed, taken: &mut |_, _| () }) {
            Ok(watch) => watches.push(watch),
            Err(fail) => {
                let noted = self.noted.borrow().clone();
                noted(format!("The panel's keys do not work: {fail}"));
            }
        }
        if panel.closes_on_outside_click {
            let of = Rc::downgrade(panel);
            watches.push(self.stage.watch_clicks_elsewhere(Rc::new(move || {
                if let Some(panel) = of.upgrade() {
                    panel.close();
                }
            })));
        }
        *self.watches.borrow_mut() = watches;
    }

    // ---- The end of a wait

    /// Where the spark is on the screen, before its panel goes.
    fn last_burn(&self, panel: &PanelView, end: CordEnd) -> Option<LastBurn> {
        let cord = panel.cord.as_ref()?;
        // Along the island's edge it ends where its spark is; the drawn cord ends at its bomb.
        let (el, at) = match panel.el.find("EdgeFuse") {
            Some(edge) => (edge.clone(), cord.spark(&edge)),
            None => (panel.el.find("Cord")?, cord::BOMB),
        };
        let (at, scale, bounds) = (el.to_window().apply(at), self.layer.monitor().scale, self.surface.bounds());
        Some(LastBurn { end, bomb: pt(bounds.x as f64 + at.x * scale, bounds.y as f64 + at.y * scale), burnt: cord.burnt() })
    }

    /// Over the new panel, at the bomb's place on the screen, kept inside the window so it is seen.
    fn explode(&self, last: LastBurn) {
        let (scale, at) = (self.layer.monitor().scale, self.surface.bounds());
        let me = self.me.clone();
        let el = cord::ending(last.end, last.burnt, move || {
            if let Some(host) = me.upgrade() {
                let over = host.ending.take();
                if let Some((_, el)) = over {
                    host.root.remove(&el);
                }
            }
        });
        let inside = |v: f64, room: i32, size: f64| v.clamp(0.0, (room as f64 / scale - size).max(0.0));
        let x = inside((last.bomb.x - at.x as f64) / scale - cord::ENDING_BOMB.x, at.width, cord::ENDING_SIZE.w);
        let y = inside((last.bomb.y - at.y as f64) / scale - cord::ENDING_BOMB.y, at.height, cord::ENDING_SIZE.h);
        let el = el.place(Place::Start, Place::Start).margin(edges(x, y, 0.0, 0.0));
        self.root.add(el.clone());
        *self.ending.borrow_mut() = Some((last.end, el));
    }

    // ---- Its place

    /// The island is somewhere else.
    pub fn follow(&self) {
        self.place();
    }

    /// The island under a panel keeps its shape; a panel that gets wider is centred again.
    fn resized(&self) {
        let Some(panel) = self.current() else { return };
        let (size, before) = (panel.el.size(), self.held.get());
        if size == before {
            return;
        }
        // On a side edge the shape is centred along the way it grows, so its place changes with its height too.
        if size.w != before.w || is_side(self.layer.island().edge()) {
            self.place();
        } else {
            self.held.set(size);
            self.hold(shape_of(&panel, size), None, 0.0);
        }
    }

    /// Lies over the island, which takes its shape: out of the island's edge, centred on it as far as the screen goes.
    fn place(&self) {
        let Some(panel) = self.current() else { return };
        let (m, edge, island, el) = (self.layer.monitor(), self.layer.island().edge(), self.layer.tia_body(), &panel.el);
        let (pad, end, work) = (px(MARGIN, &m), px(EDGE_END, &m), m.work);
        let most_wide = el.get_max().w.max(MOST_WIDE);
        el.set_max(Size::new(most_wide, f64::INFINITY));
        el.set_margin(Edges::default());
        let size = el.measure(Size::INFINITE);
        let room = match edge {
            ScreenEdge::Bottom => island.bottom() - work.y - pad,
            ScreenEdge::Left | ScreenEdge::Right => work.height - 2 * end,
            ScreenEdge::Top => work.bottom() - island.y - pad,
        };
        let most = (room as f64 / m.scale).max(1.0);
        el.set_max(Size::new(most_wide, most));
        let whole = Size::new(size.w, size.h.min(most));
        let shape = shape_of(&panel, whole);
        let tail = if is_side(edge) { (whole.h - shape.h).max(0.0) } else { 0.0 };
        let held = self.layer.rect_for(shape, tail);
        // The part the island does not take hangs below it, or on the bottom edge stands on it.
        let height = ((size.h * m.scale).ceil() as i32).min(room);
        let is_up = edge == ScreenEdge::Bottom;
        let top = if is_up { held.bottom() - height } else { held.y };
        self.placed.set(PixelRect::new(held.x, top, held.width, height));
        let down = if is_up { Place::End } else { Place::Start };
        let start = if is_side(edge) { work.y } else { top };
        let margin = if is_side(edge) {
            edges(MARGIN, MARGIN + (top - start) as f64 / m.scale, MARGIN, 0.0)
        } else {
            edges(MARGIN, MARGIN, MARGIN, MARGIN)
        };
        for lying in [el, &self.backing] {
            lying.set_across(Place::Start);
            lying.set_down(down);
            lying.set_margin(margin);
        }
        self.backing.widget::<Backing>().expect("made with one").0.set(edge);
        self.backing.invalidate_paint();
        // Before the window lays itself out, or its first size would pass for a change.
        self.held.set(whole);
        let (y, room) = match edge {
            ScreenEdge::Bottom => (held.bottom() - room, room),
            ScreenEdge::Left | ScreenEdge::Right => (start, work.height),
            ScreenEdge::Top => (top, room),
        };
        self.surface.show(PixelRect::new(held.x - pad, y - pad, held.width + pad * 2, room + pad * 2));
        // Only a panel just shown is an opening; placed again, it is the same panel moving or growing.
        let moment = self.is_opening.take().then_some(panel.opening);
        self.held.set(el.size());
        self.hold(shape_of(&panel, whole), moment, tail);
    }

    /// The island takes this shape, and the panel's window backs all of it.
    fn hold(&self, shape: Size, moment: Option<UiMoment>, tail: f64) {
        self.backing.set_width(Some(shape.w));
        self.backing.set_height(Some(shape.h));
        self.layer.island().hold(shape, moment, tail);
    }
}

fn shape_of(panel: &PanelView, size: Size) -> Size {
    panel.held.as_ref().map_or(size, |held| held(size))
}

/// The island's shape under a panel, in the panel's own window. The black the user sees is the island's, in the window below, and Windows
/// gives a click to the first window that is not fully see-through at that point: without this, only the letters would be the panel's, and
/// a click between them the island's. It stays out of the panel's fade, so clicks are the panel's from the start.
#[derive(Default)]
struct Backing(Cell<ScreenEdge>);

impl Widget for Backing {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let shape = notch::outline(el.size(), self.0.get());
        // The least that Windows takes for something there; nobody can see it. A little wider all round, for the island's own smoothed edge.
        let barely = ink::IRON.alpha(1);
        canvas.fill(&shape, barely);
        canvas.stroke(&shape, &pen(barely, 3.0));
    }
    fn hits(&self, el: &El, at: Point) -> bool {
        notch::outline(el.size(), self.0.get()).contains(at)
    }
}
