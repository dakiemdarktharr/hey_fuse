//! Brings a tree of elements, a window and the user together.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use fuse_contracts::{PixelPoint, PixelRect};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

use crate::element::*;
use crate::events::*;
use crate::geometry::*;
use crate::paint::*;
use crate::timing::{Timer, after, later};
use crate::window::{Handler, Window};

type Hook = Rc<dyn Fn(u32, WPARAM, LPARAM) -> Option<LRESULT>>;

/// How long the pointer rests on something before its tip comes, as in the rest of Windows' own programs.
const TIP_AFTER: Duration = Duration::from_secs(1);

/// A window with a tree in it. Without a window, as in tests, it works the same and is drawn only when asked.
pub struct Host {
    me: Weak<Host>,
    window: Option<Rc<Window>>,
    root: El,
    size: Cell<Size>,
    scale: Cell<f64>,

    needs_layout: Cell<bool>,
    dirty: Cell<Option<Rect>>,
    is_asked: Cell<bool>,
    /// Windows did not take the last picture.
    is_refused: Cell<bool>,

    pointer: Cell<Option<Point>>,
    under: RefCell<Vec<El>>,
    captured: RefCell<Option<El>>,
    /// The thing being pressed, by the mouse or by Space.
    pressing: RefCell<Option<El>>,
    focus: RefCell<Option<El>>,
    is_active: Cell<bool>,
    keyboard: Cell<bool>,
    last_press: Cell<(u32, Point, u32)>,
    high_surrogate: Cell<u16>,
    hook: RefCell<Option<Hook>>,
    laid_out: RefCell<Option<Rc<dyn Fn()>>>,
    is_telling: Cell<bool>,
    /// What has the tip that is showing or on its way.
    tipped: RefCell<Option<El>>,
    tip_timer: RefCell<Option<Timer>>,
    tip: RefCell<Option<Rc<Host>>>,
    /// Stands in for an input method that is told to finish its word.
    #[cfg(test)]
    finish_word: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Host {
    /// On the real desktop, hidden until [`Self::show`].
    pub fn on_screen(root: El, extra: WINDOW_EX_STYLE) -> Result<Rc<Self>> {
        Ok(Self::in_window(root, Window::new(extra)?))
    }
    pub(crate) fn in_window(root: El, window: Rc<Window>) -> Rc<Self> {
        let host = Self::make(root, Some(window.clone()));
        window.set_handler(Rc::new(Ear(Rc::downgrade(&host))));
        host
    }

    /// Without a window.
    pub fn off_screen(root: El, size: Size, scale: f64) -> Rc<Self> {
        let host = Self::make(root, None);
        host.size.set(size);
        host.scale.set(scale);
        host.ask_layout();
        host
    }

    fn make(root: El, window: Option<Rc<Window>>) -> Rc<Self> {
        let host = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            window,
            root: root.clone(),
            size: Cell::default(),
            scale: Cell::new(1.0),
            needs_layout: Cell::new(true),
            dirty: Cell::default(),
            is_asked: Cell::default(),
            is_refused: Cell::default(),
            pointer: Cell::default(),
            under: RefCell::default(),
            captured: RefCell::default(),
            pressing: RefCell::default(),
            focus: RefCell::default(),
            is_active: Cell::default(),
            keyboard: Cell::default(),
            last_press: Cell::default(),
            high_surrogate: Cell::default(),
            hook: RefCell::default(),
            laid_out: RefCell::default(),
            is_telling: Cell::default(),
            tipped: RefCell::default(),
            tip_timer: RefCell::default(),
            tip: RefCell::default(),
            #[cfg(test)]
            finish_word: RefCell::default(),
        });
        root.set_host(&host);
        host
    }

    pub fn root(&self) -> &El {
        &self.root
    }
    pub fn window(&self) -> Option<&Rc<Window>> {
        self.window.as_ref()
    }
    pub fn size(&self) -> Size {
        self.size.get()
    }
    pub fn scale(&self) -> f64 {
        self.scale.get()
    }
    /// Hears every message first; Some answers it.
    pub fn set_hook(&self, hook: impl Fn(u32, WPARAM, LPARAM) -> Option<LRESULT> + 'static) {
        *self.hook.borrow_mut() = Some(Rc::new(hook));
    }

    /// The size and scale of what is shown. The window itself is moved by whoever keeps the windows in order.
    pub fn place(&self, bounds: PixelRect, scale: f64) {
        if let Some(window) = &self.window {
            window.place(bounds, scale);
        }
        let size = Size::new(bounds.width as f64 / scale, bounds.height as f64 / scale);
        if self.size.replace(size) != size || self.scale.replace(scale) != scale {
            self.scale.set(scale);
            self.root.invalidate_layout();
            self.dirty.set(Some(Rect::at(Point::default(), size)));
        }
    }

    pub(crate) fn ask_layout(&self) {
        self.needs_layout.set(true);
        self.ask_frame();
    }
    pub(crate) fn ask_paint(&self, part: Rect) {
        if !part.is_empty() {
            self.dirty.set(Some(self.dirty.get().unwrap_or_default().union(part)));
            self.ask_frame();
        }
    }
    fn ask_frame(&self) {
        if !self.is_asked.replace(true) {
            let me = self.me.clone();
            later(move || {
                if let Some(me) = me.upgrade() {
                    me.update();
                }
            });
        }
    }

    /// Lays out and draws whatever changed, now instead of after this message.
    pub fn update(&self) {
        self.is_asked.set(false);
        self.lay_out();
        if let Some(window) = &self.window
            && window.is_visible()
            && let Some(part) = self.dirty.take()
        {
            window.invalidate(part);
            let done = window.flush();
            // Said once and not for every frame of a motion.
            let is_known = self.is_refused.replace(done.is_err());
            if let Err(error) = done {
                // Windows refuses on the lock screen or while a display changes. The next change draws everything.
                window.forget_picture();
                self.dirty.set(None);
                if !is_known {
                    crate::note(format!("Windows did not take the picture of a window: {error}"));
                }
            }
        }
    }
    pub fn lay_out(&self) {
        while self.needs_layout.get() {
            self.settle();
            let told = self.laid_out.borrow().clone();
            let Some(told) = told.filter(|_| !self.is_telling.replace(true)) else { return };
            told();
            self.is_telling.set(false);
        }
    }
    /// Called each time something was laid out, before it is drawn, so that whoever asks can fit the window to it. What it changes is laid
    /// out too, and heard of again: it must come to rest.
    pub fn on_laid_out(&self, told: impl Fn() + 'static) {
        *self.laid_out.borrow_mut() = Some(Rc::new(told));
    }
    fn settle(&self) {
        // Laying out may change something that needs laying out again, but never forever.
        for _ in 0..4 {
            if !self.needs_layout.replace(false) {
                break;
            }
            let size = self.size.get();
            self.root.measure(size);
            self.root.arrange(Rect::at(Point::default(), size));
            if let Some(at) = self.pointer.get()
                && self.captured.borrow().is_none()
            {
                // What moved under a resting mouse is under it now.
                self.set_under(at);
            }
        }
    }

    /// Shows it in its place without taking the keyboard. The first picture is ready before it appears.
    pub fn show(&self) {
        self.lay_out();
        if let Some(window) = &self.window {
            window.invalidate_all();
            if let Err(error) = window.flush() {
                crate::note(format!("Windows did not take the first picture of a window: {error}"));
            }
            // SAFETY: a window of ours.
            let _ = unsafe { ShowWindow(window.hwnd(), SW_SHOWNOACTIVATE) };
        }
        self.dirty.set(None);
    }
    /// Its picture is let go; a hidden window costs next to nothing.
    pub fn hide(&self) {
        self.pointer_left();
        self.set_capture(None);
        if let Some(window) = &self.window {
            // SAFETY: a window of ours.
            let _ = unsafe { ShowWindow(window.hwnd(), SW_HIDE) };
            window.forget_picture();
        }
    }

    /// Its picture now, in pixels.
    pub fn snapshot(&self) -> Result<Surface> {
        self.lay_out();
        let (size, scale) = (self.size.get(), self.scale.get());
        picture((size.w * scale).round() as i32, (size.h * scale).round() as i32, scale, |c| self.root.paint(c))
    }

    /// An element left the tree, was hidden or was switched off: nothing may still be going on with it or in it.
    pub(crate) fn left(&self, gone: &El) {
        let is_in = |e: &El| e.ancestors().any(|a| a == *gone);
        if self.captured.borrow().as_ref().is_some_and(is_in) {
            self.set_capture(None);
        }
        let pressed = self.pressing.borrow_mut().take_if(|e| is_in(e));
        if let Some(e) = pressed {
            e.set_pressed(false);
        }
        if self.focus.borrow().as_ref().is_some_and(is_in) {
            self.set_focus(None);
        }
        let out: Vec<_> = self.under.borrow_mut().extract_if(.., |e| is_in(e)).collect();
        for e in out {
            e.set_hovered(false);
            e.tell(&Event::Leave);
        }
    }

    // The mouse.

    fn set_under(&self, at: Point) {
        let new: Vec<El> = self.root.element_at(at).map(|e| e.ancestors().collect()).unwrap_or_default();
        let old = self.under.replace(new.clone());
        if old == new {
            return;
        }
        for e in old.iter().filter(|e| !new.contains(e)) {
            e.set_hovered(false);
            e.tell(&Event::Leave);
        }
        for e in new.iter().rev().filter(|e| !old.contains(e)) {
            e.set_hovered(true);
            e.tell(&Event::Enter);
        }
        self.wait_for_tip(new.into_iter().find(|e| e.get_tip().is_some()));
    }

    fn wait_for_tip(&self, over: Option<El>) {
        if *self.tipped.borrow() == over {
            return;
        }
        self.drop_tip();
        if over.is_none() {
            return;
        }
        *self.tipped.borrow_mut() = over;
        let me = self.me.clone();
        *self.tip_timer.borrow_mut() = Some(after(TIP_AFTER, move || {
            if let Some(me) = me.upgrade() {
                me.show_tip();
            }
        }));
    }
    fn drop_tip(&self) {
        *self.tip_timer.borrow_mut() = None;
        *self.tip.borrow_mut() = None;
        *self.tipped.borrow_mut() = None;
    }
    fn show_tip(&self) {
        let make = self.tipped.borrow().as_ref().and_then(El::get_tip);
        let (Some(make), Some(at)) = (make, self.pointer.get()) else { return };
        let card = make();
        // Room for its shadow and for text that is a hair wider than it says.
        let size = card.measure(Size::new(f64::INFINITY, f64::INFINITY));
        let Some(window) = &self.window else {
            *self.tip.borrow_mut() = Some(Self::off_screen(card, size, self.scale.get()));
            return;
        };
        let Ok(tip) = Self::on_screen(card, WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW) else { return };
        let scale = self.scale.get();
        let mut own = RECT::default();
        // SAFETY: windows of ours, and the results live through the calls.
        unsafe {
            let _ = GetWindowRect(window.hwnd(), &mut own);
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let (w, h) = ((size.w * scale).ceil() as i32, (size.h * scale).ceil() as i32);
            let (px, py) = (own.left + (at.x * scale) as i32, own.top + (at.y * scale) as i32);
            let on = MonitorFromPoint(POINT { x: px, y: py }, MONITOR_DEFAULTTONEAREST);
            let (mut x, mut y) = (px, py + (20.0 * scale) as i32);
            if GetMonitorInfoW(on, &mut m).as_bool() {
                x = x.min(m.rcWork.right - w).max(m.rcWork.left);
                if y + h > m.rcWork.bottom {
                    y = py - h - (4.0 * scale) as i32;
                }
            }
            tip.place(PixelRect::new(x, y, w, h), scale);
            tip.show();
            let _ = SetWindowPos(tip.window.as_ref().expect("made on the screen").hwnd(), Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
        *self.tip.borrow_mut() = Some(tip);
    }
    /// The card of what the pointer rests on, while it shows.
    pub fn tip(&self) -> Option<El> {
        self.tip.borrow().as_ref().map(|t| t.root.clone())
    }
    /// What the mouse is on, front-most first, then all it is in.
    pub fn under_pointer(&self) -> Vec<El> {
        self.under.borrow().clone()
    }
    pub fn pointer(&self) -> Option<Point> {
        self.pointer.get()
    }
    fn target(&self) -> Option<El> {
        self.captured.borrow().clone().or_else(|| self.under.borrow().first().cloned())
    }
    pub(crate) fn cancel_press(&self, e: &El) {
        let is_its = self.pressing.borrow().as_ref() == Some(e);
        if is_its {
            *self.pressing.borrow_mut() = None;
            e.set_pressed(false);
            e.release_capture();
        }
    }
    /// A button held with Space is let go without being pressed when the keyboard leaves it.
    fn forget_key_press(&self) {
        if self.captured.borrow().is_some() {
            return;
        }
        let held = self.pressing.borrow_mut().take();
        if let Some(e) = held {
            e.set_pressed(false);
        }
    }
    pub(crate) fn has_capture(&self, e: &El) -> bool {
        self.captured.borrow().as_ref() == Some(e)
    }
    pub(crate) fn set_capture(&self, to: Option<&El>) {
        let before = self.captured.replace(to.cloned());
        if let Some(window) = &self.window {
            // SAFETY: plain calls about a window of ours.
            unsafe {
                if to.is_some() {
                    SetCapture(window.hwnd());
                } else if before.is_some() && GetCapture() == window.hwnd() {
                    let _ = ReleaseCapture();
                }
            }
        }
        if let Some(e) = before.filter(|b| Some(b) != to) {
            e.tell(&Event::CaptureLost);
        }
        if to.is_none()
            && let Some(at) = self.pointer.get()
        {
            self.set_under(at);
        }
    }

    pub fn pointer_moved(&self, at: Point, mods: Mods) {
        self.lay_out();
        let is_same = self.pointer.replace(Some(at)) == Some(at);
        if self.captured.borrow().is_none() {
            self.set_under(at);
        }
        // A press slides off and back on.
        if let Some(e) = self.pressing.borrow().clone() {
            e.set_pressed(self.is_over(&e, at));
        }
        // Windows says so again when a window appears under a resting mouse.
        if !is_same && let Some(e) = self.target() {
            e.send(&Event::Move { at, mods });
        }
    }
    fn is_over(&self, e: &El, at: Point) -> bool {
        self.root.element_at(at).is_some_and(|hit| hit.ancestors().any(|a| a == *e))
    }
    pub fn pointer_left(&self) {
        self.drop_tip();
        self.pointer.set(None);
        for e in self.under.take() {
            e.set_hovered(false);
            e.tell(&Event::Leave);
        }
    }
    pub fn pointer_down(&self, at: Point, button: Button, clicks: u32, mods: Mods) {
        self.pointer_moved(at, mods);
        // Pressed, it has said enough. It comes back when the pointer does.
        *self.tip_timer.borrow_mut() = None;
        *self.tip.borrow_mut() = None;
        self.set_keyboard(false);
        let Some(hit) = self.target() else { return };
        // The keyboard goes to the nearest thing that takes it; a click on bare paper leaves it where it was.
        if let Some(e) = hit.ancestors().find(|e| e.is_focusable() && e.takes_click_focus()) {
            self.set_focus(Some(&e));
        }
        let is_left = button == Button::Left;
        let pressed = hit.ancestors().find(|e| e.click_action().is_some()).filter(|e| is_left && e.is_enabled());
        if hit.send_until(pressed.as_ref(), &Event::Down { at, button, clicks, mods }) {
            return;
        }
        if let Some(e) = pressed {
            self.set_capture(Some(&e));
            e.set_pressed(true);
            *self.pressing.borrow_mut() = Some(e);
        }
    }
    pub fn pointer_up(&self, at: Point, button: Button, mods: Mods) {
        self.pointer_moved(at, mods);
        let target = self.target();
        let pressed = if button == Button::Left { self.pressing.borrow_mut().take() } else { None };
        if let Some(e) = &pressed {
            e.set_pressed(false);
            self.set_capture(None);
        }
        if let Some(e) = target {
            e.send_until(pressed.as_ref(), &Event::Up { at, button, mods });
        }
        if let Some(e) = pressed.filter(|e| self.is_over(e, at)) {
            e.press();
        }
    }
    pub fn wheel(&self, at: Point, by: f64, mods: Mods) {
        self.pointer_moved(at, mods);
        if let Some(e) = self.target() {
            e.send(&Event::Wheel { at, by, mods });
        }
    }
    /// Files dragged over the window: told to what is under them. False when nothing there wants them.
    pub fn drag(&self, at: Point, event: Event) -> bool {
        self.lay_out();
        self.root.element_at(at).is_some_and(|e| e.send(&event))
    }

    // The keyboard.

    pub fn focused(&self) -> Option<El> {
        self.focus.borrow().clone()
    }
    pub fn is_keyboard_in_use(&self) -> bool {
        self.keyboard.get()
    }
    fn set_keyboard(&self, used: bool) {
        if self.keyboard.replace(used) != used
            && let Some(e) = self.focused()
        {
            e.invalidate_paint();
        }
    }
    pub fn set_focus(&self, to: Option<&El>) {
        if self.focus.borrow().as_ref() == to {
            return;
        }
        self.forget_key_press();
        // While the box being left still has the keyboard, so the word goes there.
        self.commit_composition();
        let before = self.focus.replace(to.cloned());
        if let Some(e) = before {
            e.set_focused(false);
            e.send(&Event::Blurred);
        }
        // Whoever heard that may have moved it on already.
        if let Some(e) = to.filter(|e| self.focus.borrow().as_ref() == Some(e)) {
            e.set_focused(self.is_active.get() || self.window.is_none());
            if e.is_focused() {
                e.send(&Event::Focused);
            }
        }
    }
    /// The next or previous thing Tab stops at, round and round.
    pub fn move_focus(&self, back: bool) {
        self.lay_out();
        let stops: Vec<El> = self.root.descendants().into_iter().filter(|e| e.is_focusable() && e.is_tab_stop() && e.is_shown()).collect();
        if stops.is_empty() {
            return;
        }
        let now = self.focused().and_then(|f| stops.iter().position(|e| *e == f));
        let next = match (now, back) {
            (None, false) => 0,
            (None, true) => stops.len() - 1,
            (Some(i), false) => (i + 1) % stops.len(),
            (Some(i), true) => (i + stops.len() - 1) % stops.len(),
        };
        self.set_focus(Some(&stops[next]));
        stops[next].scroll_into_view();
    }
    fn key_target(&self) -> El {
        self.focused().unwrap_or_else(|| self.root.clone())
    }
    /// True when something here used the key.
    pub fn key_down(&self, key: Key, mods: Mods, is_repeat: bool) -> bool {
        self.set_keyboard(true);
        let target = self.key_target();
        if target.send(&Event::KeyDown { key, mods, is_repeat }) {
            return true;
        }
        if key == Key::TAB && !mods.ctrl && !mods.alt {
            self.move_focus(mods.shift);
            return true;
        }
        let is_plain = !mods.ctrl && !mods.alt;
        if is_plain && target.click_action().is_some() && target.is_enabled() {
            if key == Key::ENTER {
                if !is_repeat {
                    target.press();
                }
                return true;
            }
            if key == Key::SPACE {
                target.set_pressed(true);
                *self.pressing.borrow_mut() = Some(target);
                return true;
            }
        }
        false
    }
    pub fn key_up(&self, key: Key, mods: Mods) -> bool {
        if key == Key::SPACE
            && self.captured.borrow().is_none()
            && let Some(e) = self.pressing.borrow_mut().take()
        {
            e.set_pressed(false);
            later(move || e.press());
            return true;
        }
        self.key_target().send(&Event::KeyUp { key, mods })
    }
    pub fn text(&self, text: &str) {
        self.key_target().send(&Event::Text(text.into()));
    }
    /// The window got or lost the keyboard.
    pub fn set_active(&self, active: bool) {
        if self.is_active.replace(active) == active {
            return;
        }
        if !active {
            self.forget_key_press();
        }
        if let Some(e) = self.focused() {
            e.set_focused(active);
            e.send(if active { &Event::Focused } else { &Event::Blurred });
        }
    }
    pub fn is_active(&self) -> bool {
        self.is_active.get()
    }

    fn with_ime<R>(&self, f: impl FnOnce(HIMC) -> R) -> Option<R> {
        let hwnd = self.window.as_ref()?.hwnd();
        // SAFETY: the context is given back before this returns.
        unsafe {
            let context = ImmGetContext(hwnd);
            if context.is_invalid() {
                return None;
            }
            let answer = f(context);
            let _ = ImmReleaseContext(hwnd, context);
            Some(answer)
        }
    }
    /// What an input method had begun goes into the box that has the keyboard.
    pub(crate) fn commit_composition(&self) {
        #[cfg(test)]
        {
            let finish_word = self.finish_word.borrow().clone();
            if let Some(finish_word) = finish_word {
                finish_word();
            }
        }
        // SAFETY: a context of our own window.
        self.with_ime(|c| unsafe {
            let _ = ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
        });
    }
    /// Where the caret is, in the window's units, so an input method shows its list beside it.
    pub fn set_caret(&self, caret: Rect) {
        let s = self.scale.get();
        let at = POINT { x: (caret.x * s) as i32, y: (caret.bottom() * s) as i32 };
        let area = RECT { left: at.x, top: (caret.y * s) as i32, right: at.x + 1, bottom: at.y };
        // SAFETY: a context of our own window; the forms live through the calls.
        self.with_ime(|c| unsafe {
            let _ = ImmSetCompositionWindow(
                c,
                &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: POINT { x: at.x, y: area.top }, rcArea: area },
            );
            let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: at, rcArea: area });
        });
    }

    fn composition(&self, flags: u32) {
        let read = |c: HIMC, what: IME_COMPOSITION_STRING| {
            // SAFETY: first asked for the length in bytes, then given that much room.
            unsafe {
                let bytes = ImmGetCompositionStringW(c, what, None, 0).max(0) as u32;
                let mut text = vec![0u16; bytes as usize / 2];
                ImmGetCompositionStringW(c, what, Some(text.as_mut_ptr().cast()), bytes);
                String::from_utf16_lossy(&text)
            }
        };
        let Some((done, open)) = self.with_ime(|c| {
            let done = (flags & GCS_RESULTSTR.0 != 0).then(|| read(c, GCS_RESULTSTR));
            let open = (flags & GCS_COMPSTR.0 != 0).then(|| {
                // SAFETY: this one answers with the number itself.
                let caret = unsafe { ImmGetCompositionStringW(c, GCS_CURSORPOS, None, 0) }.max(0) as u32;
                (read(c, GCS_COMPSTR), caret & 0xFFFF)
            });
            (done, open)
        }) else {
            return;
        };
        if let Some(text) = done {
            self.key_target().send(&Event::Composing { text: String::new(), caret: 0 });
            self.text(&text);
        }
        if let Some((text, caret)) = open {
            self.key_target().send(&Event::Composing { text, caret });
        }
    }

    fn message(&self, window: &Rc<Window>, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let hook = self.hook.borrow().clone();
        if let Some(answer) = hook.and_then(|h| h(message, w, l)) {
            return Some(answer);
        }
        let place = || PixelPoint::new(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        let s = self.scale.get();
        // Mouse messages come in the window's own pixels.
        let at = || pt(place().x as f64 / s, place().y as f64 / s);
        let done = Some(LRESULT(0));
        match message {
            WM_MOUSEMOVE => {
                if self.pointer.get().is_none() {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: window.hwnd(),
                        dwHoverTime: 0,
                    };
                    // SAFETY: the structure lives through the call.
                    let _ = unsafe { TrackMouseEvent(&mut track) };
                }
                self.pointer_moved(at(), mods());
                done
            }
            WM_MOUSELEAVE => {
                if self.captured.borrow().is_none() {
                    self.pointer_left();
                } else {
                    self.pointer.set(None);
                }
                done
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                let button = match message {
                    WM_LBUTTONDOWN => Button::Left,
                    WM_RBUTTONDOWN => Button::Right,
                    _ => Button::Middle,
                };
                self.pointer_down(at(), button, self.count_press(at(), message), mods());
                done
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                let button = match message {
                    WM_LBUTTONUP => Button::Left,
                    WM_RBUTTONUP => Button::Right,
                    _ => Button::Middle,
                };
                self.pointer_up(at(), button, mods());
                done
            }
            WM_MOUSEWHEEL => {
                // The one mouse message that comes in screen pixels.
                self.wheel(window.to_units(place()), (w.0 >> 16) as i16 as f64 / WHEEL_DELTA as f64, mods());
                done
            }
            WM_CAPTURECHANGED => {
                let taken = self.captured.borrow_mut().take();
                if let Some(e) = taken {
                    if let Some(p) = self.pressing.borrow_mut().take() {
                        p.set_pressed(false);
                    }
                    e.tell(&Event::CaptureLost);
                }
                done
            }
            WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => {
                let e = self.target();
                let cursor = e.and_then(|e| e.ancestors().find_map(|e| e.own_cursor())).unwrap_or_default();
                set_cursor(cursor);
                Some(LRESULT(1))
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let used = self.key_down(Key(w.0 as u16), mods(), l.0 >> 30 & 1 == 1);
                // Alt+F4 and the like stay Windows' own.
                (used || message == WM_KEYDOWN).then_some(LRESULT(0))
            }
            WM_KEYUP => {
                self.key_up(Key(w.0 as u16), mods());
                done
            }
            WM_CHAR => {
                self.char(w.0 as u16);
                done
            }
            // The composition is drawn in the box itself, so Windows' own little window stays away.
            WM_IME_SETCONTEXT => {
                // SAFETY: what Windows sent, without the flag for its window.
                Some(unsafe { DefWindowProcW(window.hwnd(), message, w, LPARAM(l.0 & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))) })
            }
            WM_IME_STARTCOMPOSITION => done,
            WM_IME_COMPOSITION => {
                self.composition(l.0 as u32);
                done
            }
            WM_IME_ENDCOMPOSITION => {
                self.key_target().send(&Event::Composing { text: String::new(), caret: 0 });
                done
            }
            WM_SETFOCUS => {
                self.set_active(true);
                done
            }
            WM_KILLFOCUS => {
                self.set_active(false);
                done
            }
            _ => None,
        }
    }

    fn count_press(&self, at: Point, message: u32) -> u32 {
        // SAFETY: plain questions.
        let (now, time, w, h) =
            unsafe { (GetMessageTime() as u32, GetDoubleClickTime(), GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK)) };
        let s = self.scale.get();
        let near = Size::new(w as f64 / 2.0 / s, h as f64 / 2.0 / s);
        let press = next_press(self.last_press.get(), (now, at), message == WM_LBUTTONDOWN, (time, near));
        self.last_press.set(press);
        press.2.max(1)
    }

    /// One UTF-16 unit from the keyboard. Characters outside the basic plane come in two.
    fn char(&self, unit: u16) {
        match unit {
            0xD800..=0xDBFF => self.high_surrogate.set(unit),
            0xDC00..=0xDFFF => {
                let high = self.high_surrogate.take();
                if let Ok(text) = String::from_utf16(&[high, unit]) {
                    self.text(&text);
                }
            }
            0..0x20 | 0x7F => {}
            _ => {
                if let Some(c) = char::from_u32(unit as u32) {
                    self.text(c.encode_utf8(&mut [0; 4]));
                }
            }
        }
    }
}

