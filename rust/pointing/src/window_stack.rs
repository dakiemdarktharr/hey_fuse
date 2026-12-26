//! The windows on screen from top to bottom, without Fuse's own, which are never in a screenshot either.

use fuse_contracts::{PixelPoint, PixelRect, WindowHandle};

use crate::win;

#[derive(Clone, Debug, PartialEq)]
pub struct TopWindow {
    pub handle: WindowHandle,
    /// The window at the top of its owner chain: the app's main window for a dialog or an open menu.
    pub owner: WindowHandle,
    pub process: u32,
    pub class: String,
    pub title: String,
    pub bounds: PixelRect,
    /// May have see-through pixels, so its rectangle alone does not say what it hides.
    pub is_layered: bool,
}

/// Which window Windows itself would give a click at a point.
type HitTest = Box<dyn Fn(PixelPoint) -> WindowHandle + Send + Sync>;

pub struct WindowStack {
    windows: Vec<TopWindow>,
    hit_test: HitTest,
}

impl WindowStack {
    pub fn new(windows: Vec<TopWindow>, hit_test: impl Fn(PixelPoint) -> WindowHandle + Send + Sync + 'static) -> Self {
        Self { windows, hit_test: Box::new(hit_test) }
    }

    /// `ignore_process` is Fuse's own.
    pub fn read(ignore_process: u32) -> Self {
        Self::new(win::windows_on_screen().into_iter().filter(|w| w.process != ignore_process).collect(), win::root_at)
    }

    pub fn at(&self, p: PixelPoint) -> Option<&TopWindow> {
        self.windows.iter().find(|w| self.shows(w, p))
    }

    /// The app's main window for a dialog or menu of it, and for any other window the window itself.
    pub fn main_of<'a>(&'a self, window: &'a TopWindow) -> &'a TopWindow {
        self.windows.iter().find(|w| w.handle == window.owner).unwrap_or(window)
    }

    /// The app's windows on this monitor that belong together: its main window, dialogs and open menus, topmost first.
    pub fn family(&self, window: &TopWindow, monitor: PixelRect) -> Vec<TopWindow> {
        let belongs = |w: &&TopWindow| {
            w.process == window.process && (w.owner == window.owner || w.handle == window.owner) && w.bounds.intersect(monitor).is_some()
        };
        self.windows.iter().filter(belongs).cloned().collect()
    }

    /// Whether the user sees this window at the point, rather than another one lying over it.
    pub fn is_visible_at(&self, window: &TopWindow, p: PixelPoint) -> bool {
        self.windows.iter().find(|w| w.handle == window.handle || self.shows(w, p)).is_some_and(|w| w.handle == window.handle)
    }

    /// Windows itself knows whether a layered window is see-through at a pixel, as click-through overlays are.
    fn shows(&self, w: &TopWindow, p: PixelPoint) -> bool {
        w.bounds.contains(p) && (!w.is_layered || (self.hit_test)(p) == w.handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: PixelRect = PixelRect::new(0, 0, 1920, 1200);

    fn window(handle: WindowHandle, bounds: PixelRect) -> TopWindow {
        TopWindow { handle, owner: handle, process: 1, class: String::new(), title: String::new(), bounds, is_layered: false }
    }

    fn at(x: i32, y: i32) -> PixelPoint {
        PixelPoint::new(x, y)
    }

    #[test]
    fn the_topmost_window_at_the_point_is_the_one_meant() {
        let below = TopWindow { process: 2, ..window(1, MONITOR) };
        let stack = WindowStack::new(vec![window(2, PixelRect::new(100, 100, 200, 200)), below], |_| 0);
        assert_eq!(stack.at(at(150, 150)).unwrap().handle, 2);
        assert_eq!(stack.at(at(500, 500)).unwrap().handle, 1);
        assert_eq!(stack.at(at(-5, 0)), None);
    }

    #[test]
    fn a_click_through_overlay_hides_nothing() {
        let app = window(1, MONITOR);
        let overlay = TopWindow { process: 9, is_layered: true, ..window(9, MONITOR) };
        let stack = WindowStack::new(vec![overlay, app.clone()], |_| 1);
        assert_eq!(stack.at(at(10, 10)), Some(&app));
        assert!(stack.is_visible_at(&app, at(10, 10)));
    }

    #[test]
    fn controls_under_another_window_are_not_visible() {
        let app = window(1, MONITOR);
        let other = TopWindow { process: 2, ..window(2, PixelRect::new(0, 0, 300, 300)) };
        let stack = WindowStack::new(vec![other, app.clone()], |_| 0);
        assert!(!stack.is_visible_at(&app, at(10, 10)));
        assert!(stack.is_visible_at(&app, at(400, 10)));
    }

    #[test]
    fn menus_and_dialogs_belong_to_their_main_window_but_a_second_document_does_not() {
        let main = window(1, MONITOR);
        let menu = TopWindow { owner: 1, ..window(2, PixelRect::new(10, 10, 100, 100)) };
        let elsewhere = TopWindow { owner: 1, ..window(4, PixelRect::new(5000, 0, 100, 100)) };
        let stack = WindowStack::new(vec![menu.clone(), window(3, MONITOR), main.clone(), elsewhere], |_| 0);
        assert_eq!(stack.main_of(&menu), &main);
        assert_eq!(stack.family(&main, MONITOR), [menu, main]);
    }
}
