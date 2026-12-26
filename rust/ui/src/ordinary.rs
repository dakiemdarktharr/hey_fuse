//! Windows like any other program's: they lie among the user's own, stand in the taskbar, and can be put away, moved and resized. Their
//! whole face is drawn by Fuse; Windows keeps their shadow, their round corners and Alt+F4.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fuse_contracts::{PixelPoint, PixelRect};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

use crate::element::El;
use crate::geometry::*;
use crate::host::Host;
use crate::window::Window;

/// What Windows is told about it. Sizes are in units.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// In the taskbar and for screen readers.
    pub title: String,
    /// This much at the top drags the window, except what can be pressed there.
    pub caption: f64,
    /// This much at each edge resizes it. None: its size is its own, and it cannot fill the screen.
    pub border: Option<f64>,
    pub least: Size,
}

type Told = Rc<dyn Fn()>;
type ToldWhich = Rc<dyn Fn(bool)>;

pub struct Ordinary {
    host: Rc<Host>,
    frame: Frame,
    scale: Cell<f64>,
    is_open: Cell<bool>,
    is_minimized: Cell<bool>,
    /// Set while Fuse itself moves it: it then knows better than Windows how large it should be.
    is_placing: Cell<bool>,
    closed: RefCell<Option<Told>>,
    moved: RefCell<Option<Told>>,
    activated: RefCell<Option<ToldWhich>>,
}

