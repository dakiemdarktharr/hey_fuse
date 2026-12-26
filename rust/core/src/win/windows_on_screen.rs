//! Questions about top-level windows, and hiding Fuse's own from captures.

use std::ffi::c_void;

use fuse_contracts::{PixelRect, WindowHandle};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_TRANSIENTWINDOW, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_SYSTEMBACKDROP_TYPE, DWMWINDOWATTRIBUTE, DwmFlush,
    DwmGetWindowAttribute,
};
use windows::Win32::System::StationsAndDesktops::{
    DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, EnumDesktopWindows, GetThreadDesktop, GetUserObjectInformationW, HDESK, OpenInputDesktop,
    UOI_NAME,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowDisplayAffinity, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    WINDOW_DISPLAY_AFFINITY, WS_EX_LAYERED,
};
use windows::core::{BOOL, Owned, Result};

use super::{hwnd, rect};

// SAFETY, for the one-line questions below: Windows checks the handle, and a stale one only gives a "no" or an error.

/// Whether the window still exists.
pub fn exists(window: WindowHandle) -> bool {
    unsafe { IsWindow(Some(hwnd(window))) }.as_bool()
}
pub fn is_minimized(window: WindowHandle) -> bool {
    unsafe { IsIconic(hwnd(window)) }.as_bool()
}
pub fn is_visible(window: WindowHandle) -> bool {
    unsafe { IsWindowVisible(hwnd(window)) }.as_bool()
}
pub fn is_hung(window: WindowHandle) -> bool {
    unsafe { IsHungAppWindow(hwnd(window)) }.as_bool()
}

/// Hidden by Windows though its app shows it, as on another virtual desktop.
pub fn is_cloaked(window: WindowHandle) -> bool {
    attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|how| how != 0)
}

/// Whether what is behind the window can show through it: a layered window, or an acrylic backdrop.
pub fn shows_through(window: WindowHandle) -> bool {
    let style = unsafe { GetWindowLongPtrW(hwnd(window), GWL_EXSTYLE) };
    style as u32 & WS_EX_LAYERED.0 != 0 || attribute::<i32>(window, DWMWA_SYSTEMBACKDROP_TYPE) == Some(DWMSBT_TRANSIENTWINDOW.0)
}

/// The whole window rectangle, with its invisible resize border.
pub fn whole(window: WindowHandle) -> Result<PixelRect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd(window), &mut r) }?;
    Ok(rect(r))
}

/// The frame Windows draws, or None when the window is gone or has no size.
pub fn frame(window: WindowHandle) -> Option<PixelRect> {
    let bounds = attribute::<RECT>(window, DWMWA_EXTENDED_FRAME_BOUNDS).map(rect).or_else(|| whole(window).ok())?;
    (bounds.width > 0 && bounds.height > 0).then_some(bounds)
}

/// `T` must be the plain type Windows documents for the attribute.
fn attribute<T: Default>(window: WindowHandle, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    // SAFETY: `value` is valid for writes of the size given, and only plain numbers are asked for.
    unsafe { DwmGetWindowAttribute(hwnd(window), which, &mut value as *mut T as *mut c_void, size_of::<T>() as u32) }.ok()?;
    Some(value)
}

/// The window's thread and process.
fn owner(window: WindowHandle) -> (u32, u32) {
    let mut process = 0;
    // SAFETY: `process` is valid for writes.
    let thread = unsafe { GetWindowThreadProcessId(hwnd(window), Some(&mut process)) };
    (thread, process)
}
pub fn process_of(window: WindowHandle) -> u32 {
    owner(window).1
}

/// Whether the window is a dialog or menu of the other one, directly or through others.
pub fn is_owned_by(window: WindowHandle, target: WindowHandle) -> bool {
    let owner = |window: &WindowHandle| unsafe { GetWindow(hwnd(*window), GW_OWNER) }.ok().map(|owner| owner.0 as WindowHandle);
    std::iter::successors(owner(&window), owner).any(|owner| owner == target)
}

fn desktop_of(window: WindowHandle) -> Option<HDESK> {
    // Not ours to close: Windows gives the thread's own handle.
    unsafe { GetThreadDesktop(owner(window).0) }.ok()
}

/// Whether the window is on the desktop the user sees. False also when that desktop can't be opened, such as while a UAC prompt is up.
pub fn is_on_input_desktop(window: WindowHandle) -> bool {
    // SAFETY: the opened desktop is ours to close.
    let Ok(input) = (unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS).map(|d| Owned::new(d)) }) else {
        return false;
    };
    let name = desktop_name(*input);
    name.is_some() && name == desktop_of(window).and_then(desktop_name)
}

