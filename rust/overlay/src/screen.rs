//! The real desktop: one transparent, always-on-top window per surface, hidden from the taskbar and Alt+Tab.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

use fuse_contracts::{Fail, Outcome, PixelPoint, PixelRect};
use fuse_ui::{El, Host, SystemGuard, Timer, every, later, on_system};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Error;

use crate::placement::{MonitorArea, monitor_at};
use crate::stage::{KeyWatch, Layer, Stage, StageEvent, Surface, Watch};

mod native;
#[cfg(test)]
mod tests;

type Listener = Rc<dyn Fn(&StageEvent)>;
/// Puts a window somewhere, behind the given one or left where it is in the order.
type Mover = Rc<dyn Fn(HWND, Option<HWND>, PixelRect) -> Result<(), Error>>;

pub struct WindowStage {
    me: Weak<Self>,
    monitors: RefCell<Rc<[MonitorArea]>>,
    surfaces: RefCell<Vec<Weak<ScreenSurface>>>,
    keys: RefCell<HashMap<i32, Rc<dyn Fn()>>>,
    last_key: Cell<i32>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    last_listener: Cell<u64>,
    /// The window the user was in before any of Fuse's. Shared, because the keyboard can go from one of ours to another.
    previous: Cell<HWND>,
    is_order_asked: Cell<bool>,
    is_ordering: Cell<bool>,
    /// Tests refuse instead.
    mover: RefCell<Mover>,
    system: RefCell<Option<SystemGuard>>,
}

const DESKTOP: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

impl WindowStage {
    pub fn new() -> Outcome<Rc<Self>> {
        if !native::is_per_monitor_aware() {
            return Err(Fail::new(
                "The overlay needs per-monitor DPI awareness V2. Set dpiAwareness to PerMonitorV2 in the app manifest.",
                "",
            ));
        }
        let monitors = native::monitors();
        // Later, a moment without monitors keeps the last list; at the start there is none to keep.
        if monitors.is_empty() {
            return Err(Fail::new(
                "Windows reports no monitor, so the overlay has nowhere to draw. Connect a display and start Fuse again.",
                "",
            ));
        }
        let stage = Rc::new_cyclic(|me: &Weak<Self>| Self {
            me: me.clone(),
            monitors: RefCell::new(monitors.into()),
            surfaces: RefCell::default(),
            keys: RefCell::default(),
            last_key: Cell::default(),
            listeners: RefCell::default(),
            last_listener: Cell::default(),
            previous: Cell::default(),
            is_order_asked: Cell::default(),
            is_ordering: Cell::default(),
            mover: RefCell::new(Rc::new(native::put)),
            system: RefCell::default(),
        });
        let me = stage.me.clone();
        *stage.system.borrow_mut() = Some(on_system(move |message, w, _| {
            if let Some(stage) = me.upgrade() {
                stage.message(message, w);
            }
        }));
        Ok(stage)
    }

    fn message(&self, message: u32, w: WPARAM) {
        if message == WM_HOTKEY {
            let pressed = self.keys.borrow().get(&(w.0 as i32)).cloned();
            if let Some(pressed) = pressed {
                pressed();
            }
        }
        if matches!(message, WM_DISPLAYCHANGE | WM_SETTINGCHANGE) {
            let now = native::monitors();
            // No monitor at all happens for a moment while a laptop switches screens.
            if !now.is_empty() && now[..] != self.monitors.borrow()[..] {
                *self.monitors.borrow_mut() = now.into();
                self.tell(StageEvent::DisplayChanged);
            }
        }
        if matches!(message, WM_SETTINGCHANGE | WM_TIMECHANGE) {
            let me = self.me.clone();
            later(move || {
                if let Some(me) = me.upgrade() {
                    me.tell(StageEvent::SettingsChanged);
                }
            });
        }
    }

    fn tell(&self, event: StageEvent) {
        let all: Vec<_> = self.listeners.borrow().iter().map(|l| l.1.clone()).collect();
        all.iter().for_each(|l| l(&event));
    }

    fn all(&self) -> Vec<Rc<ScreenSurface>> {
        self.surfaces.borrow().iter().filter_map(Weak::upgrade).collect()
    }
    fn is_ours(&self, window: HWND) -> bool {
        self.surfaces.borrow().iter().filter_map(Weak::upgrade).any(|s| s.hwnd() == window)
    }

    /// A window of Fuse's moved up or down among all windows: looked at once the moving is over.
    fn check_order(&self) {
        if self.is_ordering.get() || self.is_order_asked.replace(true) {
            return;
        }
        let me = self.me.clone();
        later(move || {
            if let Some(me) = me.upgrade() {
                me.is_order_asked.set(false);
                me.put_in_order();
            }
        });
    }

