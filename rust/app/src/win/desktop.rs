//! What the user is working in.

use std::ffi::c_void;

use fuse_contracts::{PixelRect, WindowHandle};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GW_HWNDNEXT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetForegroundWindow, GetShellWindow, GetWindow, GetWindowLongW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WINDOW_EX_STYLE, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use super::single;

/// The part of the window the user works in that is on its monitor. None for the desktop and the taskbar.
pub fn active_window() -> Option<PixelRect> {
    bounds(active()?)
}

/// The window the user works in, or 0 for the desktop, the taskbar and a minimized window.
pub fn active_handle() -> WindowHandle {
    active().map_or(0, |window| window.0 as WindowHandle)
}

/// The window at the top of its owner chain: the app's main window for a dialog, and any other window itself.
pub fn main_window(window: WindowHandle) -> WindowHandle {
    // SAFETY: a plain question; stale handles are fine.
    unsafe { GetAncestor(HWND(window as *mut c_void), GA_ROOTOWNER) }.0 as WindowHandle
}

/// Process name and title of the window the user works in, or None when there is none.
pub fn active_title() -> Option<(String, String)> {
    let window = active()?;
    let mut title = [0u16; 512];
    // SAFETY: the slice carries its length; a window that closed meanwhile has no title.
    let length = unsafe { GetWindowTextW(window, &mut title) };
    Some((single::process_name(process_of(window))?, String::from_utf16_lossy(&title[..length.max(0) as usize])))
}

/// A click in one of Fuse's own panels puts Fuse in front, and the user still means the window right behind it.
fn active() -> Option<HWND> {
    // SAFETY: takes nothing.
    let mut window = unsafe { GetForegroundWindow() };
    if is_fuse(window) {
        window = behind_fuse(window)?;
    }
    (!window.is_invalid() && !is_desktop(window) && !is_minimized(window)).then_some(window)
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: `process` is valid for writes; a stale handle leaves it 0.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

fn is_fuse(window: HWND) -> bool {
    process_of(window) == std::process::id()
}

fn is_minimized(window: HWND) -> bool {
    // SAFETY: a plain question; stale handles are fine.
    unsafe { IsIconic(window) }.as_bool()
}

fn is_desktop(window: HWND) -> bool {
    let mut name = [0u16; 64];
    // SAFETY: the slice carries its length; stale handles are fine.
    let (shell, length) = unsafe { (GetShellWindow(), GetClassNameW(window, &mut name)) };
    let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
    window == shell || is_desktop_class(&name)
}

/// The desktop, or a taskbar: each monitor after the first has one of another class.
fn is_desktop_class(name: &str) -> bool {
    matches!(name, "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

fn behind_fuse(mut window: HWND) -> Option<HWND> {
    loop {
        // SAFETY: plain questions; when a window closes meanwhile the walk ends.
        window = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok()?;
        // SAFETY: as above.
        let (is_visible, style) =
            unsafe { (IsWindowVisible(window).as_bool(), WINDOW_EX_STYLE(GetWindowLongW(window, GWL_EXSTYLE) as u32)) };
        // Passed over: what floats above everything, the taskbar included, helper windows, and windows of another virtual desktop.
        let is_helper = style.0 & (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0;
        if is_visible && !is_helper && !is_minimized(window) && !is_fuse(window) && !is_cloaked(window) {
            return Some(window);
        }
    }
}

fn is_cloaked(window: HWND) -> bool {
    let mut hidden = 0u32;
    // SAFETY: `hidden` is valid for writes and its size is given.
    unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut hidden).cast(), size_of::<u32>() as u32) }.is_ok() && hidden != 0
}

fn bounds(window: HWND) -> Option<PixelRect> {
    let mut frame = RECT::default();
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: everything written to is valid and its size is given.
    unsafe {
        // The frame Windows draws; GetWindowRect would add the invisible resize border.
        let drawn = DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut frame).cast(), size_of::<RECT>() as u32);
        if drawn.is_err() {
            GetWindowRect(window, &mut frame).ok()?;
        }
        GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut monitor).ok().ok()?;
    }
    let rect = |r: RECT| PixelRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
    rect(frame).intersect(rect(monitor.rcMonitor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_and_every_taskbar_are_no_window_to_adjust() {
        assert!(["Progman", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].into_iter().all(is_desktop_class));
        assert!(!is_desktop_class("Chrome_WidgetWin_1"));
    }
}
