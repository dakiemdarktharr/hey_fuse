//! Captures one window without whatever lies on top of it. A screen copy of the window's rectangle would also take any other
//! window over it, such as a private chat, and send it on; so when anything covers the window, its own pixels are used.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use fuse_contracts::{Cancel, PixelRect, WindowHandle};

use crate::win::{self, DpiView, pixels, windows_on_screen as on_screen};

#[cfg(test)]
mod tests;

/// Why a window gave no picture. The texts are for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Cancelled,
    NotResponding(String),
    Failed(String),
}

impl From<windows::core::Error> for Trouble {
    fn from(e: windows::core::Error) -> Self {
        Self::Failed(e.to_string())
    }
}

/// What kept a window from being captured, so the user is told what to do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    ClosedOrMinimized,
    OffScreen,
    Hidden,
    Covered,
    Unknown,
}

/// Another top-level window above the target, as Windows stacks them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WindowAbove {
    handle: WindowHandle,
    /// None when it has no size.
    bounds: Option<PixelRect>,
    is_visible: bool,
    is_minimized: bool,
    is_cloaked: bool,
    is_fuse: bool,
    is_owned_by_target: bool,
}

/// The part of the window's frame that is on its monitor, in screen pixels. None when it is gone, minimized or on no monitor.
pub fn visible_bounds(window: WindowHandle) -> Option<PixelRect> {
    if !on_screen::exists(window) || on_screen::is_minimized(window) {
        return None;
    }
    on_screen::frame(window)?.intersect(win::monitor_of(window)?)
}

/// Why a capture of the window failed, looked up after it did. What is true of the window itself comes before what lies over it.
/// Windows of `own_process` never count as covering, since captures leave Fuse's own out.
pub fn obstacle(window: WindowHandle, own_process: u32) -> Obstacle {
    if !on_screen::exists(window) || on_screen::is_minimized(window) || on_screen::frame(window).is_none() {
        return Obstacle::ClosedOrMinimized;
    }
    if !on_screen::is_visible(window) || on_screen::is_cloaked(window) {
        return Obstacle::Hidden;
    }
    let Some(visible) = visible_bounds(window) else { return Obstacle::OffScreen };
    match is_covered(window, visible, own_process) {
        Ok(true) => Obstacle::Covered,
        _ => Obstacle::Unknown,
    }
}

/// Whether anything that would show in a screen copy lies over the visible part. Fuse's own windows do not count, since
/// captures leave them out, and neither do the window's own dialogs and menus. Anything unsure counts as covering.
fn covers(above: &[WindowAbove], visible: PixelRect) -> bool {
    above.iter().any(|w| {
        w.is_visible
            && !w.is_minimized
            && !w.is_cloaked
            && !w.is_fuse
            && !w.is_owned_by_target
            && w.bounds.is_some_and(|b| b.intersect(visible).is_some())
    })
}

fn is_covered(window: WindowHandle, visible: PixelRect, own_process: u32) -> Result<bool, Trouble> {
    // When Windows cannot say what is above, something may be.
    Ok(windows_above(window, own_process)?.is_none_or(|above| covers(&above, visible)))
}

/// Whether a screen copy of the visible part would show this window and nothing else. Not when anything lies over it,
/// nor when what is behind it can show through, nor when it is hidden, cloaked or on another desktop than the one on screen,
/// since the screen would then show something else in its place.
pub fn screen_shows_only_it(window: WindowHandle, visible: PixelRect, own_process: u32) -> Result<bool, Trouble> {
    let is_plain = on_screen::is_visible(window)
        && !on_screen::is_cloaked(window)
        && !on_screen::shows_through(window)
        && on_screen::is_on_input_desktop(window);
    Ok(is_plain && !is_covered(window, visible, own_process)?)
}

/// The top-level windows over the target on its own desktop, topmost first. None when they would not stand still to be counted.
fn windows_above(target: WindowHandle, own_process: u32) -> Result<Option<Vec<WindowAbove>>, Trouble> {
    let mut listed = vec![];
    on_screen::each_window_beside(target, |window| {
        listed.push(window);
        true
    })?;
    let Some(place) = listed.iter().position(|w| *w == target) else {
        return Err(Trouble::Failed("The window is not among the windows on its desktop.".into()));
    };
    let Some(mut above) = on_screen::unlisted_in_front(target, &listed) else { return Ok(None) };
    above.extend(&listed[..place]);
    let look = |window| WindowAbove {
        handle: window,
        bounds: on_screen::frame(window),
        is_visible: on_screen::is_visible(window),
        is_minimized: on_screen::is_minimized(window),
        is_cloaked: on_screen::is_cloaked(window),
        is_fuse: on_screen::process_of(window) == own_process,
        is_owned_by_target: on_screen::is_owned_by(window, target),
    };
    Ok(Some(above.into_iter().map(look).collect()))
}

