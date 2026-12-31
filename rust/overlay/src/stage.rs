//! The screen as the overlay sees it. Tests draw on an off-screen one, so nothing appears on the user's desktop.

use std::rc::Rc;

use fuse_contracts::{Outcome, PixelPoint, PixelRect};
use fuse_ui::{El, Host, Key};
use windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS;

use crate::placement::MonitorArea;

/// Later layers stay in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    Canvas,
    Board,
    Glow,
    Tia,
    Panel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StageEvent {
    /// Monitors were added, removed, moved or rescaled.
    DisplayChanged,
    /// The time, its zone or format, or whether Windows animates may have changed.
    SettingsChanged,
    /// A line for the log. Said once per trouble, not each time it is met.
    Noted(String),
}

/// Something that goes on until this is dropped.
#[must_use = "dropping it ends it"]
pub struct Watch(Option<Box<dyn FnOnce()>>);

impl Watch {
    pub fn until(end: impl FnOnce() + 'static) -> Self {
        Self(Some(Box::new(end)))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(end) = self.0.take() {
            end();
        }
    }
}

/// What is asked of the keyboard while Fuse shows something without taking it.
pub struct KeyWatch<'a> {
    pub keys: &'a [Key],
    /// Modifier keys the user may be holding meanwhile, as while they call Fuse: each key is borrowed with them too.
    pub also_held: HOT_KEY_MODIFIERS,
    pub pressed: Rc<dyn Fn(Key)>,
    /// Told of each key, with the modifiers it was asked with, that another program already owns.
    pub taken: &'a mut dyn FnMut(Key, HOT_KEY_MODIFIERS),
}

pub trait Stage {
    /// Never empty.
    fn monitors(&self) -> Rc<[MonitorArea]>;
    /// None when Windows will not say, as on the lock screen or while a UAC prompt is up.
    fn cursor(&self) -> Option<PixelPoint>;
    /// False when the user turned animations off in Windows.
    fn is_motion_on(&self) -> bool;
    fn create(&self, content: El, layer: Layer) -> Outcome<Rc<dyn Surface>>;
    /// Borrows these keys from whichever app is in front. A key another program already owns is left out.
    fn watch_keys(&self, watch: KeyWatch) -> Outcome<Watch>;
    /// Calls back when the user clicks anything that is not Fuse.
    fn watch_clicks_elsewhere(&self, clicked: Rc<dyn Fn()>) -> Watch;
    /// The window the user is working in belongs to File Explorer or the desktop, where a drag into Fuse may start.
    fn is_explorer_in_front(&self) -> bool;
    /// The middle of the window the user is working in: not Fuse's own, the desktop or the taskbar.
    fn working_window(&self) -> Option<PixelPoint>;
    /// The window in front fills this whole monitor without a title bar, as a game, a video or a slideshow does. A maximized window does not.
    fn is_fullscreen_in_front(&self, monitor: &MonitorArea) -> bool;
    fn on_event(&self, listener: Rc<dyn Fn(&StageEvent)>) -> Watch;
}

/// One see-through window. Bounds are physical pixels.
pub trait Surface {
    /// The tree in it, with the mouse and the keyboard.
    fn host(&self) -> &Rc<Host>;
    fn is_visible(&self) -> bool;
    fn bounds(&self) -> PixelRect;
    /// Shows or moves without taking focus.
    fn show(&self, bounds: PixelRect);
    /// Also releases focus.
    fn hide(&self);
    /// Gives the keyboard back to the window that had it, if this surface holds it.
    fn release_focus(&self);
    /// Takes keyboard focus. False when Windows refused; the user can still click in.
    fn activate(&self) -> bool;
    fn is_active(&self) -> bool;
    /// Clicks reach the content while the user's own app stays in front.
    fn keep_app_in_front(&self, keep: bool);
    fn on_deactivated(&self, listener: Rc<dyn Fn()>);
    /// The user put it away with Alt+F4. It is hidden by then.
    fn on_put_away(&self, listener: Rc<dyn Fn()>);
}

#[cfg(test)]
pub mod offscreen;
