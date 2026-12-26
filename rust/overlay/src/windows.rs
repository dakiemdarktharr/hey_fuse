//! Fuse's separate windows: ordinary ones that stand in the taskbar, with Fuse's own look.

pub(crate) mod dialogs;
#[cfg(test)]
mod sheet;
pub(crate) mod title_bar;

use std::rc::Rc;

use fuse_contracts::{Outcome, PixelPoint, PixelRect};
use fuse_ui::{El, Frame, Ordinary, Size};

use crate::placement::{MonitorArea, monitor_at};

fn no_window(error: ::windows::core::Error) -> fuse_contracts::Fail {
    fuse_contracts::Fail::new("Windows did not give Fuse a window to draw in. Restart Fuse.", error.to_string())
}

/// Three fifths of the screen each way, in its middle.
pub(crate) fn three_fifths(monitor: &MonitorArea) -> PixelRect {
    let b = monitor.bounds;
    let part = |whole: i32| (whole as f64 * 0.6).round_ties_even() as i32;
    let (width, height) = (part(b.width), part(b.height));
    PixelRect::new(b.x + (b.width - width) / 2, b.y + (b.height - height) / 2, width, height)
}

/// A large window that is all content, hidden until it is shown. It can be resized at its edges, and what is in it moves it.
pub(crate) fn large(monitors: &[MonitorArea], near: PixelPoint, title: &str, least: Size, root: El) -> Outcome<Rc<Ordinary>> {
    let frame = Frame { title: title.into(), caption: 0.0, border: Some(6.0), least };
    let window = Ordinary::on_screen(root, frame).map_err(no_window)?;
    let monitor = monitor_at(monitors, near);
    window.place(three_fifths(&monitor), monitor.scale);
    Ok(window)
}

/// The same without a real window.
#[cfg(test)]
pub(crate) fn large_off_screen(monitors: &[MonitorArea], near: PixelPoint, root: El) -> Rc<Ordinary> {
    let monitor = monitor_at(monitors, near);
    let window = Ordinary::off_screen(root, Frame { border: Some(6.0), ..Default::default() }, monitor.scale);
    window.place(three_fifths(&monitor), monitor.scale);
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_window_is_three_fifths_of_the_screen_in_its_middle() {
        for (screen, place) in [((0, 0, 1920, 1200), (384, 240, 1152, 720)), ((-2560, 100, 2560, 1440), (-2048, 388, 1536, 864))] {
            let r = |(x, y, w, h)| PixelRect::new(x, y, w, h);
            assert_eq!(three_fifths(&MonitorArea { bounds: r(screen), work: r(screen), scale: 1.5 }), r(place));
        }
    }
}
