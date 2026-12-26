//! For tests: two windows of this process, a button and over it a clear window as Fuse's overlay is one. They are outside every monitor
//! and never activated, so the user does not see them.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use fuse_contracts::{PixelPoint, WindowHandle};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, CreateBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_TOPMOST, MSG, PostThreadMessageW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_QUIT, WS_CHILD,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use super::PhysicalPixels;

const WIDTH: i32 = 160;
const HEIGHT: i32 = 90;
/// SS_NOTIFY. Without it a STATIC says by itself that the mouse goes through it, which Fuse's windows do not.
const SOLID: WINDOW_STYLE = WINDOW_STYLE(0x100);

pub struct Covered {
    /// The middle of the button.
    pub at: PixelPoint,
    /// The clear window.
    pub over: WindowHandle,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Covered {
    pub fn open() -> Self {
        // Tests run side by side, so each sample gets a place of its own.
        static OPENED: AtomicI32 = AtomicI32::new(0);
        let place = PixelPoint::new(-20000 + OPENED.fetch_add(1, Ordering::Relaxed) * WIDTH * 2, -20000);
        let (opened, is_open) = mpsc::channel();
        let thread = thread::spawn(move || {
            let _physical = PhysicalPixels::enter();
            let under = window(w!("under"), place, WINDOW_EX_STYLE(0));
            // SAFETY: the names outlive the call.
            unsafe {
                let style = WS_CHILD | WS_VISIBLE;
                CreateWindowExW(WINDOW_EX_STYLE(0), w!("BUTTON"), w!("Below"), style, 0, 0, WIDTH, HEIGHT, Some(under), None, None, None)
                    .unwrap();
            }
            show(under);
            let over = window(w!("over"), place, WS_EX_LAYERED);
            make_clear(over);
            show(over);
            // SAFETY: takes nothing.
            opened.send((over.0 as WindowHandle, unsafe { GetCurrentThreadId() })).unwrap();
            let mut message = MSG::default();
            // SAFETY: `message` is valid for writes, what is dispatched is what Windows gave, and this thread made the windows.
            unsafe {
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
                DestroyWindow(over).unwrap();
                DestroyWindow(under).unwrap();
            }
        });
        let (over, thread_id) = is_open.recv().unwrap();
        let at = PixelPoint::new(place.x + WIDTH / 2, place.y + HEIGHT / 2);
        Self { at, over, thread_id, thread: Some(thread) }
    }
}

impl Drop for Covered {
    fn drop(&mut self) {
        // SAFETY: carries no pointers.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = self.thread.take().unwrap().join();
    }
}

fn window(name: PCWSTR, place: PixelPoint, extra: WINDOW_EX_STYLE) -> HWND {
    let extra = extra | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    // SAFETY: the names outlive the call.
    unsafe { CreateWindowExW(extra, w!("STATIC"), name, WS_POPUP | SOLID, place.x, place.y, WIDTH, HEIGHT, None, None, None, None) }
        .unwrap()
}

fn show(window: HWND) {
    // SAFETY: called on the window's own thread.
    unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) }.unwrap();
}

/// Every pixel see-through, as in the empty parts of an overlay.
fn make_clear(window: HWND) {
    let nothing = vec![0u32; (WIDTH * HEIGHT) as usize];
    // SAFETY: the pixels fill the bitmap; all drawing objects are ours and freed here.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let bitmap = CreateBitmap(WIDTH, HEIGHT, 1, 32, Some(nothing.as_ptr().cast()));
        let before = SelectObject(dc, HGDIOBJ(bitmap.0));
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let (size, start) = (SIZE { cx: WIDTH, cy: HEIGHT }, POINT::default());
        UpdateLayeredWindow(window, None, None, Some(&size), Some(dc), Some(&start), COLORREF(0), Some(&blend), ULW_ALPHA).unwrap();
        SelectObject(dc, before);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(dc);
    }
}
