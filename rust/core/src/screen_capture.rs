//! Captures the desktop in physical pixels. Saves a copy only when the user turned that on.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use std::{fs, io};

use fuse_contracts::{Cancel, Fail, Outcome, PixelPoint, PixelRect, ScreenCapture, Screenshot, SettingsStore, Sink, WindowHandle};

use crate::image_sizing;
use crate::win::{self, DpiView, pixels, windows_on_screen::FuseHidden};
use crate::window_capture::{self as window_capture, Obstacle, Trouble};

#[cfg(test)]
mod tests;

type Pixels = (PixelRect, Vec<u8>);

pub struct DesktopCapture {
    settings: Arc<dyn SettingsStore>,
    on_save_failed: Sink<Fail>,
    turn: Turn,
    is_save_failing: AtomicBool,
    /// The process whose windows never count as covering a window. Tests that own the windows they capture change it.
    pub(crate) own_process: u32,
    /// How long a window may take to draw itself before the capture gives up on it.
    pub(crate) patience: Duration,
}

impl DesktopCapture {
    /// `on_save_failed` hears that a copy could not be saved. The capture itself still succeeds. It is told once until a copy is
    /// saved again, so a full disk does not repeat it on every capture, and on the capturing thread.
    pub fn new(settings: Arc<dyn SettingsStore>, on_save_failed: Sink<Fail>) -> Self {
        Self {
            settings,
            on_save_failed,
            turn: Turn::default(),
            is_save_failing: AtomicBool::new(false),
            own_process: std::process::id(),
            patience: Duration::from_secs(5),
        }
    }

    /// Where copies go when the user has not chosen a folder.
    pub fn default_folder() -> PathBuf {
        win::pictures_folder().join("Fuse")
    }

    fn capture(&self, cancel: &Cancel, take: impl FnOnce() -> Outcome<Pixels>) -> Outcome<Screenshot> {
        let _turn = self.turn.wait(cancel)?;
        let (area, pixels) = {
            let _view = DpiView::physical_pixels().map_err(unexpected)?;
            take()?
        };
        cancel.check()?;
        let (width, height) = image_sizing::fit(area.width, area.height);
        let png = pixels::encode_png(&pixels, (area.width, area.height), (width, height)).map_err(unexpected)?;
        self.save_if_enabled(&png);
        Ok(Screenshot::new(png, width, height, area))
    }

    /// Saving the copy is a side matter: it never fails the capture.
    fn save_if_enabled(&self, png: &[u8]) {
        let settings = self.settings.current();
        if !settings.save_screenshots {
            return;
        }
        let folder = settings.screenshot_folder.unwrap_or_else(Self::default_folder);
        let now = win::local_time();
        let name = format!(
            "Fuse {:04}-{:02}-{:02} {:02}-{:02}-{:02}-{:03}.png",
            now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
        );
        match fs::create_dir_all(&folder).and_then(|()| fs::write(folder.join(name), png)) {
            Ok(()) => self.is_save_failing.store(false, Relaxed),
            Err(e) if !self.is_save_failing.swap(true, Relaxed) => {
                let why = windows_message(&e);
                let message = format!("Could not save the screenshot to {}: {why} Fuse goes on without the copy.", folder.display());
                (self.on_save_failed)(Fail::new(message, e.to_string()));
            }
            Err(_) => {}
        }
    }

    fn take_window(&self, window: WindowHandle, cancel: &Cancel) -> Result<Pixels, Trouble> {
        let shows_only_it = |visible| window_capture::screen_shows_only_it(window, visible, self.own_process);
        let Some(visible) = window_capture::visible_bounds(window) else {
            return Err(Trouble::Failed("The window has no visible part.".into()));
        };
        if shows_only_it(visible)? {
            let copy = copy_without_fuse(visible)?;
            // Something may have come over it while copying, such as a notification.
            if shows_only_it(visible)? {
                return Ok((visible, copy));
            }
        }
        Ok((visible, window_capture::own_pixels(window, visible, self.patience, cancel)?))
    }

    fn explain(&self, window: WindowHandle, trouble: Trouble) -> Fail {
        match trouble {
            Trouble::Cancelled => Fail::Cancelled,
            Trouble::NotResponding(detail) => Fail::new(
                "This window is not responding, so Fuse couldn't capture it and nothing was sent. Wait until that app works again, then try again.",
                detail,
            ),
            Trouble::Failed(detail) => Fail::new(message_for(window_capture::obstacle(window, self.own_process)), detail),
        }
    }
}

