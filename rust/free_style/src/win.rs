//! Everything this crate asks of Windows, behind safe functions. The only module with `unsafe`.

use std::ffi::c_void;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use fuse_contracts::{OWN_INPUT_MARKER, PixelPoint, PixelRect, WindowHandle};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Globalization::{NormalizationC, NormalizeString};
use windows::Win32::System::DataExchange::{GetClipboardOwner, GetClipboardSequenceNumber};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsGUIThread, IsIconic, IsWindow, IsWindowVisible,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_RESTORE, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, WS_EX_TRANSPARENT, WindowFromPoint,
};
use windows::core::{BOOL, Error, PCWSTR, PWSTR, w};

use crate::hand::Event;
use crate::lines::MouseButton;

pub mod automation;
pub mod clipboard;
#[cfg(test)]
pub mod sample_windows;

fn hwnd(window: WindowHandle) -> HWND {
    HWND(window as *mut c_void)
}

fn rect(r: RECT) -> PixelRect {
    PixelRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Makes this thread see physical pixels, whatever the process is set to, until dropped.
pub struct PhysicalPixels(DPI_AWARENESS_CONTEXT);

impl PhysicalPixels {
    pub fn enter() -> Self {
        // SAFETY: affects only this thread. Every Windows that Fuse runs on knows this context.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        // SAFETY: the context came from Windows, on this thread: the raw pointer keeps the value from being sent to another.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

// ---------------------------------------------------------------- windows
// SAFETY, for the questions below: Windows checks the handle, and a stale one only gives a "no", an error or nothing.

fn window_at(at: PixelPoint) -> HWND {
    let _physical = PhysicalPixels::enter();
    unsafe { WindowFromPoint(POINT { x: at.x, y: at.y }) }
}

pub fn process_at(at: PixelPoint) -> u32 {
    process_of(window_at(at).0 as WindowHandle)
}

/// 0 when there is no such window, and for the frame of a Store app when the app in it cannot be told.
pub fn process_of(window: WindowHandle) -> u32 {
    let top = unsafe { GetAncestor(hwnd(window), GA_ROOT) };
    let (frame, process) = (owner(top.0 as WindowHandle).1, owner(window).1);
    // One program of Windows draws the frames of all Store apps, Settings among them, so the frame alone says nothing. The app's own
    // window inside it, if that is what was asked about, does.
    if process == 0 || process != frame || class_name(top) != "ApplicationFrameWindow" {
        return process;
    }
    let app = unsafe { FindWindowExW(Some(top), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) };
    app.map_or(0, |app| owner(app.0 as WindowHandle).1)
}

fn class_name(window: HWND) -> String {
    let mut name = [0; 256];
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

/// The program's file name without ".exe"; None when Windows does not tell.
pub fn process_name(process: u32) -> Option<String> {
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the buffer is passed with its length, and the handle is closed here.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let told = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
        let _ = CloseHandle(handle);
        told.ok()?;
    }
    let path = String::from_utf16_lossy(&path[..length as usize]);
    Some(std::path::Path::new(&path).file_stem()?.to_string_lossy().into_owned())
}

/// How often the clipboard has changed (0 when Windows does not tell), and the program that changed it last, if it says who it is.
pub fn clipboard_state() -> (u32, u32) {
    let owner = unsafe { GetClipboardOwner() }.map_or(0, |window| process_of(window.0 as WindowHandle));
    (unsafe { GetClipboardSequenceNumber() }, owner)
}

/// The window's thread and process.
fn owner(window: WindowHandle) -> (u32, u32) {
    let mut process = 0;
    let thread = unsafe { GetWindowThreadProcessId(hwnd(window), Some(&mut process)) };
    (thread, process)
}

/// The window that has the keyboard; 0 when none has.
pub fn window_in_front() -> WindowHandle {
    unsafe { GetForegroundWindow() }.0 as WindowHandle
}

pub fn title(window: WindowHandle) -> String {
    let mut text = [0; 512];
    let length = unsafe { GetWindowTextW(hwnd(window), &mut text) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

/// Gives the window the keyboard. False when Windows does not allow it.
pub fn bring_forward(window: WindowHandle) -> bool {
    let is_in_front = || window_in_front() == window;
    // SAFETY: takes only handles and numbers; joining the input queue is undone below, on the same thread.
    unsafe {
        if !IsWindow(Some(hwnd(window))).as_bool() {
            return false;
        }
        if IsIconic(hwnd(window)).as_bool() {
            let _ = ShowWindow(hwnd(window), SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd(window));
        if is_in_front() {
            return true;
        }
        // Windows only lets the app in front hand over the keyboard, so join its input queue for a moment.
        let _ = IsGUIThread(true);
        let (front, own) = (owner(window_in_front()).0, GetCurrentThreadId());
        if front == 0 || !AttachThreadInput(own, front, true).as_bool() {
            return false;
        }
        let _ = SetForegroundWindow(hwnd(window));
        let _ = AttachThreadInput(own, front, false);
    }
    is_in_front()
}

/// What a click would reach. Windows' accessibility takes the clear part of one of Fuse's own windows for the thing at the point,
/// although a click goes through it, unless that window says that it lets the mouse through. So it says so until this is dropped.
pub struct OwnWindowsSeenThrough {
    looked: Sender<()>,
    restored: Option<JoinHandle<bool>>,
}

impl OwnWindowsSeenThrough {
    pub fn over(at: PixelPoint) -> Self {
        let over = own_clear_windows_over(at);
        let (looked, has_looked) = mpsc::channel();
        over.iter().for_each(|window| let_through(*window, true));
        // An app that does not answer must not leave Fuse's buttons dead, so this does not wait for the answer for ever.
        let restored = thread::spawn(move || {
            let in_time = has_looked.recv_timeout(Duration::from_millis(300)).is_ok();
            over.iter().for_each(|window| let_through(*window, false));
            in_time || over.is_empty()
        });
        Self { looked, restored: Some(restored) }
    }

    /// False when the look took so long that the windows had stopped letting the mouse through: it may have found one of them.
    pub fn end(mut self) -> bool {
        self.restore()
    }

    fn restore(&mut self) -> bool {
        let _ = self.looked.send(());
        self.restored.take().is_some_and(|restored| restored.join().unwrap_or(false))
    }
}

impl Drop for OwnWindowsSeenThrough {
    fn drop(&mut self) {
        self.restore();
    }
}

struct Search {
    at: PixelPoint,
    hit: HWND,
    found: Vec<WindowHandle>,
}

fn own_clear_windows_over(at: PixelPoint) -> Vec<WindowHandle> {
    // Front to back: what lies behind the window that gets the click is not in the way.
    unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: the address of `search` below, which outlives the enumeration and is used by nobody else meanwhile.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        if window == search.hit {
            return false.into();
        }
        let handle = window.0 as WindowHandle;
        let mut r = RECT::default();
        let covers = |r: &mut RECT| unsafe { GetWindowRect(window, r) }.is_ok() && rect(*r).contains(search.at);
        let is_shown = unsafe { IsWindowVisible(window) }.as_bool();
        if process_of(handle) == std::process::id() && is_shown && !is_seen_through(handle) && covers(&mut r) {
            search.found.push(handle);
        }
        true.into()
    }
    let _physical = PhysicalPixels::enter();
    let mut search = Search { at, hit: unsafe { GetAncestor(window_at(at), GA_ROOT) }, found: vec![] };
    // Ending early, as `visit` does on purpose, reads as an error.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut search as isize)) };
    search.found
}

/// Whether the window says that it lets the mouse through.
pub fn is_seen_through(window: WindowHandle) -> bool {
    let style = unsafe { GetWindowLongPtrW(hwnd(window), GWL_EXSTYLE) };
    style & WS_EX_TRANSPARENT.0 as isize != 0
}

fn let_through(window: WindowHandle, on: bool) {
    let flag = WS_EX_TRANSPARENT.0 as isize;
    // SAFETY: changes one style of a window of this process.
    unsafe {
        let style = GetWindowLongPtrW(hwnd(window), GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd(window), GWL_EXSTYLE, if on { style | flag } else { style & !flag });
    }
}

// ---------------------------------------------------------------- mouse and keyboard

pub fn cursor() -> PixelPoint {
    let _physical = PhysicalPixels::enter();
    let mut at = POINT::default();
    // SAFETY: `at` is valid for writes. It fails only while another desktop has the cursor; then it stays at the corner.
    let _ = unsafe { GetCursorPos(&mut at) };
    PixelPoint::new(at.x, at.y)
}

/// Hands events to Windows, marked as Fuse's own.
pub fn send(events: &[Event]) -> Result<(), String> {
    // SAFETY: takes no pointers.
    let is_swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let inputs: Vec<INPUT> = events.iter().map(|event| input(*event, is_swapped)).collect();
    // SAFETY: each input is of the type its union says.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        return Ok(());
    }
    let why = Error::from_thread();
    Err(format!("SendInput took fewer than {} events (error 0x{:08X})", inputs.len(), why.code().0))
}

/// `is_swapped` says whether the user has swapped the mouse buttons in Windows.
fn input(event: Event, is_swapped: bool) -> INPUT {
    match event {
        Event::Move(to) => {
            let (dx, dy) = to_absolute(to, desktop());
            mouse(MOUSEINPUT { dx, dy, dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, ..Default::default() })
        }
        Event::Button { button, down } => {
            // SendInput names the buttons as they are before the user's swap.
            let sent = match button {
                MouseButton::Left if is_swapped => MouseButton::Right,
                MouseButton::Right if is_swapped => MouseButton::Left,
                _ => button,
            };
            mouse(MOUSEINPUT { dwFlags: button_flag(sent, down), ..Default::default() })
        }
        Event::Wheel(turn) => mouse(MOUSEINPUT { mouseData: turn.cast_unsigned(), dwFlags: MOUSEEVENTF_WHEEL, ..Default::default() }),
        Event::SidewaysWheel(turn) => {
            mouse(MOUSEINPUT { mouseData: turn.cast_unsigned(), dwFlags: MOUSEEVENTF_HWHEEL, ..Default::default() })
        }
        Event::Key { key, down } => {
            // SAFETY: takes no pointers.
            let scan = unsafe { MapVirtualKeyW(key.code.into(), MAPVK_VK_TO_VSC) } as u16;
            let extended = if key.is_extended() { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
            keyboard(key.code, scan, extended, down)
        }
        Event::Letter { unit, down } => keyboard(0, unit, KEYEVENTF_UNICODE, down),
    }
}

fn button_flag(button: MouseButton, down: bool) -> MOUSE_EVENT_FLAGS {
    match (button, down) {
        (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
        (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
        (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
    }
}

fn mouse(mi: MOUSEINPUT) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwExtraInfo: OWN_INPUT_MARKER, ..mi } } }
}

fn keyboard(code: u16, scan: u16, flags: KEYBD_EVENT_FLAGS, down: bool) -> INPUT {
    let flags = if down { flags } else { flags | KEYEVENTF_KEYUP };
    let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(code), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OWN_INPUT_MARKER };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// The rectangle around all monitors.
fn desktop() -> PixelRect {
    let _physical = PhysicalPixels::enter();
    // SAFETY: takes no pointers.
    let metric = |index| unsafe { GetSystemMetrics(index) };
    PixelRect::new(metric(SM_XVIRTUALSCREEN), metric(SM_YVIRTUALSCREEN), metric(SM_CXVIRTUALSCREEN), metric(SM_CYVIRTUALSCREEN))
}

/// Windows takes places as parts of 65536 of the whole desktop and rounds down, so this rounds up to land on the same pixel.
fn to_absolute(at: PixelPoint, desktop: PixelRect) -> (i32, i32) {
    let part = |value: i32, start: i32, size: i32| {
        let size = i64::from(size.max(1));
        let inside = (i64::from(value) - i64::from(start)).clamp(0, size - 1);
        ((inside * 65536 + size - 1) / size) as i32
    };
    (part(at.x, desktop.x, desktop.width), part(at.y, desktop.y, desktop.height))
}

// ---------------------------------------------------------------- text

/// Unicode form C: each accent joined with its letter. None for text Windows cannot convert.
pub fn composed(text: &str) -> Option<String> {
    if text.is_ascii() {
        return Some(text.into());
    }
    let source: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: the slice is passed with its length.
    let guess = unsafe { NormalizeString(NormalizationC, &source, None) };
    let mut room = vec![0; usize::try_from(guess).unwrap_or(0).max(source.len())];
    // The first answer is only an estimate. When the room turns out too small, Windows says how much more it takes.
    for _ in 0..10 {
        // SAFETY: as above, for both slices.
        let length = unsafe { NormalizeString(NormalizationC, &source, Some(&mut room)) };
        if length > 0 {
            return Some(String::from_utf16_lossy(&room[..length as usize]));
        }
        let needed = length.unsigned_abs() as usize;
        if needed <= room.len() {
            break;
        }
        room.resize(needed, 0);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;
    use std::time::Instant;

    const EVERY_KIND: [Event; 8] = [
        Event::Move(PixelPoint::new(10, 10)),
        Event::Button { button: MouseButton::Left, down: true },
        Event::Button { button: MouseButton::Left, down: false },
        Event::Wheel(-120),
        Event::SidewaysWheel(120),
        Event::Key { key: keys::SHIFT, down: false },
        Event::Letter { unit: 0x1EA3, down: true },
        Event::Letter { unit: 0x1EA3, down: false },
    ];

    /// Flags, then what the event is about, then the marker.
    fn parts(event: Event) -> (u32, u32, usize) {
        parts_of(input(event, false))
    }

    fn parts_of(made: INPUT) -> (u32, u32, usize) {
        // SAFETY: reads the part of the union that the type names.
        unsafe {
            if made.r#type == INPUT_MOUSE {
                (made.Anonymous.mi.dwFlags.0, made.Anonymous.mi.mouseData, made.Anonymous.mi.dwExtraInfo)
            } else {
                let ki = made.Anonymous.ki;
                let about = if ki.wVk.0 == 0 { ki.wScan } else { ki.wVk.0 };
                (ki.dwFlags.0, about.into(), ki.dwExtraInfo)
            }
        }
    }

    #[test]
    fn own_windows_let_the_mouse_through_only_while_looking() {
        let sample = sample_windows::Covered::open();
        let looking = OwnWindowsSeenThrough::over(sample.at);
        assert!(is_seen_through(sample.over));
        assert!(looking.end());
        assert!(!is_seen_through(sample.over));

        // Also when the look never ends, because the app does not answer.
        let stuck = OwnWindowsSeenThrough::over(sample.at);
        let started = Instant::now();
        while is_seen_through(sample.over) {
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        // What was found after that may be the clear window itself, so it does not count.
        assert!(!stuck.end());
    }

    #[test]
    fn every_event_is_marked_as_fuses_own() {
        assert!(EVERY_KIND.iter().all(|event| parts(*event).2 == OWN_INPUT_MARKER));
    }

    #[test]
    fn events_are_what_windows_calls_them() {
        let made = EVERY_KIND.map(|event| (parts(event).0, parts(event).1));
        let turn = (-120_i32).cast_unsigned();
        assert_eq!(made, [(0xC001, 0), (2, 0), (4, 0), (0x800, turn), (0x1000, 120), (2, 0x10), (4, 0x1EA3), (6, 0x1EA3)]);
    }

    #[test]
    fn a_click_is_the_button_meant_also_when_the_user_has_swapped_them() {
        use MouseButton::{Left, Middle, Right};
        for (is_swapped, left, right) in [(false, [2, 4], [8, 0x10]), (true, [8, 0x10], [2, 4])] {
            let sent = |button| [true, false].map(|down| parts_of(input(Event::Button { button, down }, is_swapped)).0);
            assert_eq!([sent(Left), sent(Right), sent(Middle)], [left, right, [0x20, 0x40]], "swapped: {is_swapped}");
        }
    }

    #[test]
    fn places_survive_the_trip_through_windows_units() {
        for desktop in [PixelRect::new(0, 0, 1920, 1200), PixelRect::new(-1280, -200, 3200, 1400)] {
            for i in (0..desktop.width).step_by(7) {
                for j in (0..desktop.height).step_by(101) {
                    let (x, y) = to_absolute(PixelPoint::new(desktop.x + i, desktop.y + j), desktop);
                    let back = |part: i32, size: i32| (i64::from(part) * i64::from(size) / 65536) as i32;
                    assert_eq!((back(x, desktop.width), back(y, desktop.height)), (i, j));
                }
            }
        }
    }
}