    /// Later layers in front, whoever changed that. The island over its own panel would be a black slab on which no button answers, so
    /// a wrong order is not left until something else is shown.
    fn put_in_order(&self) {
        self.is_ordering.set(true);
        let mut visible: Vec<_> = self.all().into_iter().filter(|s| s.is_visible()).collect();
        // From the front layer back, so each goes behind one that is already right.
        visible.sort_by_key(|s| std::cmp::Reverse(s.layer));
        visible.iter().for_each(|s| s.stay_behind());
        self.is_ordering.set(false);
    }

    /// The window in front, unless it is the desktop's, the taskbar or Fuse's own.
    fn app_in_front(&self) -> Option<HWND> {
        native::in_front().filter(|w| !DESKTOP.contains(&&*native::class_name(*w)) && !native::is_of_this_process(*w))
    }
}

impl Stage for WindowStage {
    fn monitors(&self) -> Rc<[MonitorArea]> {
        self.monitors.borrow().clone()
    }
    fn cursor(&self) -> Option<PixelPoint> {
        native::cursor()
    }
    fn is_motion_on(&self) -> bool {
        native::is_motion_on()
    }

    fn create(&self, content: El, layer: Layer) -> Outcome<Rc<dyn Surface>> {
        Ok(self.make(content, layer)?)
    }

    fn watch_keys(&self, watch: KeyWatch) -> Outcome<Watch> {
        let with: &[HOT_KEY_MODIFIERS] = &[HOT_KEY_MODIFIERS(0), watch.also_held];
        let with = if watch.also_held.0 == 0 { &with[..1] } else { with };
        let ids: Rc<RefCell<Vec<i32>>> = Rc::default();
        let (me, given_back) = (self.me.clone(), ids.clone());
        // Made first, so that keys already borrowed go back when a later one fails.
        let release = Watch::until(move || {
            for id in given_back.take() {
                native::give_back(id);
                if let Some(me) = me.upgrade() {
                    me.keys.borrow_mut().remove(&id);
                }
            }
        });
        for (key, held) in watch.keys.iter().flat_map(|k| with.iter().map(move |h| (*k, *h))) {
            // Ids for an app's own hot keys end at 0xBFFF.
            let id = self.last_key.get() % 0xBFFF + 1;
            self.last_key.set(id);
            match native::borrow(id, key, held) {
                Ok(true) => {}
                Ok(false) => {
                    (watch.taken)(key, held);
                    continue;
                }
                Err(e) => return Err(Fail::new("Windows did not lend Fuse a key it needs. Restart Fuse.", e.to_string())),
            }
            ids.borrow_mut().push(id);
            let pressed = watch.pressed.clone();
            self.keys.borrow_mut().insert(id, Rc::new(move || pressed(key)));
        }
        Ok(release)
    }

    fn watch_clicks_elsewhere(&self, clicked: Rc<dyn Fn()>) -> Watch {
        // Looking at the buttons a few times a second is enough here, and unlike a mouse hook it can never slow the pointer down.
        native::was_pressed();
        let me = self.me.clone();
        let timer = every(Duration::from_millis(40), move || {
            // A click on another desktop is not a click elsewhere on this one.
            if native::was_pressed()
                && let (Some(at), Some(me)) = (native::cursor(), me.upgrade())
                && !me.is_ours(native::window_at(at))
            {
                clicked();
            }
        });
        Watch::until(move || drop(timer))
    }

    fn is_explorer_in_front(&self) -> bool {
        native::in_front().is_some_and(|w| ["CabinetWClass", "Progman", "WorkerW"].contains(&&*native::class_name(w)))
    }
    fn working_window(&self) -> Option<PixelPoint> {
        self.app_in_front().filter(|w| !native::is_away(*w)).and_then(native::place_of).map(PixelRect::center)
    }
    fn is_fullscreen_in_front(&self, monitor: &MonitorArea) -> bool {
        // The desktop and the taskbar cover a screen too, and Fuse's own windows are not someone else's game.
        let Some(front) = self.app_in_front() else { return false };
        let covers = native::place_of(front).is_some_and(|w| w.intersect(monitor.bounds) == Some(monitor.bounds));
        covers && !has_frame(native::style(front))
    }

    fn on_event(&self, listener: Listener) -> Watch {
        let id = self.last_listener.get() + 1;
        self.last_listener.set(id);
        self.listeners.borrow_mut().push((id, listener));
        let me = self.me.clone();
        Watch::until(move || {
            if let Some(me) = me.upgrade() {
                me.listeners.borrow_mut().retain(|l| l.0 != id);
            }
        })
    }
}

/// Whether a window that covers its whole screen is an ordinary one, by its style. An app that draws its own title bar, as Codex does,
/// has no caption, and maximized while the taskbar hides itself it covers the screen exactly as a game does; it still has a sizing frame.
fn has_frame(style: WINDOW_STYLE) -> bool {
    style.contains(WS_CAPTION) || style.contains(WS_THICKFRAME | WS_MAXIMIZE)
}

