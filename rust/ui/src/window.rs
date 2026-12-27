//! See-through windows on the real desktop. A window is a bitmap that Windows blends over the screen; clicks go through it wherever the
//! bitmap is clear.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use fuse_contracts::{PixelPoint, PixelRect};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use crate::geometry::*;
use crate::paint::*;
use crate::timing::guarded;

/// What a window tells its owner. Return Some to answer Windows, None to let Windows do what it does.
pub trait Handler {
    fn message(&self, window: &Rc<Window>, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT>;
    /// Draws the whole window; only the dirty part is kept.
    fn paint(&self, canvas: &mut Canvas);
}

pub struct Window {
    hwnd: Cell<HWND>,
    /// Blended over the screen by Windows. An ordinary window is painted instead.
    is_layered: bool,
    bounds: Cell<PixelRect>,
    scale: Cell<f64>,
    surface: RefCell<Option<Surface>>,
    dirty: Cell<Option<RECT>>,
    handler: RefCell<Option<Rc<dyn Handler>>>,
}

fn rect_of(r: PixelRect) -> RECT {
    RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

thread_local! {
    static PAINTER: Painter = Painter::new().expect("Direct2D draws in software on every PC");
}

fn whole(picture: &Surface) -> RECT {
    RECT { left: 0, top: 0, right: picture.width(), bottom: picture.height() }
}
fn within(part: RECT, all: RECT) -> RECT {
    RECT {
        left: part.left.max(all.left),
        top: part.top.max(all.top),
        right: part.right.min(all.right),
        bottom: part.bottom.min(all.bottom),
    }
}

impl Window {
    /// A hidden window. `extra` is added to a layered tool window's style.
    pub fn new(extra: WINDOW_EX_STYLE) -> Result<Rc<Self>> {
        let me = Self::create(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | extra, WS_POPUP, w!("Fuse"))?;
        // Keeps Windows from treating a screen-sized drawing as a full-screen app, which would hide the taskbar.
        // SAFETY: a plain value on a window of ours.
        unsafe { SetPropW(me.hwnd(), w!("NonRudeHWND"), Some(HANDLE(std::ptr::without_provenance_mut(1))))? };
        Ok(me)
    }

    pub(crate) fn create(extra: WINDOW_EX_STYLE, style: WINDOW_STYLE, title: PCWSTR) -> Result<Rc<Self>> {
        let class = w!("Fuse surface");
        // SAFETY: the class is registered once per process (a second time fails harmlessly) and its procedure is a function of ours.
        // The window holds a weak pointer to its owner, taken back in WM_NCDESTROY.
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class,
                ..Default::default()
            });
            let me = Rc::new(Self {
                hwnd: Cell::default(),
                is_layered: extra.contains(WS_EX_LAYERED),
                bounds: Cell::default(),
                scale: Cell::new(1.0),
                surface: RefCell::default(),
                dirty: Cell::default(),
                handler: RefCell::default(),
            });
            let hwnd = CreateWindowExW(extra, class, title, style, 0, 0, 1, 1, None, None, Some(instance), None)?;
            me.hwnd.set(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::downgrade(&me).into_raw() as isize);
            Ok(me)
        }
    }

    pub fn set_handler(&self, handler: Rc<dyn Handler>) {
        *self.handler.borrow_mut() = Some(handler);
    }
    pub fn hwnd(&self) -> HWND {
        self.hwnd.get()
    }
    pub fn bounds(&self) -> PixelRect {
        self.bounds.get()
    }
    pub fn is_visible(&self) -> bool {
        // SAFETY: a plain question about a window.
        unsafe { IsWindowVisible(self.hwnd()) }.as_bool()
    }

    /// Where it goes and how many pixels make a unit there. Shown by [`Self::flush`] with its new picture, so it never flickers.
    pub fn place(&self, bounds: PixelRect, scale: f64) {
        let before = self.bounds.replace(bounds);
        if (before.width, before.height) != (bounds.width, bounds.height) || self.scale.replace(scale) != scale {
            self.scale.set(scale);
            self.invalidate_all();
        }
    }
    pub fn invalidate_all(&self) {
        let b = self.bounds.get();
        self.dirty.set(Some(RECT { left: 0, top: 0, right: b.width, bottom: b.height }));
    }
    /// Marks a part, in units, to be drawn again.
    pub fn invalidate(&self, part: Rect) {
        let s = self.scale.get();
        if part.is_empty() {
            return;
        }
        let new = RECT {
            left: (part.x * s).floor() as i32 - 1,
            top: (part.y * s).floor() as i32 - 1,
            right: (part.right() * s).ceil() as i32 + 1,
            bottom: (part.bottom() * s).ceil() as i32 + 1,
        };
        self.dirty.set(Some(match self.dirty.get() {
            None => new,
            Some(d) => RECT {
                left: d.left.min(new.left),
                top: d.top.min(new.top),
                right: d.right.max(new.right),
                bottom: d.bottom.max(new.bottom),
            },
        }));
    }

    /// Draws what is dirty and hands it to Windows.
    pub fn flush(&self) -> Result<()> {
        let Some(dirty) = self.dirty.take() else { return Ok(()) };
        let b = self.bounds.get();
        let mut surface = self.surface.borrow_mut();
        let is_new = surface.as_ref().is_none_or(|s| (s.width(), s.height()) != (b.width.max(1), b.height.max(1)));
        if is_new {
            // The old one goes first: a screen's worth is nine megabytes.
            *surface = None;
            *surface = Some(Surface::new(b.width, b.height)?);
        }
        let Some(on) = surface.as_ref() else { return Ok(()) };
        // Windows refuses a picture whose changed part reaches past its edge.
        let dirty = if is_new { whole(on) } else { within(dirty, whole(on)) };
        if dirty.left >= dirty.right || dirty.top >= dirty.bottom {
            return Ok(());
        }
        let handler = self.handler.borrow().clone();
        PAINTER.with(|p| {
            p.paint(on, dirty, self.scale.get(), |c| {
                if let Some(h) = &handler {
                    h.paint(c)
                }
            })
        })?;
        if !self.is_layered {
            // SAFETY: a window of ours, whose DC is given back at once.
            unsafe {
                let to = GetDC(Some(self.hwnd()));
                let done = copy(on, to, dirty);
                ReleaseDC(Some(self.hwnd()), to);
                return done;
            }
        }
        let size = SIZE { cx: on.width(), cy: on.height() };
        let (at, from) = (POINT { x: b.x, y: b.y }, POINT::default());
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC::default(),
            pptDst: &at,
            psize: &size,
            hdcSrc: on.dc(),
            pptSrc: &from,
            crKey: COLORREF(0),
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: &dirty,
        };
        // SAFETY: everything the structure points at lives through the call.
        unsafe { UpdateLayeredWindowIndirect(self.hwnd(), &info).ok() }
    }

    /// Answers WM_PAINT of an ordinary window with the picture it has; without one it is drawn first.
    pub(crate) fn repaint(&self) -> Result<()> {
        if self.surface.borrow().is_none() {
            self.invalidate_all();
        }
        self.flush()?;
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: BeginPaint and EndPaint belong together, and the structure lives through both.
        unsafe {
            let to = BeginPaint(self.hwnd(), &mut paint);
            let done = self.surface.borrow().as_ref().map_or(Ok(()), |from| copy(from, to, paint.rcPaint));
            let _ = EndPaint(self.hwnd(), &paint);
            done
        }
    }

    /// Lets go of the picture while the window is hidden; it is drawn anew when shown.
    pub fn forget_picture(&self) {
        *self.surface.borrow_mut() = None;
        self.invalidate_all();
    }

    pub fn to_units(&self, p: PixelPoint) -> Point {
        let (b, s) = (self.bounds.get(), self.scale.get());
        pt((p.x - b.x) as f64 / s, (p.y - b.y) as f64 / s)
    }
    pub fn scale(&self) -> f64 {
        self.scale.get()
    }
    pub fn pixels(&self) -> RECT {
        rect_of(self.bounds.get())
    }
}

/// # Safety
/// `to` must be a DC that lives through the call.
unsafe fn copy(from: &Surface, to: HDC, part: RECT) -> Result<()> {
    let (w, h) = (part.right - part.left, part.bottom - part.top);
    // SAFETY: the surface has its own DC as long as it lives.
    unsafe { BitBlt(to, part.left, part.top, w, h, Some(from.dc()), part.left, part.top, SRCCOPY) }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: made in `new` on this thread; an Rc never leaves it.
        let _ = unsafe { DestroyWindow(self.hwnd()) };
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the pointer is the weak reference `new` stored, borrowed here without taking it, and taken back exactly once when the
    // window is gone.
    unsafe {
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window;
        if !raw.is_null() {
            let weak = std::mem::ManuallyDrop::new(Weak::from_raw(raw));
            if message == WM_NCDESTROY {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(std::mem::ManuallyDrop::into_inner(weak));
            } else if let Some(window) = weak.upgrade() {
                let handler = window.handler.borrow().clone();
                if let Some(answer) = handler.and_then(|h| guarded(|| h.message(&window, message, w, l)).flatten()) {
                    return answer;
                }
            }
        }
        DefWindowProcW(hwnd, message, w, l)
    }
}