fn desktop_name(desktop: HDESK) -> Option<Vec<u16>> {
    let mut text = [0u16; 256];
    let mut bytes = 0;
    // SAFETY: `text` is valid for writes of the size given.
    unsafe {
        let buffer = Some(text.as_mut_ptr() as *mut c_void);
        GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, buffer, size_of_val(&text) as u32, Some(&mut bytes)).ok()?;
    }
    Some(text.into_iter().take_while(|c| *c != 0).collect())
}

/// Goes through the top-level windows on `target`'s desktop, topmost first, until `each` returns false. Stopping early may read as
/// an error, since Windows does not tell the two apart.
pub fn each_window_beside(target: WindowHandle, mut each: impl FnMut(WindowHandle) -> bool) -> Result<()> {
    each_window(desktop_of(target), &mut each)
}

/// The windows in front of `target` that [`each_window_beside`] leaves out: notifications, Start, search and the like, which Windows
/// does not list for ordinary programs. Only looked for on this thread's own desktop; Windows has no way to ask about another.
/// None when the windows kept changing places, so that nobody can say what is in front.
pub fn unlisted_in_front(target: WindowHandle, listed: &[WindowHandle]) -> Option<Vec<WindowHandle>> {
    // SAFETY: takes nothing.
    let own = unsafe { GetThreadDesktop(GetCurrentThreadId()) }.ok().and_then(desktop_name);
    if own.is_none() || own != desktop_of(target).and_then(desktop_name) {
        return Some(vec![]);
    }
    // SAFETY: a window that closed meanwhile only ends the walk.
    let next = |after: &HWND| unsafe { FindWindowExW(None, Some(*after), None, None) }.ok();
    // The order can change under the walk, so it must not be able to go on for ever. One that ends before the target has not seen all.
    (0..WALKS).find_map(|_| {
        let mut unlisted = vec![];
        for window in std::iter::successors(next(&HWND::default()), next).take(MOST_WINDOWS).map(|w| w.0 as WindowHandle) {
            if window == target {
                return Some(unlisted);
            }
            if !listed.contains(&window) {
                unlisted.push(window);
            }
        }
        None
    })
}

const MOST_WINDOWS: usize = 20_000;
const WALKS: usize = 4;

/// `None` stands for this thread's desktop.
fn each_window(desktop: Option<HDESK>, mut each: &mut dyn FnMut(WindowHandle) -> bool) -> Result<()> {
    let argument = LPARAM(&raw mut each as isize);
    // SAFETY: Windows calls `visit` only before this returns, so the closure behind `argument` is alive and used by nobody else.
    unsafe {
        match desktop {
            Some(_) => EnumDesktopWindows(desktop, Some(visit), argument),
            None => EnumWindows(Some(visit), argument),
        }
    }
}

unsafe extern "system" fn visit(window: HWND, argument: LPARAM) -> BOOL {
    // SAFETY: `each_window` passes a pointer to its closure reference.
    let each = unsafe { &mut *(argument.0 as *mut &mut dyn FnMut(WindowHandle) -> bool) };
    each(window.0 as WindowHandle).into()
}

fn own_visible_windows() -> Result<Vec<WindowHandle>> {
    let mut own = vec![];
    each_window(None, &mut |window| {
        if process_of(window) == std::process::id() && is_visible(window) {
            own.push(window);
        }
        true
    })?;
    Ok(own)
}

/// Keeps this process's windows out of screen copies until dropped. Only while copying, so the user can still record or share
/// Fuse itself.
pub struct FuseHidden(Vec<(WindowHandle, u32)>);

impl FuseHidden {
    pub fn hide() -> Result<Self> {
        // Filled in place, so that a failure part-way still puts back what was changed.
        let mut hidden = Self(vec![]);
        for window in own_visible_windows()? {
            let mut affinity = 0;
            // SAFETY: `affinity` is valid for writes; the windows are this process's own.
            let known = unsafe { GetWindowDisplayAffinity(hwnd(window), &mut affinity) };
            if known.is_ok() && affinity == WDA_EXCLUDEFROMCAPTURE.0 {
                continue;
            }
            match unsafe { SetWindowDisplayAffinity(hwnd(window), WDA_EXCLUDEFROMCAPTURE) } {
                Ok(()) => hidden.0.push((window, affinity)),
                // A window that closed meanwhile is fine; one still on screen would end up in the image.
                Err(e) if is_visible(window) => return Err(e),
                Err(_) => {}
            }
        }
        if !hidden.0.is_empty() {
            // The first flush may only finish a frame composed before the change.
            // SAFETY: takes nothing.
            unsafe {
                DwmFlush()?;
                DwmFlush()?;
            }
        }
        Ok(hidden)
    }
}

impl Drop for FuseHidden {
    fn drop(&mut self) {
        for (window, affinity) in &self.0 {
            // SAFETY: fails only when the window closed meanwhile, which is fine.
            let _ = unsafe { SetWindowDisplayAffinity(hwnd(*window), WINDOW_DISPLAY_AFFINITY(*affinity)) };
        }
    }
}
