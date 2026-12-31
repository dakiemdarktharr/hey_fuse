//! A pretend desktop that never shows a window. Scenes are composed into pictures for tests and for checking by eye.

use std::cell::{Cell, RefCell};
use std::rc::Weak;

use fuse_ui::{Canvas, Color, Image, Rect, Size, picture, pt, rect};

use super::*;
use crate::placement::monitor_at;

pub fn screen(width: i32, height: i32, scale: f64, x: i32, y: i32) -> MonitorArea {
    let taskbar = (48.0 * scale) as i32;
    MonitorArea { bounds: PixelRect::new(x, y, width, height), work: PixelRect::new(x, y, width, height - taskbar), scale }
}

struct Borrowing {
    id: u64,
    keys: Vec<Key>,
    pressed: Rc<dyn Fn(Key)>,
}

type Listeners<F> = Vec<(u64, Rc<F>)>;

pub struct Desktop {
    me: Weak<Self>,
    monitors: RefCell<Rc<[MonitorArea]>>,
    surfaces: RefCell<Vec<Weak<Sheet>>>,
    pub cursor: Cell<Option<PixelPoint>>,
    pub working: Cell<Option<PixelPoint>>,
    pub motion: Cell<bool>,
    pub explorer: Cell<bool>,
    /// The monitor a fullscreen game or video fills, if any.
    pub fullscreen: Cell<Option<MonitorArea>>,
    pub refuses_focus: Cell<bool>,
    /// Keys, with the modifiers, that another program owns.
    pub taken_elsewhere: RefCell<Vec<(Key, HOT_KEY_MODIFIERS)>>,
    /// The modifiers each borrowed key was last also borrowed with.
    pub held_with: RefCell<Vec<(Key, HOT_KEY_MODIFIERS)>>,
    borrowed: RefCell<Vec<Borrowing>>,
    clicks: RefCell<Listeners<dyn Fn()>>,
    listeners: RefCell<Told>,
    next: Cell<u64>,
}

type Told = Listeners<dyn Fn(&StageEvent)>;

impl Desktop {
    pub fn new(monitors: &[MonitorArea]) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            me: me.clone(),
            monitors: RefCell::new(monitors.into()),
            surfaces: RefCell::default(),
            cursor: Cell::new(Some(PixelPoint::new(900, 600))),
            working: Cell::default(),
            motion: Cell::default(),
            explorer: Cell::default(),
            fullscreen: Cell::default(),
            refuses_focus: Cell::default(),
            taken_elsewhere: RefCell::default(),
            held_with: RefCell::default(),
            borrowed: RefCell::default(),
            clicks: RefCell::default(),
            listeners: RefCell::default(),
            next: Cell::default(),
        })
    }
    /// One screen of 1920 x 1200 at 100 %.
    pub fn plain() -> Rc<Self> {
        Self::new(&[screen(1920, 1200, 1.0, 0, 0)])
    }
    fn id(&self) -> u64 {
        self.next.replace(self.next.get() + 1)
    }
    pub fn tell(&self, event: &StageEvent) {
        let all: Vec<_> = self.listeners.borrow().iter().map(|l| l.1.clone()).collect();
        all.iter().for_each(|l| l(event));
    }
    pub fn change_display(&self, monitors: &[MonitorArea]) {
        *self.monitors.borrow_mut() = monitors.into();
        self.tell(&StageEvent::DisplayChanged);
    }
    pub fn click_elsewhere(&self) {
        let all: Vec<_> = self.clicks.borrow().iter().map(|l| l.1.clone()).collect();
        all.iter().for_each(|l| l());
    }
    pub fn is_borrowed(&self, key: Key) -> bool {
        self.borrowed.borrow().iter().any(|b| b.keys.contains(&key))
    }
    /// The user presses a key Fuse has borrowed. False when it has not.
    pub fn press(&self, key: Key) -> bool {
        let pressed = self.borrowed.borrow().iter().find(|b| b.keys.contains(&key)).map(|b| b.pressed.clone());
        pressed.inspect(|p| p(key)).is_some()
    }
    pub fn surfaces(&self) -> Vec<Rc<Sheet>> {
        self.surfaces.borrow().iter().filter_map(Weak::upgrade).collect()
    }
    pub fn visible(&self, layer: Layer) -> Option<Rc<Sheet>> {
        self.surfaces().into_iter().find(|s| s.layer == layer && s.is_visible())
    }

    /// What the user would see on this part of the screen, in physical pixels.
    pub fn picture(&self, area: PixelRect, background: impl Fn(&mut Canvas, Rect)) -> Image {
        let mut shown: Vec<_> = self.surfaces().into_iter().filter(|s| s.is_visible()).collect();
        shown.sort_by_key(|s| s.layer);
        let pictures: Vec<_> = shown.iter().map(|s| (s.bounds(), s.host.snapshot().unwrap().to_image())).collect();
        let whole = rect(0.0, 0.0, area.width as f64, area.height as f64);
        let drawn = picture(area.width, area.height, 1.0, |canvas| {
            background(canvas, whole);
            for (at, image) in &pictures {
                let corner = pt((at.x - area.x) as f64, (at.y - area.y) as f64);
                canvas.image(image, Rect::at(corner, Size::new(image.width() as f64, image.height() as f64)), None, 1.0);
            }
        });
        drawn.unwrap().to_image()
    }
}

pub fn plain(canvas: &mut Canvas, whole: Rect) {
    canvas.fill_rect(whole, Color::rgb(0xDE, 0xDF, 0xD8));
}

/// The colour of one of its pixels, as red, green, blue.
pub fn color_at(image: &Image, x: i32, y: i32) -> [u8; 3] {
    let at = (y as usize * image.width() as usize + x as usize) * 4;
    let p = &image.pixels()[at..at + 3];
    [p[2], p[1], p[0]]
}

