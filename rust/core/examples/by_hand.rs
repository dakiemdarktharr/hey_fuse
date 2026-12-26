//! Checks that need a real desktop, for a person to run. Not part of the automated tests.
//!   hooks    Installs the real keyboard and mouse hooks and prints events until Enter is pressed here.
//!   capture  Captures the primary monitor in memory, and checks that a window of this process is left out.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, io, thread};

use fuse_contracts::{
    ActivationEvent, ActivationSource, Cancel, Fail, FuseSettings, Outcome, PixelPoint, PixelRect, ScreenCapture, SettingsStore,
};
use fuse_core::{DesktopCapture, HookedActivation};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, GetPixel, ReleaseDC};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, LWA_ALPHA, MSG, PM_REMOVE, PeekMessageW, SW_SHOWNOACTIVATE,
    SetLayeredWindowAttributes, ShowWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct MemorySettings;

impl SettingsStore for MemorySettings {
    fn current(&self) -> FuseSettings {
        FuseSettings::default()
    }
    fn on_change(&self, _: Box<dyn Fn(&FuseSettings) + Send + Sync>) -> Box<dyn Send + Sync> {
        Box::new(())
    }
    fn save(&self, _: FuseSettings) -> Outcome<()> {
        Ok(())
    }
}

fn main() -> Result<ExitCode> {
    match env::args().nth(1).as_deref() {
        Some("hooks") => hooks(),
        Some("capture") => capture(),
        _ => {
            println!("Usage: by_hand hooks | capture");
            Ok(ExitCode::FAILURE)
        }
    }
}

fn explain(fail: Fail) -> String {
    format!("{fail:?}")
}

fn hooks() -> Result<ExitCode> {
    let started = Instant::now();
    let print = move |event| match event {
        ActivationEvent::Drawing(_) => {}
        ActivationEvent::LassoCompleted(lasso) => {
            println!("{:>9.3?}  Loop closed: {:?}{}", started.elapsed(), lasso.bounds, if lasso.is_large() { " -> board" } else { "" });
        }
        other => println!("{:>9.3?}  {other:?}", started.elapsed()),
    };
    let source = HookedActivation::new(Arc::new(MemorySettings), Arc::new(print));
    source.start().map_err(explain)?;
    println!("Hold Ctrl, then Win, then Alt (or hold the Menu key) and circle with the left button. Press Enter here to leave.");
    io::stdin().read_line(&mut String::new())?;
    println!("{:?}", source.health());
    Ok(ExitCode::SUCCESS)
}

fn capture() -> Result<ExitCode> {
    let capture = DesktopCapture::new(Arc::new(MemorySettings), Arc::new(|fail| println!("{fail:?}")));
    let clock = Instant::now();
    let full = capture.capture_monitor(PixelPoint::new(0, 0), &Cancel::new()).map_err(explain)?;
    let (kilobytes, took) = (full.png.len() / 1024, clock.elapsed().as_millis());
    println!("Monitor {:?} -> image {}x{}, {kilobytes} KB, {took} ms", full.screen_bounds, full.width, full.height);

    // SAFETY: plain calls without pointers; the thread keeps this setting until the program ends.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let window = show_window()?;
    // Everything on this thread, so its window answers only between the steps, as in the app while it waits.
    pump(Duration::from_millis(700));
    let area = PixelRect::new(10, 10, 30, 30);
    let before = colour_at(area.center());
    let shot = capture.capture_region(area, &Cancel::new());
    pump(Duration::from_millis(100));
    // The control: the same pixel read without Fuse's exclusion must show the window, or the check proves nothing.
    let after = colour_at(area.center());
    // SAFETY: our own window, on its own thread.
    unsafe { DestroyWindow(window) }?;

    let picture = image::load_from_memory(&shot.map_err(explain)?.png)?.into_rgb8();
    let leaked = picture.get_pixel(15, 15).0 == MAGENTA;
    let is_valid = before == MAGENTA && after == MAGENTA;
    println!("Own window in Fuse's capture: {}", if leaked { "YES (wrong)" } else { "no" });
    println!("Visible to an ordinary capture before and after: {}", if is_valid { "yes" } else { "NO (check is not valid)" });
    Ok(if !leaked && is_valid { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

const MAGENTA: [u8; 3] = [255, 0, 255];

/// Small, on top and see-through-capable like the overlay's. Never takes focus or clicks.
fn show_window() -> Result<HWND> {
    let extra = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    let colour = COLORREF(0xFF00FF);
    // SAFETY: the names are static; the brush and context are freed here.
    unsafe {
        let window = CreateWindowExW(extra, w!("Static"), w!(""), WS_POPUP, 0, 0, 60, 60, None, None, None, None)?;
        SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA)?;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        pump(Duration::from_millis(50));
        let (dc, brush) = (GetDC(Some(window)), CreateSolidBrush(colour));
        FillRect(dc, &RECT { left: 0, top: 0, right: 60, bottom: 60 }, brush);
        let _ = DeleteObject(brush.into());
        ReleaseDC(Some(window), dc);
        Ok(window)
    }
}

/// Lets this thread's window answer for a while.
fn pump(time: Duration) {
    let until = Instant::now() + time;
    while Instant::now() < until {
        let mut message = MSG::default();
        // SAFETY: `message` is valid for writes; what is dispatched is what Windows gave.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn colour_at(at: PixelPoint) -> [u8; 3] {
    // SAFETY: the screen's context is given back at once.
    let colour = unsafe {
        let dc = GetDC(None);
        let colour = GetPixel(dc, at.x, at.y);
        ReleaseDC(None, dc);
        colour
    };
    let [red, green, blue, _] = colour.0.to_le_bytes();
    [red, green, blue]
}