/// When and where this press was, and which of the left button's presses in a row it is: 0 for another button, so the next left one is a
/// first one again. `most`: how much later and how far away the next one may be.
fn next_press(last: (u32, Point, u32), (now, at): (u32, Point), is_left: bool, most: (u32, Size)) -> (u32, Point, u32) {
    let ((then, place, count), (time, near)) = (last, most);
    let d = at - place;
    let is_again = count > 0 && now.wrapping_sub(then) <= time && d.x.abs() <= near.w && d.y.abs() <= near.h;
    let count = match is_left {
        true if is_again => count + 1,
        true => 1,
        false => 0,
    };
    (now, at, count)
}

/// The keys held down now.
pub fn mods() -> Mods {
    // SAFETY: plain questions.
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    Mods { ctrl: down(VK_CONTROL), shift: down(VK_SHIFT), alt: down(VK_MENU) }
}

fn set_cursor(cursor: Cursor) {
    let id = match cursor {
        Cursor::Arrow => IDC_ARROW,
        Cursor::Hand => IDC_HAND,
        Cursor::Text => IDC_IBEAM,
        Cursor::Cross => IDC_CROSS,
        Cursor::Move => IDC_SIZEALL,
        Cursor::SizeWidth => IDC_SIZEWE,
        Cursor::SizeHeight => IDC_SIZENS,
        Cursor::SizeDown => IDC_SIZENWSE,
        Cursor::SizeUp => IDC_SIZENESW,
        Cursor::None => {
            // SAFETY: no cursor is a valid cursor.
            unsafe { SetCursor(None) };
            return;
        }
    };
    // SAFETY: Windows' own cursors are shared and never freed.
    unsafe { SetCursor(LoadCursorW(None, id).ok()) };
}