/// The window's own pixels inside `visible`, as the window draws them, whatever covers it. Needs [`DpiView::physical_pixels`].
pub fn own_pixels(window: WindowHandle, visible: PixelRect, patience: Duration, cancel: &Cancel) -> Result<Vec<u8>, Trouble> {
    if on_screen::is_hung(window) {
        return Err(Trouble::NotResponding("The window is not responding.".into()));
    }
    let whole = on_screen::whole(window)?;
    let pixels = with_patience(move || render_at_its_own_scale(window, whole), patience, cancel)?;
    let cut = crop(&pixels, whole, visible)?;
    if is_blank(&cut) { Err(Trouble::Failed("The window rendered nothing.".into())) } else { Ok(cut) }
}

/// Runs work that waits on another program's window on a thread of its own, since nothing can interrupt that wait. When the
/// window does not answer in time the thread is left behind; it frees what it holds once the window answers or closes.
fn with_patience<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Trouble> + Send + 'static,
    patience: Duration,
    cancel: &Cancel,
) -> Result<T, Trouble> {
    let (done, answer) = mpsc::channel();
    let called_off = done.clone();
    let _cancelling = cancel.on_cancel(move || {
        let _ = called_off.send(Err(Trouble::Cancelled));
    });
    thread::Builder::new()
        .name("Fuse window capture".into())
        // Nobody listens any more once the wait was given up.
        .spawn(move || drop(done.send(work())))
        .map_err(|e| Trouble::Failed(e.to_string()))?;
    answer.recv_timeout(patience).unwrap_or_else(|e| match e {
        RecvTimeoutError::Timeout => {
            Err(Trouble::NotResponding(format!("The window did not draw itself within {} s.", patience.as_secs_f64())))
        }
        RecvTimeoutError::Disconnected => Err(Trouble::Failed("Capturing the window stopped unexpectedly.".into())),
    })
}

/// Windows enlarges a window whose app does not know about the monitor's scale, but the app still draws at its own smaller
/// size, and so does PrintWindow. Such a window is drawn at that size and then enlarged, as on the screen.
fn render_at_its_own_scale(window: WindowHandle, whole: PixelRect) -> Result<Vec<u8>, Trouble> {
    let _view = DpiView::of_window(window).map_err(Trouble::Failed)?;
    let own = on_screen::whole(window)?;
    if own.width <= 0 || own.height <= 0 {
        return Err(Trouble::Failed("The window has no size.".into()));
    }
    let pixels = pixels::render_window(window, own.width, own.height)?;
    Ok(stretch(pixels, (own.width as usize, own.height as usize), (whole.width as usize, whole.height as usize)))
}

/// Resizes 32-bit pixels, blending neighbours. The same size gives the same pixels back.
fn stretch(pixels: Vec<u8>, from: (usize, usize), to: (usize, usize)) -> Vec<u8> {
    if from == to {
        return pixels;
    }
    let columns: Vec<_> = (0..to.0).map(|x| between(x, from.0, to.0)).collect();
    let mut result = Vec::with_capacity(to.0 * to.1 * 4);
    for y in 0..to.1 {
        let (top, bottom, down) = between(y, from.1, to.1);
        for &(left, right, across) in &columns {
            for channel in 0..4 {
                let at = |row: usize, column: usize| f64::from(pixels[(row * from.0 + column) * 4 + channel]);
                let upper = at(top, left) * (1.0 - across) + at(top, right) * across;
                let lower = at(bottom, left) * (1.0 - across) + at(bottom, right) * across;
                result.push((upper * (1.0 - down) + lower * down).round_ties_even() as u8);
            }
        }
    }
    result
}

/// The two source pixels around the middle of a target pixel, and how far it is towards the second.
fn between(at: usize, from: usize, to: usize) -> (usize, usize, f64) {
    let last = from - 1;
    let exact = ((at as f64 + 0.5) * from as f64 / to as f64 - 0.5).clamp(0.0, last as f64);
    let first = exact as usize;
    (first, (first + 1).min(last), exact - first as f64)
}

/// Cuts `part` (screen pixels) out of 32-bit pixels covering `whole`.
fn crop(pixels: &[u8], whole: PixelRect, part: PixelRect) -> Result<Vec<u8>, Trouble> {
    if whole.intersect(part) != Some(part) {
        return Err(Trouble::Failed(format!("{part:?} is not inside {whole:?}.")));
    }
    let row_bytes = whole.width as usize * 4;
    let (left, width) = ((part.x - whole.x) as usize * 4, part.width as usize * 4);
    let mut cut = Vec::with_capacity(width * part.height as usize);
    for row in pixels.chunks_exact(row_bytes).skip((part.y - whole.y) as usize).take(part.height as usize) {
        cut.extend_from_slice(&row[left..left + width]);
    }
    Ok(cut)
}

/// A window that cannot be rendered comes out all black; a real window has at least a frame or a title.
fn is_blank(pixels: &[u8]) -> bool {
    pixels.as_chunks::<4>().0.iter().all(|p| p[0] | p[1] | p[2] == 0)
}
