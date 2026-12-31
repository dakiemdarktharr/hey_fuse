//! For tests: a window of this process with ordinary Windows controls. It stays outside every monitor and is never activated, so the
//! user does not see it.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use fuse_contracts::WindowHandle;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::{ICC_TAB_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TCIF_TEXT, TCITEMW, TCM_INSERTITEMW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, SW_SHOWNOACTIVATE, SendMessageW, ShowWindow,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_QUIT, WS_CHILD, WS_CLIPCHILDREN, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{HSTRING, PWSTR, w};

use super::{PhysicalPixels, describe, hwnd};
use crate::window_stack::TopWindow;

pub struct SampleWindow {
    /// As it was when it opened: a window of this process that is frozen does not even tell its title.
    pub described: TopWindow,
    thread_id: u32,
    freezes: Sender<(Sender<()>, Receiver<()>)>,
    thread: Option<JoinHandle<()>>,
    _alone: MutexGuard<'static, ()>,
}

impl SampleWindow {
    pub fn open() -> Self {
        // One at a time: a frozen window of this process holds up the reading of its others.
        static ONE: Mutex<()> = Mutex::new(());
        let alone = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let (opened, is_open) = mpsc::channel();
        let (freezes, to_freeze) = mpsc::channel::<(Sender<()>, Receiver<()>)>();
        let thread = thread::spawn(move || {
            let _physical = PhysicalPixels::enter().unwrap();
            let window = create();
            // SAFETY: takes nothing.
            opened.send((window.0 as WindowHandle, unsafe { GetCurrentThreadId() })).unwrap();
            let mut message = MSG::default();
            // SAFETY: `message` is valid for writes, and what is dispatched is what Windows gave.
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
                if message.message == WM_APP {
                    let (frozen, thaw) = to_freeze.recv().unwrap();
                    frozen.send(()).unwrap();
                    let _ = thaw.recv();
                } else {
                    unsafe { DispatchMessageW(&message) };
                }
            }
            // SAFETY: this thread made it.
            unsafe { DestroyWindow(window) }.unwrap();
        });
        let (handle, thread_id) = is_open.recv().unwrap();
        let _physical = PhysicalPixels::enter().unwrap();
        Self { described: describe(handle).unwrap(), thread_id, freezes, thread: Some(thread), _alone: alone }
    }

    /// Stops the window from answering until the result is dropped.
    pub fn freeze(&self) -> Sender<()> {
        let (thaw, is_thawed) = mpsc::channel();
        let (frozen, is_frozen) = mpsc::channel();
        self.freezes.send((frozen, is_thawed)).unwrap();
        self.post(WM_APP);
        is_frozen.recv().unwrap();
        thaw
    }

    fn post(&self, message: u32) {
        // SAFETY: carries no pointers.
        unsafe { PostThreadMessageW(self.thread_id, message, WPARAM(0), LPARAM(0)) }.unwrap();
    }
}

impl Drop for SampleWindow {
    fn drop(&mut self) {
        self.post(WM_QUIT);
        let _ = self.thread.take().unwrap().join();
    }
}

fn create() -> HWND {
    // SAFETY: all names outlive the calls, and the classes are Windows' own.
    unsafe {
        let classes = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_TAB_CLASSES };
        InitCommonControlsEx(&classes).unwrap();
        let quiet = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let style = WS_POPUP | WS_CLIPCHILDREN;
        let window =
            CreateWindowExW(quiet, w!("STATIC"), w!("Fuse sample"), style, -20000, -20000, 400, 300, None, None, None, None).unwrap();
        child(window, "BUTTON", "Save", WS_VISIBLE, [10, 10, 80, 30]);
        // Windows names a field after the label before it.
        child(window, "STATIC", "Notes", WS_VISIBLE, [10, 50, 60, 20]);
        child(window, "EDIT", "typed secret", WS_VISIBLE, [80, 50, 200, 24]);
        let tabs = child(window, "SysTabControl32", "", WS_VISIBLE, [10, 90, 300, 60]);
        for (i, name) in ["Insert", "Design"].into_iter().enumerate() {
            let mut text: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let item = TCITEMW { mask: TCIF_TEXT, pszText: PWSTR(text.as_mut_ptr()), ..Default::default() };
            SendMessageW(tabs, TCM_INSERTITEMW, Some(WPARAM(i)), Some(LPARAM(&raw const item as isize)));
        }
        child(window, "BUTTON", "Hidden", WINDOW_STYLE(0), [10, 170, 80, 30]);
        child(window, "BUTTON", "", WS_VISIBLE, [10, 210, 20, 20]);
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        window
    }
}

fn child(parent: HWND, class: &str, text: &str, style: WINDOW_STYLE, [x, y, width, height]: [i32; 4]) -> HWND {
    let (class, text) = (HSTRING::from(class), HSTRING::from(text));
    // SAFETY: the names outlive the call.
    unsafe {
        CreateWindowExW(WINDOW_EX_STYLE(0), &class, &text, WS_CHILD | style, x, y, width, height, Some(parent), None, None, None).unwrap()
    }
}

#[test]
fn the_sample_window_never_takes_the_users_keyboard() {
    let sample = SampleWindow::open();
    // SAFETY: takes nothing.
    assert_ne!(unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }, hwnd(sample.described.handle));
}
