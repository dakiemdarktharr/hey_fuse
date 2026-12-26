//! Everything this crate asks of Windows, behind safe functions. The only module with `unsafe`.

use std::ffi::c_void;
use std::os::windows::io::{FromRawHandle, OwnedHandle};

use fuse_contracts::{PixelPoint, PixelRect, WindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Globalization::{NormalizationD, NormalizeString};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GA_ROOT, GA_ROOTOWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetWindowLongPtrW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_LAYERED, WindowFromPoint,
};
use windows::core::BOOL;

use crate::window_stack::TopWindow;

pub mod automation;
#[cfg(test)]
pub mod sample_window;

fn hwnd(window: WindowHandle) -> HWND {
    HWND(window as *mut c_void)
}

fn rect(r: RECT) -> PixelRect {
    PixelRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Makes this thread see physical pixels, whatever the process is set to, until dropped.
pub struct PhysicalPixels(DPI_AWARENESS_CONTEXT);

impl PhysicalPixels {
    pub fn enter() -> Result<Self, String> {
        // SAFETY: affects only this thread; Windows checks the context.
        let previous = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        if previous.0.is_null() { Err("Windows refused per-monitor DPI awareness for this thread.".into()) } else { Ok(Self(previous)) }
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        // SAFETY: the context came from Windows, on this thread: the raw pointer keeps the value from being sent to another.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

/// The monitor containing the point, or the nearest one. Needs [`PhysicalPixels`].
pub fn monitor_at(at: PixelPoint) -> Option<PixelRect> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is valid for writes and says its size.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: at.x, y: at.y }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).as_bool().then(|| rect(info.rcMonitor))
    }
}

// SAFETY, for the questions about windows below: Windows checks the handle, and a stale one only gives a "no", an error or nothing.

/// The top-level window a click at this point would reach.
pub fn root_at(p: PixelPoint) -> WindowHandle {
    unsafe { GetAncestor(WindowFromPoint(POINT { x: p.x, y: p.y }), GA_ROOT) }.0 as WindowHandle
}

/// The top-level windows the user can see, topmost first. Needs [`PhysicalPixels`].
pub fn windows_on_screen() -> Vec<TopWindow> {
    collect(|each, argument| {
        // An error only says that a window closed meanwhile. SAFETY: `collect` gives a matching pair.
        let _ = unsafe { EnumWindows(each, argument) };
    })
    .into_iter()
    .filter_map(describe)
    .collect()
}

/// The visible child windows in which Chromium and Electron apps show a page.
pub fn page_windows(window: WindowHandle) -> Vec<WindowHandle> {
    let mut children = collect(|each, argument| {
        // SAFETY: `collect` gives a matching pair.
        let _ = unsafe { EnumChildWindows(Some(hwnd(window)), each, argument) };
    });
    children.retain(|child| is_visible(*child) && class_name(*child) == "Chrome_RenderWidgetHostHWND");
    children
}

type EachWindow = Option<unsafe extern "system" fn(HWND, LPARAM) -> BOOL>;

/// Runs a call that goes through windows, and lists them in its order.
fn collect(go_through: impl FnOnce(EachWindow, LPARAM)) -> Vec<WindowHandle> {
    unsafe extern "system" fn add(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: the address of `found` below, which outlives the call that runs this and is used by nobody else meanwhile.
        unsafe { &mut *(found.0 as *mut Vec<WindowHandle>) }.push(window.0 as WindowHandle);
        true.into()
    }
    let mut found = vec![];
    go_through(Some(add), LPARAM(&raw mut found as isize));
    found
}

fn is_visible(window: WindowHandle) -> bool {
    unsafe { IsWindowVisible(hwnd(window)) }.as_bool()
}

fn class_name(window: WindowHandle) -> String {
    let mut text = [0; 256];
    let length = unsafe { GetClassNameW(hwnd(window), &mut text) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

fn title(window: WindowHandle) -> String {
    let mut text = [0; 512];
    let length = unsafe { GetWindowTextW(hwnd(window), &mut text) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

/// None for windows the user cannot see.
pub fn describe(window: WindowHandle) -> Option<TopWindow> {
    if !is_visible(window) || unsafe { IsIconic(hwnd(window)) }.as_bool() {
        return None;
    }
    // Cloaked: on another virtual desktop, or a suspended store app.
    if attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|how| how != 0) {
        return None;
    }
    // Unlike GetWindowRect, this leaves out the invisible resize border.
    let bounds = rect(attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS)?);
    if bounds.width <= 0 || bounds.height <= 0 {
        return None;
    }
    let mut process = 0;
    let (owner, style) = unsafe {
        GetWindowThreadProcessId(hwnd(window), Some(&mut process));
        (GetAncestor(hwnd(window), GA_ROOTOWNER), GetWindowLongPtrW(hwnd(window), GWL_EXSTYLE))
    };
    Some(TopWindow {
        handle: window,
        owner: owner.0 as WindowHandle,
        process,
        class: class_name(window),
        title: title(window),
        bounds,
        is_layered: style as u32 & WS_EX_LAYERED.0 != 0,
    })
}

/// `T` must be the plain type Windows documents for the attribute.
fn attribute<T: Default>(window: WindowHandle, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    // SAFETY: `value` is valid for writes of the size given, and only plain numbers are asked for.
    unsafe { DwmGetWindowAttribute(hwnd(window), which, (&raw mut value).cast(), size_of::<T>() as u32) }.ok()?;
    Some(value)
}

/// The program's file name without ".exe". Empty when it closed since its window was listed.
pub fn process_name(id: u32) -> String {
    // SAFETY: the snapshot handle is owned and closed once; `entry` says its size and outlives the calls.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return String::new() };
        let _close = OwnedHandle::from_raw_handle(snapshot.0);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            if entry.th32ProcessID == id {
                return without_exe(&entry.szExeFile);
            }
            next = Process32NextW(snapshot, &mut entry);
        }
    }
    String::new()
}

fn without_exe(file: &[u16]) -> String {
    let mut name = String::from_utf16_lossy(file.split(|c| *c == 0).next().unwrap_or_default());
    if name.to_ascii_lowercase().ends_with(".exe") {
        name.truncate(name.len() - 4);
    }
    name
}

/// Unicode form D: accents apart from their letters. None for text Windows cannot convert.
pub fn decomposed(text: &str) -> Option<String> {
    if text.is_ascii() {
        return Some(text.into());
    }
    let source: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: the slice is passed with its length.
    let guess = unsafe { NormalizeString(NormalizationD, &source, None) };
    let mut room = vec![0; usize::try_from(guess).unwrap_or(0).max(source.len())];
    // The first answer is only an estimate. When the room turns out too small, Windows says how much more it takes.
    for _ in 0..10 {
        // SAFETY: as above, for both slices.
        let length = unsafe { NormalizeString(NormalizationD, &source, Some(&mut room)) };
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

    #[test]
    fn programs_are_known_by_their_file_name() {
        let own = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().into_owned();
        assert_eq!(process_name(std::process::id()), own);
        assert_eq!(process_name(u32::MAX), "");
        let file = |name: &str| without_exe(&name.encode_utf16().chain([0, 7]).collect::<Vec<_>>());
        assert_eq!((file("POWERPNT.EXE"), file("tool.com")), ("POWERPNT".into(), "tool.com".into()));
    }
}
