//! What the stage asks of Windows.

use fuse_contracts::{PixelPoint, PixelRect};
use fuse_ui::{Key, message_window};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error};

use crate::placement::MonitorArea;

fn pixels(r: RECT) -> PixelRect {
    PixelRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub fn is_per_monitor_aware() -> bool {
    // SAFETY: plain questions about this thread.
    unsafe { AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.as_bool()
}

pub fn monitors() -> Vec<MonitorArea> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (0, 0);
        // SAFETY: `list` is the vector below, which outlives the listing and is used by nobody else meanwhile.
        unsafe {
            // A monitor unplugged during the listing is simply not there any more. Nor is one whose scale cannot be read any more.
            let is_there =
                GetMonitorInfoW(monitor, &mut info).as_bool() && GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same).is_ok();
            if is_there {
                let area = MonitorArea { bounds: pixels(info.rcMonitor), work: pixels(info.rcWork), scale: dpi as f64 / 96.0 };
                (*(list.0 as *mut Vec<MonitorArea>)).push(area);
            }
        }
        true.into()
    }
    let mut list: Vec<MonitorArea> = vec![];
    // SAFETY: `add` runs only before this returns.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize)) };
    list
}

/// None when this desktop is not the one taking input: the lock screen, a UAC prompt, another desktop.
pub fn cursor() -> Option<PixelPoint> {
    let mut at = POINT::default();
    // SAFETY: writes to `at` only.
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some(PixelPoint::new(at.x, at.y))
}

pub fn is_motion_on() -> bool {
    let mut is_on = BOOL(1);
    // SAFETY: this question writes one BOOL.
    let answer = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut is_on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    answer.is_err() || is_on.as_bool()
}

pub fn in_front() -> Option<HWND> {
    // SAFETY: a plain question.
    Some(unsafe { GetForegroundWindow() }).filter(|w| !w.is_invalid())
}
pub fn class_name(window: HWND) -> String {
    let mut name = [0; 128];
    // SAFETY: writes to `name`, whose length goes with it.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}
pub fn is_of_this_process(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: writes one number.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        process == GetCurrentProcessId()
    }
}
pub fn place_of(window: HWND) -> Option<PixelRect> {
    let mut place = RECT::default();
    // SAFETY: writes to `place` only.
    unsafe { GetWindowRect(window, &mut place) }.ok()?;
    Some(pixels(place))
}
pub fn style(window: HWND) -> WINDOW_STYLE {
    // SAFETY: a plain question.
    WINDOW_STYLE(unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32)
}

/// Not somewhere on a screen at all, though it may be in front: minimized, when Windows keeps it far off the top left, or on another
/// virtual desktop.
pub fn is_away(window: HWND) -> bool {
    let mut why = 0u32;
    // SAFETY: writes one number, of the size given.
    unsafe {
        IsIconic(window).as_bool()
            || DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut why).cast(), size_of::<u32>() as u32).is_ok() && why != 0
    }
}

/// Whether the first of two windows is somewhere in front of the second.
pub fn is_in_front(window: HWND, of: HWND) -> bool {
    // SAFETY: a window that closed meanwhile only ends the walk.
    let next = |w: &HWND| unsafe { GetWindow(*w, GW_HWNDNEXT) }.ok();
    std::iter::successors(next(&window), next).any(|w| w == of)
}

pub fn window_at(at: PixelPoint) -> HWND {
    // SAFETY: a plain question.
    unsafe { WindowFromPoint(POINT { x: at.x, y: at.y }) }
}

/// Puts a window somewhere without taking the keyboard, behind `after` or left where it is in the order.
pub fn put(window: HWND, after: Option<HWND>, at: PixelRect) -> Result<(), Error> {
    let flags = if after.is_some() { SWP_NOACTIVATE } else { SWP_NOACTIVATE | SWP_NOZORDER };
    // SAFETY: a window of ours.
    unsafe { SetWindowPos(window, after, at.x, at.y, at.width, at.height, flags) }
}

/// Answers WM_WINDOWPOSCHANGING: if the window is about to change its place in the order, it goes behind `front`.
pub fn stay_after(message: LPARAM, front: HWND) {
    // SAFETY: Windows passes this structure with the message and reads it back afterwards.
    unsafe {
        let to = message.0 as *mut WINDOWPOS;
        if !(*to).flags.contains(SWP_NOZORDER) {
            (*to).hwndInsertAfter = front;
        }
    }
}
/// Of WM_WINDOWPOSCHANGED.
pub fn changes_order(message: LPARAM) -> bool {
    // SAFETY: Windows passes this structure with the message.
    unsafe { !(*(message.0 as *const WINDOWPOS)).flags.contains(SWP_NOZORDER) }
}

/// False when another program owns the key.
pub fn borrow(id: i32, key: Key, held: HOT_KEY_MODIFIERS) -> Result<bool, Error> {
    // SAFETY: the message window is this thread's own.
    match unsafe { RegisterHotKey(Some(message_window()), id, held, key.0 as u32) } {
        Ok(()) => Ok(true),
        Err(e) if e.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() => Ok(false),
        Err(e) => Err(e),
    }
}
pub fn give_back(id: i32) {
    // SAFETY: as above; one already given back changes nothing.
    let _ = unsafe { UnregisterHotKey(Some(message_window()), id) };
}

/// Whether a mouse button went down since this was last asked.
pub fn was_pressed() -> bool {
    // SAFETY: plain questions. All are asked, because asking is what clears them.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].map(|b| unsafe { GetAsyncKeyState(b.0 as i32) } != 0).contains(&true)
}

pub fn give_focus(to: HWND) {
    // SAFETY: a stale window is refused.
    unsafe {
        if IsWindow(Some(to)).as_bool() {
            let _ = SetForegroundWindow(to);
        }
    }
}

/// Windows only lets the app the user is working in hand over the keyboard, so when it refuses, join that app's input queue for a moment.
pub fn take_focus(window: HWND, from: HWND) -> bool {
    // SAFETY: a window of ours; the queues are taken apart again before this returns.
    unsafe {
        let take = || {
            let _ = SetForegroundWindow(window);
            GetForegroundWindow() == window
        };
        if take() {
            return true;
        }
        let (front, own) = (GetWindowThreadProcessId(from, None), GetCurrentThreadId());
        if front == 0 || front == own || !AttachThreadInput(own, front, true).as_bool() {
            return false;
        }
        let is_taken = take();
        let _ = AttachThreadInput(own, front, false);
        is_taken
    }
}