impl Stage for Desktop {
    fn monitors(&self) -> Rc<[MonitorArea]> {
        self.monitors.borrow().clone()
    }
    fn cursor(&self) -> Option<PixelPoint> {
        self.cursor.get()
    }
    fn is_motion_on(&self) -> bool {
        self.motion.get()
    }
    fn create(&self, content: El, layer: Layer) -> Outcome<Rc<dyn Surface>> {
        let sheet = Rc::new(Sheet {
            desk: self.me.clone(),
            host: Host::off_screen(content, Size::default(), 1.0),
            layer,
            is_visible: Cell::default(),
            is_active: Cell::default(),
            bounds: Cell::default(),
            shown: Cell::default(),
            released: Cell::default(),
            keeps_app_in_front: Cell::default(),
            deactivated: RefCell::new(Rc::new(|| ())),
            put_away: RefCell::new(Rc::new(|| ())),
        });
        let mut surfaces = self.surfaces.borrow_mut();
        surfaces.retain(|s| s.strong_count() > 0);
        surfaces.push(Rc::downgrade(&sheet));
        Ok(sheet)
    }
    fn watch_keys(&self, watch: KeyWatch) -> Outcome<Watch> {
        let none = HOT_KEY_MODIFIERS(0);
        for key in watch.keys {
            self.held_with.borrow_mut().retain(|h| h.0 != *key);
            self.held_with.borrow_mut().push((*key, watch.also_held));
            let ways = if watch.also_held == none { vec![none] } else { vec![none, watch.also_held] };
            for held in ways {
                if self.taken_elsewhere.borrow().contains(&(*key, held)) {
                    (watch.taken)(*key, held);
                }
            }
        }
        // As in Windows, a key belongs to whoever took it first.
        let keys = watch.keys.iter().copied().filter(|k| !self.is_borrowed(*k)).collect();
        let id = self.id();
        self.borrowed.borrow_mut().push(Borrowing { id, keys, pressed: watch.pressed });
        let me = self.me.clone();
        Ok(Watch::until(move || {
            if let Some(desk) = me.upgrade() {
                desk.borrowed.borrow_mut().retain(|b| b.id != id);
            }
        }))
    }
    fn watch_clicks_elsewhere(&self, clicked: Rc<dyn Fn()>) -> Watch {
        let (id, me) = (self.id(), self.me.clone());
        self.clicks.borrow_mut().push((id, clicked));
        Watch::until(move || {
            if let Some(desk) = me.upgrade() {
                desk.clicks.borrow_mut().retain(|c| c.0 != id);
            }
        })
    }
    fn is_explorer_in_front(&self) -> bool {
        self.explorer.get()
    }
    fn working_window(&self) -> Option<PixelPoint> {
        self.working.get()
    }
    fn is_fullscreen_in_front(&self, monitor: &MonitorArea) -> bool {
        self.fullscreen.get().as_ref() == Some(monitor)
    }
    fn on_event(&self, listener: Rc<dyn Fn(&StageEvent)>) -> Watch {
        let (id, me) = (self.id(), self.me.clone());
        self.listeners.borrow_mut().push((id, listener));
        Watch::until(move || {
            if let Some(desk) = me.upgrade() {
                desk.listeners.borrow_mut().retain(|l| l.0 != id);
            }
        })
    }
}

/// A window that is only pretended.
pub struct Sheet {
    desk: Weak<Desktop>,
    host: Rc<Host>,
    pub layer: Layer,
    is_visible: Cell<bool>,
    is_active: Cell<bool>,
    bounds: Cell<PixelRect>,
    pub shown: Cell<u32>,
    pub released: Cell<u32>,
    pub keeps_app_in_front: Cell<bool>,
    deactivated: RefCell<Rc<dyn Fn()>>,
    put_away: RefCell<Rc<dyn Fn()>>,
}

impl Sheet {
    /// The user clicked somewhere else.
    pub fn deactivate(&self) {
        if self.is_active.replace(false) {
            self.host.set_active(false);
            let deactivated = self.deactivated.borrow().clone();
            deactivated();
        }
    }
    pub fn press_alt_f4(&self) {
        self.hide();
        let put_away = self.put_away.borrow().clone();
        put_away();
    }
}

impl Surface for Sheet {
    fn host(&self) -> &Rc<Host> {
        &self.host
    }
    fn is_visible(&self) -> bool {
        self.is_visible.get()
    }
    fn bounds(&self) -> PixelRect {
        self.bounds.get()
    }
    fn show(&self, bounds: PixelRect) {
        self.bounds.set(bounds);
        self.is_visible.set(true);
        self.shown.set(self.shown.get() + 1);
        if let Some(desk) = self.desk.upgrade() {
            self.host.place(bounds, monitor_at(&desk.monitors(), bounds.center()).scale);
            self.host.lay_out();
        }
    }
    fn hide(&self) {
        self.is_visible.set(false);
        self.deactivate();
    }
    fn release_focus(&self) {
        self.released.set(self.released.get() + 1);
        self.deactivate();
    }
    fn activate(&self) -> bool {
        if self.desk.upgrade().is_none_or(|d| d.refuses_focus.get()) {
            return false;
        }
        self.is_active.set(true);
        self.host.set_active(true);
        true
    }
    fn is_active(&self) -> bool {
        self.is_active.get()
    }
    fn keep_app_in_front(&self, keep: bool) {
        self.keeps_app_in_front.set(keep);
    }
    fn on_deactivated(&self, listener: Rc<dyn Fn()>) {
        *self.deactivated.borrow_mut() = listener;
    }
    fn on_put_away(&self, listener: Rc<dyn Fn()>) {
        *self.put_away.borrow_mut() = listener;
    }
}