impl ScreenCapture for DesktopCapture {
    fn capture_monitor(&self, at: PixelPoint, cancel: &Cancel) -> Outcome<Screenshot> {
        self.capture(cancel, || {
            let monitor = win::monitor_at(at).ok_or_else(|| unexpected(format!("Windows did not report a monitor at {at:?}.")))?;
            screen(monitor)
        })
    }

    /// Parts of the region outside every monitor are left out; [`Screenshot::screen_bounds`] says what was captured.
    fn capture_region(&self, region: PixelRect, cancel: &Cancel) -> Outcome<Screenshot> {
        self.capture(cancel, || screen(clip(region, win::desktop())?))
    }

    /// Captures one window and nothing else: the part of its frame on its monitor, which [`Screenshot::screen_bounds`] gives, so
    /// points map to the screen as for any capture. When no other window lies over it this is a screen copy, exactly what the user
    /// sees. When another window covers any of it, or what is behind it could show through, the window's own pixels are rendered
    /// instead, so another window never ends up in the image. Fuse's own windows are left out either way.
    fn capture_window(&self, window: WindowHandle, cancel: &Cancel) -> Outcome<Screenshot> {
        self.capture(cancel, || self.take_window(window, cancel).map_err(|trouble| self.explain(window, trouble)))
    }
}

fn message_for(obstacle: Obstacle) -> &'static str {
    match obstacle {
        Obstacle::ClosedOrMinimized => "The window closed or was minimized before Fuse could capture it. Open it again and try again.",
        Obstacle::OffScreen => "This window is outside every screen, so Fuse couldn't capture it. Move it onto a screen, then try again.",
        Obstacle::Hidden => {
            "This window is hidden or on another virtual desktop, so Fuse couldn't capture it and nothing was sent. Switch to it, then try again."
        }
        Obstacle::Covered => {
            "Another window is over this one and Fuse couldn't capture it on its own, so nothing was sent. Minimize or move the other window, then try again."
        }
        Obstacle::Unknown => "Fuse couldn't capture this window, so nothing was sent. Try again, or open what it shows in another window.",
    }
}

/// For failures the user can do nothing special about; the words are the ones the app has always used for them.
fn unexpected(detail: impl ToString) -> Fail {
    Fail::new("Something went wrong and Fuse couldn't finish. Try again.", detail.to_string())
}

/// What Windows says about a failed file operation, without the number Rust adds.
pub(crate) fn windows_message(e: &io::Error) -> String {
    let text = e.to_string();
    match text.rfind(" (os error ") {
        Some(end) => text[..end].to_owned(),
        None => text,
    }
}

fn screen(area: PixelRect) -> Outcome<Pixels> {
    Ok((area, copy_without_fuse(area).map_err(unexpected)?))
}

fn copy_without_fuse(area: PixelRect) -> windows::core::Result<Vec<u8>> {
    let _hidden = FuseHidden::hide()?;
    pixels::copy_screen(area)
}

fn clip(region: PixelRect, desktop: PixelRect) -> Outcome<PixelRect> {
    region.intersect(desktop).ok_or_else(|| unexpected(format!("The region {region:?} is not on any monitor.")))
}

/// Lets one capture run at a time. A caller that is cancelled while waiting leaves at once.
#[derive(Default)]
struct Turn(Arc<(Mutex<bool>, Condvar)>);

impl Turn {
    fn wait(&self, cancel: &Cancel) -> Outcome<TurnGuard<'_>> {
        let (is_taken, changed) = &*self.0;
        let shared = self.0.clone();
        let _waking = cancel.on_cancel(move || {
            // Under the lock, so that it can't fall between a waiter's check and its sleep.
            let _is_taken = shared.0.lock().unwrap();
            shared.1.notify_all();
        });
        let mut is_taken = changed.wait_while(is_taken.lock().unwrap(), |is_taken| *is_taken && !cancel.is_cancelled()).unwrap();
        cancel.check()?;
        *is_taken = true;
        Ok(TurnGuard(self))
    }
}

struct TurnGuard<'a>(&'a Turn);

impl Drop for TurnGuard<'_> {
    fn drop(&mut self) {
        let (is_taken, changed) = &*self.0.0;
        *is_taken.lock().unwrap() = false;
        changed.notify_all();
    }
}