pub(crate) struct ScreenSurface {
    me: Weak<Self>,
    stage: Weak<WindowStage>,
    layer: Layer,
    host: Rc<Host>,
    bounds: Cell<PixelRect>,
    is_active: Cell<bool>,
    keeps_app_in_front: Cell<bool>,
    deactivated: RefCell<Vec<Rc<dyn Fn()>>>,
    put_away: RefCell<Vec<Rc<dyn Fn()>>>,
    retry: RefCell<Option<Timer>>,
    is_misplaced: Cell<bool>,
    /// Where the window ended when it last went elsewhere than asked, without an error.
    ended_at: Cell<Option<PixelRect>>,
}

impl WindowStage {
    fn make(&self, content: El, layer: Layer) -> Outcome<Rc<ScreenSurface>> {
        let extra = match layer {
            Layer::Canvas | Layer::Glow => WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            // Clicking or dragging Tia leaves the user's app in front; only panels take the keyboard.
            Layer::Tia => WS_EX_NOACTIVATE,
            Layer::Board | Layer::Panel => WINDOW_EX_STYLE(0),
        };
        let host = Host::on_screen(content, extra)
            .map_err(|e| Fail::new("Windows did not give Fuse a window to draw in. Restart Fuse.", e.to_string()))?;
        let surface = Rc::new_cyclic(|me| ScreenSurface {
            me: me.clone(),
            stage: self.me.clone(),
            layer,
            host,
            bounds: Cell::default(),
            is_active: Cell::default(),
            keeps_app_in_front: Cell::new(layer == Layer::Tia),
            deactivated: RefCell::default(),
            put_away: RefCell::default(),
            retry: RefCell::default(),
            is_misplaced: Cell::default(),
            ended_at: Cell::default(),
        });
        let me = surface.me.clone();
        surface.host.set_hook(move |message, w, l| me.upgrade()?.message(message, w, l));
        let mut all = self.surfaces.borrow_mut();
        all.retain(|s| s.strong_count() > 0);
        all.push(Rc::downgrade(&surface));
        Ok(surface)
    }
}

impl ScreenSurface {
    fn hwnd(&self) -> HWND {
        self.host.window().expect("made with a window").hwnd()
    }

    fn message(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let stage = self.stage.upgrade()?;
        match message {
            WM_MOUSEACTIVATE if self.keeps_app_in_front.get() => return Some(LRESULT(MA_NOACTIVATE as isize)),
            // About to take focus from the app the user is in: note which one, to give it back.
            WM_MOUSEACTIVATE => self.remember(&stage),
            WM_ACTIVATE => self.set_active(w.0 as u32 & 0xFFFF != WA_INACTIVE),
            // However it is raised, by a click, by becoming active or by another program, it stops behind what belongs in front of it.
            WM_WINDOWPOSCHANGING if self.is_visible() => {
                if let Some(front) = self.in_front(&stage) {
                    native::stay_after(l, front);
                }
            }
            WM_WINDOWPOSCHANGED if native::changes_order(l) => stage.check_order(),
            // Which scale it has is said with every place it is given, not by the monitor Windows takes it to be on.
            WM_DPICHANGED => return Some(LRESULT(0)),
            // Closing is the app's decision; Alt+F4 on a panel only puts it away.
            WM_CLOSE => {
                let me = self.me.clone();
                later(move || {
                    if let Some(me) = me.upgrade() {
                        me.hide();
                        let all = me.put_away.borrow().clone();
                        all.iter().for_each(|told| told());
                    }
                });
                return Some(LRESULT(0));
            }
            _ => {}
        }
        None
    }

    /// A refusal is not an error for the caller: this runs on timers and on every frame, where the same one would come back for as long as
    /// the trouble lasts. It is logged once, and tried again each second until it works, or until Windows has twice taken it and put the
    /// window at the same other place: that is a limit, and more asking changes nothing.
    fn place(&self, after: Option<HWND>, is_retry: bool) {
        let Some(stage) = self.stage.upgrade() else { return };
        let (bounds, mover) = (self.bounds.get(), stage.mover.borrow().clone());
        let mut ended = None;
        let mut error = None;
        for _ in 0..3 {
            error = mover(self.hwnd(), after, bounds).err();
            if error.is_some() {
                break;
            }
            ended = native::place_of(self.hwnd());
            if ended == Some(bounds) {
                self.is_misplaced.set(false);
                self.ended_at.set(None);
                self.stop_trying();
                return;
            }
        }
        if is_retry && error.is_none() && ended.is_some() && ended == self.ended_at.get() {
            self.is_misplaced.set(false);
            self.stop_trying();
            let note = format!("Windows keeps Fuse's {:?} window at {:?} instead of {bounds:?}. It is left there.", self.layer, ended);
            stage.tell(StageEvent::Noted(note));
            return;
        }
        self.ended_at.set(ended.filter(|_| error.is_none()));
        if self.retry.borrow().is_none() {
            let me = self.me.clone();
            let again = every(Duration::from_secs(1), move || {
                if let Some(me) = me.upgrade() {
                    me.redraw();
                    me.place(None, true);
                }
            });
            *self.retry.borrow_mut() = Some(again);
        }
        if !self.is_misplaced.replace(true) {
            let why = error.map_or_else(|| format!("it is at {ended:?}"), |e| e.message());
            let note = format!("Windows did not put Fuse's {:?} window at {bounds:?}: {why}. Trying again every second.", self.layer);
            stage.tell(StageEvent::Noted(note));
        }
    }