impl Ordinary {
    /// On the real desktop, hidden until [`Self::show`].
    pub fn on_screen(root: El, frame: Frame) -> Result<Rc<Self>> {
        let title = HSTRING::from(frame.title.as_str());
        let sized = if frame.border.is_some() { WS_THICKFRAME | WS_MAXIMIZEBOX } else { WINDOW_STYLE(0) };
        // With a caption in its style Windows gives it a shadow, round corners and its movements. The caption itself is never drawn.
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN | sized;
        let window = Window::create(WS_EX_APPWINDOW, style, windows::core::PCWSTR(title.as_ptr()))?;
        let hwnd = window.hwnd();
        let me = Self::make(Host::in_window(root, window), frame);
        // SAFETY: a window of ours, and everything pointed at lives through the calls.
        unsafe {
            // One pixel of Windows' own frame behind ours is what makes it draw the shadow.
            DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: 1, cxRightWidth: 1, cyTopHeight: 1, cyBottomHeight: 1 })?;
            // Windows 10 has square corners and refuses.
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const round).cast(),
                size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
            wear_own_icon(hwnd);
            me.scale.set(GetDpiForWindow(hwnd).max(96) as f64 / 96.0);
        }
        let weak = Rc::downgrade(&me);
        me.host.set_hook(move |message, w, l| weak.upgrade()?.message(hwnd, message, w, l));
        // Windows asked for the shape before the hook was there.
        // SAFETY: as above.
        unsafe {
            SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)?;
        }
        Ok(me)
    }

    /// Without a window, for tests.
    pub fn off_screen(root: El, frame: Frame, scale: f64) -> Rc<Self> {
        let me = Self::make(Host::off_screen(root, Size::default(), scale), frame);
        me.scale.set(scale);
        me
    }

    fn make(host: Rc<Host>, frame: Frame) -> Rc<Self> {
        Rc::new(Self {
            host,
            frame,
            scale: Cell::new(1.0),
            is_open: Cell::new(true),
            is_minimized: Cell::default(),
            is_placing: Cell::default(),
            closed: RefCell::default(),
            moved: RefCell::default(),
            activated: RefCell::default(),
        })
    }

    pub fn host(&self) -> &Rc<Host> {
        &self.host
    }
    pub fn title(&self) -> &str {
        &self.frame.title
    }
    pub fn hwnd(&self) -> Option<HWND> {
        self.host.window().map(|w| w.hwnd())
    }
    pub fn scale(&self) -> f64 {
        self.scale.get()
    }
    /// Told once, when the user or Fuse closed it. The window is already out of sight.
    pub fn on_closed(&self, told: impl Fn() + 'static) {
        *self.closed.borrow_mut() = Some(Rc::new(told));
    }
    /// Told whenever it has another place or size.
    pub fn on_moved(&self, told: impl Fn() + 'static) {
        *self.moved.borrow_mut() = Some(Rc::new(told));
    }

    /// Told true when it becomes the window the user works in, and false when another does. For a window of another kind inside it, which
    /// Windows does not give the keyboard back to.
    pub fn on_activated(&self, told: impl Fn(bool) + 'static) {
        *self.activated.borrow_mut() = Some(Rc::new(told));
    }

    /// Where it is on the screen, in pixels.
    pub fn bounds(&self) -> Option<PixelRect> {
        let mut r = RECT::default();
        // SAFETY: a window of ours, and the result lives through the call.
        unsafe { GetWindowRect(self.hwnd()?, &mut r) }.ok()?;
        Some(PixelRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }

    pub fn place(&self, bounds: PixelRect, scale: f64) {
        self.scale.set(scale);
        let Some(hwnd) = self.hwnd() else {
            self.host.place(bounds, scale);
            return;
        };
        self.is_placing.set(true);
        // SAFETY: a window of ours.
        let placed = unsafe { SetWindowPos(hwnd, None, bounds.x, bounds.y, bounds.width, bounds.height, SWP_NOZORDER | SWP_NOACTIVATE) };
        self.is_placing.set(false);
        if let Err(error) = placed {
            crate::note(format!("Windows did not move a window: {error}"));
        }
        self.took_place(hwnd);
    }

    /// Exactly as large as what is in it, now and whenever that changes. Its top left stays where it is.
    pub fn keep_to_content(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.host.on_laid_out(move || {
            if let Some(me) = me.upgrade() {
                me.fit();
            }
        });
        self.fit();
    }
    fn fit(&self) {
        let (root, scale) = (self.host.root(), self.scale.get());
        let wanted = root.measure(Size::new(f64::INFINITY, f64::INFINITY));
        let (w, h) = ((wanted.w * scale).ceil() as i32, (wanted.h * scale).ceil() as i32);
        let now = self.host.size();
        if ((now.w * scale).round() as i32, (now.h * scale).round() as i32) == (w, h) {
            // It stays laid out for the size it has.
            root.measure(now);
            return;
        }
        let at = self.bounds().unwrap_or_default();
        self.place(PixelRect::new(at.x, at.y, w, h), scale);
    }

    /// The first picture is ready before it appears.
    pub fn show(&self) {
        let Some(hwnd) = self.hwnd() else {
            self.host.lay_out();
            return;
        };
        self.host.show();
        // SAFETY: a window of ours.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    }
    /// Brings it to the front and gives it the keyboard. Windows gives the keyboard only to who has it; when it stays elsewhere, the window
    /// must still not open under the one in front. On top for a moment, it stays the highest ordinary window.
    pub fn bring_forward(&self) {
        let Some(hwnd) = self.hwnd() else { return };
        let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: a window of ours.
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, still);
            let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, still);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    pub fn is_minimized(&self) -> bool {
        self.is_minimized.get()
    }
    pub fn minimize(&self) {
        self.is_minimized.set(true);
        if let Some(hwnd) = self.hwnd() {
            // SAFETY: a window of ours.
            let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
        }
    }
    pub fn restore(&self) {
        self.is_minimized.set(false);
        if let Some(hwnd) = self.hwnd() {
            // SAFETY: a window of ours.
            let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
        }
    }
    pub fn is_open(&self) -> bool {
        self.is_open.get()
    }
    /// Takes it away for good.
    pub fn close(&self) {
        if !self.is_open.replace(false) {
            return;
        }
        self.host.hide();
        let told = self.closed.borrow_mut().take();
        if let Some(told) = told {
            told();
        }
    }
    /// Lets the user move it with the button that is down now.
    pub fn drag(&self) {
        let Some(hwnd) = self.hwnd() else { return };
        // SAFETY: a window of ours. Windows moves it until the button is let go, and only then comes back.
        unsafe {
            let _ = ReleaseCapture();
            SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
        }
    }

    fn took_place(&self, hwnd: HWND) {
        let (mut inside, mut corner) = (RECT::default(), POINT::default());
        // SAFETY: a window of ours, and the results live through the calls.
        unsafe {
            if IsIconic(hwnd).as_bool() || GetClientRect(hwnd, &mut inside).is_err() {
                return;
            }
            let _ = ClientToScreen(hwnd, &mut corner);
        }
        if inside.right > 0 && inside.bottom > 0 {
            self.host.place(PixelRect::new(corner.x, corner.y, inside.right, inside.bottom), self.scale.get());
            let told = self.moved.borrow().clone();
            if let Some(told) = told {
                told();
            }
            // Now, not after this message: while the user pulls an edge there is no after.
            self.host.update();
        }
    }

    /// What a point of the window, in units, is to Windows.
    fn part_at(&self, at: Point, size: Size, is_filling: bool) -> u32 {
        if let Some(edge) = self.frame.border.filter(|_| !is_filling) {
            let (left, right) = (at.x < edge, at.x >= size.w - edge);
            let (top, bottom) = (at.y < edge, at.y >= size.h - edge);
            match (left, right, top, bottom) {
                (true, _, true, _) => return HTTOPLEFT,
                (_, true, true, _) => return HTTOPRIGHT,
                (true, _, _, true) => return HTBOTTOMLEFT,
                (_, true, _, true) => return HTBOTTOMRIGHT,
                (true, ..) => return HTLEFT,
                (_, true, ..) => return HTRIGHT,
                (_, _, true, _) => return HTTOP,
                (_, _, _, true) => return HTBOTTOM,
                _ => {}
            }
        }
        let is_for_pressing = || {
            let hit = self.host.root().element_at(at);
            hit.is_some_and(|e| e.ancestors().any(|a| a.click_action().is_some()))
        };
        if at.y < self.frame.caption && !is_for_pressing() { HTCAPTION } else { HTCLIENT }
    }

    fn message(&self, hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let done = Some(LRESULT(0));
        match message {
            // All of it is ours to draw on.
            WM_NCCALCSIZE if w.0 != 0 => {
                // SAFETY: Windows hands over this structure when asked this way, for as long as the message lasts.
                unsafe {
                    if IsZoomed(hwnd).as_bool() {
                        // A window that fills the screen sticks out by its frame, which must not take our edges with it.
                        let dpi = GetDpiForWindow(hwnd);
                        let edge = |which| GetSystemMetricsForDpi(which, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                        let (x, y) = (edge(SM_CXSIZEFRAME), edge(SM_CYSIZEFRAME));
                        let r = &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                        *r = RECT { left: r.left + x, top: r.top + y, right: r.right - x, bottom: r.bottom - y };
                    }
                }
                done
            }
            // Without the -1 Windows would draw its own bar over ours.
            // SAFETY: what Windows sent, for its own answer.
            WM_NCACTIVATE => Some(unsafe { DefWindowProcW(hwnd, message, w, LPARAM(-1)) }),
            WM_NCHITTEST => {
                let mut at = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
                // SAFETY: a window of ours, and the point lives through the call.
                let is_filling = unsafe {
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut at);
                    IsZoomed(hwnd).as_bool()
                };
                let s = self.scale.get();
                Some(LRESULT(self.part_at(pt(at.x as f64 / s, at.y as f64 / s), self.host.size(), is_filling) as isize))
            }
            WM_ACTIVATE => {
                let told = self.activated.borrow().clone();
                if let Some(told) = told {
                    told(w.0 & 0xFFFF != 0);
                }
                None
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                self.host.lay_out();
                if let Err(error) = self.host.window()?.repaint() {
                    crate::note(format!("A window could not be drawn: {error}"));
                }
                done
            }
            WM_WINDOWPOSCHANGED => {
                // SAFETY: a window of ours.
                self.is_minimized.set(unsafe { IsIconic(hwnd) }.as_bool());
                if !self.is_placing.get() {
                    self.took_place(hwnd);
                }
                done
            }
            WM_DPICHANGED => {
                if !self.is_placing.get() {
                    self.scale.set((w.0 & 0xFFFF) as f64 / 96.0);
                    // SAFETY: Windows hands over where the window should be at the new scale.
                    unsafe {
                        let r = &*(l.0 as *const RECT);
                        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                        let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
                    }
                    self.took_place(hwnd);
                }
                done
            }
            WM_GETMINMAXINFO => {
                let (least, s) = (self.frame.least, self.scale.get());
                // SAFETY: Windows hands over this structure for as long as the message lasts.
                unsafe {
                    let sizes = &mut *(l.0 as *mut MINMAXINFO);
                    sizes.ptMinTrackSize = POINT { x: (least.w * s).ceil() as i32, y: (least.h * s).ceil() as i32 };
                }
                done
            }
            WM_CLOSE => {
                self.close();
                done
            }
            _ => None,
        }
    }

    /// Where on the screen a point of the window is, in pixels.
    pub fn to_screen(&self, at: Point) -> PixelPoint {
        let (s, from) = (self.scale.get(), self.host.window().map(|w| w.bounds()).unwrap_or_default());
        PixelPoint::new(from.x + (at.x * s).round() as i32, from.y + (at.y * s).round() as i32)
    }
}

impl Drop for Ordinary {
    fn drop(&mut self) {
        // Its window goes with the host; whoever listened is gone.
        self.closed.get_mut().take();
    }
}

thread_local! {
    /// Large and small. Kept for as long as the program runs.
    static ICONS: (HICON, HICON) = {
        let (mut large, mut small) = (HICON::default(), HICON::default());
        if let Ok(program) = std::env::current_exe() {
            // SAFETY: the results live through the call.
            unsafe { ExtractIconExW(&HSTRING::from(program.as_path()), 0, Some(&mut large), Some(&mut small), 1) };
        }
        (large, small)
    };
}

/// The program's own icon, in the taskbar and in Alt+Tab. A program without one gets Windows' plain one.
fn wear_own_icon(hwnd: HWND) {
    let (large, small) = ICONS.with(|i| *i);
    for (which, icon) in [(ICON_BIG, large), (ICON_SMALL, small)] {
        if !icon.is_invalid() {
            // SAFETY: a window of ours, and the icon is never freed.
            unsafe { SendMessageW(hwnd, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize))) };
        }
    }
}