struct Ear(Weak<Host>);

impl Handler for Ear {
    fn message(&self, window: &Rc<Window>, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        self.0.upgrade().and_then(|h| h.message(window, message, w, l))
    }
    fn paint(&self, canvas: &mut Canvas) {
        if let Some(host) = self.0.upgrade() {
            host.root.paint(canvas);
        }
    }
}

impl El {
    fn set_host(&self, host: &Rc<Host>) {
        *self.node().host.borrow_mut() = Rc::downgrade(host);
    }
    fn set_hovered(&self, v: bool) {
        if self.node().hovered.replace(v) != v {
            self.invalidate_paint();
        }
    }
    fn set_pressed(&self, v: bool) {
        if self.node().pressed.replace(v) != v {
            self.invalidate_paint();
        }
    }
    fn set_focused(&self, v: bool) {
        if self.node().focused.replace(v) != v {
            self.invalidate_paint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Input, input};
    use crate::layout::column;
    use crate::text::Font;
    use crate::timing::stop_the_clock;

    fn said(e: &El) -> String {
        e.widget::<Input>().unwrap().text()
    }

    /// Two boxes, the first with the keyboard and these words, and an input method that has "hơn" half typed there.
    fn composing(words: &str) -> (Rc<Host>, El, El) {
        stop_the_clock();
        let new = || input(Font { family: "Segoe UI".into(), size: 14.0, weight: 400, italic: false }, Color::BLACK);
        let (a, b) = (new(), new());
        let host = Host::off_screen(column(10.0, [a.clone(), b.clone()]), Size::new(200.0, 100.0), 1.0);
        host.lay_out();
        a.focus();
        host.text(words);
        a.send(&Event::Composing { text: "hơn".into(), caret: 3 });
        let (me, is_open) = (Rc::downgrade(&host), Cell::new(true));
        *host.finish_word.borrow_mut() = Some(Rc::new(move || {
            if let Some(host) = me.upgrade().filter(|_| is_open.take()) {
                host.key_target().send(&Event::Composing { text: String::new(), caret: 0 });
                host.text("hơn");
            }
        }));
        (host, a, b)
    }

    #[test]
    fn a_half_typed_word_stays_in_the_box_that_is_left() {
        let (_host, a, b) = composing("chữ to ");
        b.focus();
        assert_eq!((said(&a), said(&b)), ("chữ to hơn".to_owned(), String::new()));
    }

    #[test]
    fn a_click_in_the_same_box_leaves_a_half_typed_word_where_it_was() {
        let (host, a, _) = composing("chữ to ");
        host.pointer_down(pt(0.0, 5.0), Button::Left, 1, Mods::default());
        host.pointer_up(pt(0.0, 5.0), Button::Left, Mods::default());
        assert_eq!(said(&a), "chữ to hơn");
        host.text("x");
        assert_eq!(said(&a), "xchữ to hơn");
    }

    #[test]
    fn only_presses_of_the_left_button_make_a_double_click() {
        let most = (500, Size::new(2.0, 2.0));
        let at = pt(10.0, 10.0);
        let right = next_press((0, Point::default(), 0), (1000, at), false, most);
        let first = next_press(right, (1100, at), true, most);
        let second = next_press(first, (1200, at + pt(1.0, 1.0)), true, most);
        assert_eq!((first.2, second.2), (1, 2));
        // Too late, and too far away.
        assert_eq!(next_press(first, (1700, at), true, most).2, 1);
        assert_eq!(next_press(first, (1200, at + pt(3.0, 0.0)), true, most).2, 1);
    }
}