    fn stop_trying(&self) {
        // Taken out first: this may run inside the timer itself.
        let timer = self.retry.borrow_mut().take();
        drop(timer);
    }

    /// Its picture again, for a window that something else made another size.
    fn redraw(&self) {
        let window = self.host.window().expect("made with a window");
        window.invalidate_all();
        if window.flush().is_err() {
            // The note about the place says what is wrong, and the next second tries both again.
            window.forget_picture();
        }
    }

    /// Directly behind every visible surface that belongs in front, otherwise on top of everything.
    fn above(&self, stage: &WindowStage) -> HWND {
        self.in_front(stage).unwrap_or(HWND_TOPMOST)
    }

    /// Of the surfaces that belong in front, the one furthest back, whichever layer it is: behind that one is behind them all.
    fn in_front(&self, stage: &WindowStage) -> Option<HWND> {
        let ahead = stage.all().into_iter().filter(|s| s.layer > self.layer && s.is_visible()).map(|s| s.hwnd());
        ahead.reduce(|last, next| if native::is_in_front(last, next) { next } else { last })
    }

    /// Goes back behind the surfaces that belong in front, if it is before one of them.
    fn stay_behind(&self) {
        let Some(stage) = self.stage.upgrade() else { return };
        let mut others = stage.all().into_iter().filter(|s| s.layer > self.layer && s.is_visible());
        if others.any(|s| native::is_in_front(self.hwnd(), s.hwnd())) {
            self.place(Some(self.above(&stage)), false);
        }
    }

    fn set_active(&self, is_active: bool) {
        if self.is_active.replace(is_active) && !is_active {
            let all = self.deactivated.borrow().clone();
            all.iter().for_each(|d| d());
        }
    }

    fn remember(&self, stage: &WindowStage) {
        let front = native::in_front().unwrap_or_default();
        if !stage.is_ours(front) {
            stage.previous.set(front);
        }
    }
}

impl Surface for ScreenSurface {
    fn host(&self) -> &Rc<Host> {
        &self.host
    }
    fn is_visible(&self) -> bool {
        self.host.window().is_some_and(|w| w.is_visible())
    }
    fn bounds(&self) -> PixelRect {
        self.bounds.get()
    }

    fn show(&self, bounds: PixelRect) {
        let Some(stage) = self.stage.upgrade() else { return };
        let was_visible = self.is_visible();
        if was_visible && bounds == self.bounds.get() && !self.is_misplaced.get() {
            return;
        }
        self.bounds.set(bounds);
        self.host.place(bounds, monitor_at(&stage.monitors(), bounds.center()).scale);
        if was_visible {
            // The picture first: with it the window takes its new size and place in one go.
            self.host.update();
            self.place(None, false);
        } else {
            self.place(Some(self.above(&stage)), false);
            self.host.show();
        }
    }

    fn hide(&self) {
        self.stop_trying();
        if self.is_visible() {
            self.release_focus();
            self.host.hide();
            // Windows does not say so when it has no other window to make active.
            self.host.set_active(false);
            self.set_active(false);
        }
    }

    fn release_focus(&self) {
        let Some(stage) = self.stage.upgrade() else { return };
        if native::in_front() == Some(self.hwnd()) {
            native::give_focus(stage.previous.get());
        }
    }

    fn activate(&self) -> bool {
        let Some(stage) = self.stage.upgrade() else { return false };
        self.remember(&stage);
        native::take_focus(self.hwnd(), stage.previous.get())
    }
    fn is_active(&self) -> bool {
        self.is_active.get()
    }
    fn keep_app_in_front(&self, keep: bool) {
        self.keeps_app_in_front.set(keep);
    }
    fn on_deactivated(&self, listener: Rc<dyn Fn()>) {
        self.deactivated.borrow_mut().push(listener);
    }
    fn on_put_away(&self, listener: Rc<dyn Fn()>) {
        self.put_away.borrow_mut().push(listener);
    }
}
