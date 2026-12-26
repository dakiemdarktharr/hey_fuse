//! For tests: a desktop the user never sees, with a thread that owns plain coloured windows and pumps their messages.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use fuse_contracts::{PixelRect, WindowHandle};
use windows::Win32::Foundation::{COLORREF, GENERIC_ALL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, DESKTOP_CONTROL_FLAGS, HDESK, SetThreadDesktop};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_UNAWARE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, FindWindowW, RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    ShowWindow, WINDOW_EX_STYLE, WNDCLASSEXW, WS_EX_LAYERED, WS_POPUP, WS_VISIBLE,
};
use windows::core::{HSTRING, Owned, PCWSTR, w};

use super::{hooks, hwnd};

pub const RED: u32 = 0x0000FF;
pub const BLUE: u32 = 0xFF0000;
pub const BLACK: u32 = 0;

type Job = Box<dyn FnOnce() + Send>;

/// How a test window differs from a plain one.
#[derive(Clone, Copy, Default)]
pub struct Style {
    pub owner: WindowHandle,
    pub is_layered: bool,
    /// Knows nothing of monitor scales, so Windows enlarges it.
    pub ignores_scale: bool,
}

pub struct HiddenDesktop {
    jobs: Option<Sender<Job>>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

fn unique(what: &str) -> HSTRING {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    HSTRING::from(format!("fuse-{what}-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed)))
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: passes on exactly what Windows gave.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

impl HiddenDesktop {
    pub fn new() -> Self {
        let (jobs, to_do) = mpsc::channel::<Job>();
        let (started, has_started) = mpsc::channel();
        let thread = thread::spawn(move || {
            // Closed only when this thread, and with it the last window, is done.
            let _desktop = enter_new_desktop();
            started.send(hooks::become_hook_thread()).unwrap();
            while let Some(message) = hooks::next_message() {
                if message == hooks::Message::Posted(0)
                    && let Ok(job) = to_do.recv()
                {
                    job();
                }
            }
        });
        Self { jobs: Some(jobs), thread_id: has_started.recv().unwrap(), thread: Some(thread) }
    }

    fn post(&self, job: impl FnOnce() + Send + 'static) {
        self.jobs.as_ref().unwrap().send(Box::new(job)).unwrap();
        hooks::post(self.thread_id, 0).unwrap();
    }

    fn call<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> T {
        let (done, result) = mpsc::channel();
        self.post(move || done.send(job()).unwrap());
        result.recv().unwrap()
    }

    /// Each new window goes on top of the ones before it.
    pub fn window(&self, at: PixelRect, color: u32) -> WindowHandle {
        self.styled_window(at, color, Style::default())
    }

    pub fn styled_window(&self, at: PixelRect, color: u32, style: Style) -> WindowHandle {
        self.call(move || create_window(at, color, style))
    }

    pub fn hide(&self, window: WindowHandle) {
        // SAFETY: called on the window's own thread.
        self.call(move || unsafe {
            let _ = ShowWindow(hwnd(window), SW_HIDE);
        });
    }

    /// Stops the windows' thread from answering until the result is dropped.
    pub fn freeze(&self) -> Sender<()> {
        let (thaw, is_thawed) = mpsc::channel::<()>();
        let (frozen, is_frozen) = mpsc::channel();
        self.post(move || {
            frozen.send(()).unwrap();
            let _ = is_thawed.recv();
        });
        is_frozen.recv().unwrap();
        thaw
    }

    /// Lets the windows paint once.
    pub fn ready(&self) {
        self.call(|| ());
        thread::sleep(Duration::from_millis(200));
    }
}

impl Drop for HiddenDesktop {
    fn drop(&mut self) {
        // Without the sender a job that is still announced does not come, so the thread never waits for one.
        self.jobs = None;
        let _ = hooks::quit(self.thread_id);
        let _ = self.thread.take().unwrap().join();
    }
}

fn enter_new_desktop() -> Owned<HDESK> {
    // SAFETY: the name outlives the call; the desktop is ours to close.
    unsafe {
        let name = unique("test");
        let desktop = Owned::new(CreateDesktopW(&name, PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None).unwrap());
        SetThreadDesktop(*desktop).unwrap();
        desktop
    }
}

fn create_window(at: PixelRect, color: u32, style: Style) -> WindowHandle {
    let context: DPI_AWARENESS_CONTEXT =
        if style.ignores_scale { DPI_AWARENESS_CONTEXT_UNAWARE } else { DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 };
    let _view = super::DpiView::enter(context).unwrap();
    let name = unique("window");
    // SAFETY: the names outlive the calls, and the procedure is a function of this module.
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hbrBackground: CreateSolidBrush(COLORREF(color)),
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        assert_ne!(RegisterClassExW(&class), 0, "{}", windows::core::Error::from_thread());
        let extra = if style.is_layered { WS_EX_LAYERED } else { WINDOW_EX_STYLE(0) };
        let owner = (style.owner != 0).then(|| hwnd(style.owner));
        let window =
            CreateWindowExW(extra, &name, w!(""), WS_POPUP | WS_VISIBLE, at.x, at.y, at.width, at.height, owner, None, None, None).unwrap();
        SetWindowPos(window, None, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE).unwrap();
        window.0 as WindowHandle
    }
}

/// The user's own taskbar.
pub fn taskbar() -> WindowHandle {
    // SAFETY: only looks a window up by its class name.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap().0 as WindowHandle
}
