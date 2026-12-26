//! Everything this crate asks of Windows, behind safe functions. The only module with `unsafe`.

use std::ffi::c_void;
use std::path::PathBuf;

use fuse_contracts::{PixelPoint, PixelRect, WindowHandle};
use windows::Win32::Foundation::{HWND, POINT, RECT, SYSTEMTIME};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{FOLDERID_Pictures, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};
use windows::core::HSTRING;

#[cfg(test)]
pub mod hidden_desktop;
pub mod hooks;
pub mod integrity;
pub mod pixels;
pub mod windows_on_screen;

fn hwnd(window: WindowHandle) -> HWND {
    HWND(window as *mut c_void)
}

fn rect(r: RECT) -> PixelRect {
    PixelRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Changes how this thread sees sizes and places until dropped.
pub struct DpiView(DPI_AWARENESS_CONTEXT);

impl DpiView {
    /// Makes this thread see physical pixels whatever the process is set to.
    pub fn physical_pixels() -> Result<Self, String> {
        Self::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            .ok_or_else(|| "Windows refused per-monitor DPI awareness for this thread.".into())
    }

    /// Makes this thread see what the window's own app sees.
    pub fn of_window(window: WindowHandle) -> Result<Self, String> {
        // SAFETY: a stale handle gives an invalid context, which `enter` refuses.
        Self::enter(unsafe { GetWindowDpiAwarenessContext(hwnd(window)) })
            .ok_or_else(|| "The window's DPI awareness could not be read.".into())
    }

    fn enter(context: DPI_AWARENESS_CONTEXT) -> Option<Self> {
        // SAFETY: affects only this thread; Windows checks the context.
        let previous = unsafe { SetThreadDpiAwarenessContext(context) };
        (!previous.0.is_null()).then_some(Self(previous))
    }
}

impl Drop for DpiView {
    fn drop(&mut self) {
        // SAFETY: the context came from Windows, on this thread: the raw pointer keeps the view from being sent to another.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

/// The monitor containing the point, or the nearest one. Needs [`DpiView::physical_pixels`].
pub fn monitor_at(at: PixelPoint) -> Option<PixelRect> {
    // SAFETY: takes no pointers.
    monitor_bounds(unsafe { MonitorFromPoint(POINT { x: at.x, y: at.y }, MONITOR_DEFAULTTONEAREST) })
}

/// The monitor a window is on, or the nearest one.
pub fn monitor_of(window: WindowHandle) -> Option<PixelRect> {
    // SAFETY: takes no pointers; a stale handle gives the nearest monitor or none.
    monitor_bounds(unsafe { MonitorFromWindow(hwnd(window), MONITOR_DEFAULTTONEAREST) })
}

fn monitor_bounds(monitor: HMONITOR) -> Option<PixelRect> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is valid for writes and says its size.
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then(|| rect(info.rcMonitor))
}

/// The rectangle around all monitors. Needs [`DpiView::physical_pixels`].
pub fn desktop() -> PixelRect {
    // SAFETY: takes no pointers.
    let metric = |index| unsafe { GetSystemMetrics(index) };
    PixelRect::new(metric(SM_XVIRTUALSCREEN), metric(SM_YVIRTUALSCREEN), metric(SM_CXVIRTUALSCREEN), metric(SM_CYVIRTUALSCREEN))
}

/// Milliseconds since Windows started; wraps after 49 days.
pub fn tick() -> u32 {
    // SAFETY: takes nothing.
    unsafe { GetTickCount() }
}

pub fn local_time() -> SYSTEMTIME {
    // SAFETY: takes nothing.
    unsafe { GetLocalTime() }
}

/// For what goes wrong where nobody can be told, such as inside a hook. Seen with a debugger attached.
pub fn trace(text: &str) {
    // SAFETY: the string outlives the call.
    unsafe { OutputDebugStringW(&HSTRING::from(text)) };
}

/// The user's roaming application data folder.
pub fn app_data_folder() -> PathBuf {
    known_folder(&FOLDERID_RoamingAppData)
}
pub fn pictures_folder() -> PathBuf {
    known_folder(&FOLDERID_Pictures)
}

fn known_folder(id: &windows::core::GUID) -> PathBuf {
    // SAFETY: Windows allocates the string, also when it fails, and we free it after copying.
    unsafe {
        let Ok(path) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) else { return PathBuf::new() };
        let folder = PathBuf::from(String::from_utf16_lossy(path.as_wide()));
        CoTaskMemFree(Some(path.0 as *const c_void));
        folder
    }
}
