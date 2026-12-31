//! What a panel is: content over the island, which takes its shape. It has no title; its name is only for screen readers.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use fuse_ui::*;

use super::controls::{BAR, Look, PaperButton, slip_of};
use super::cord::Cord;
use super::words;
use crate::drawing::hand::{self, Slip, SlipKind};
use crate::drawing::ink;
use crate::island::moves::{BLUR, FADE_IN, REST};
use crate::island::view::TIA_ROOM;
use crate::sounds::UiMoment;

pub type Act = Rc<dyn Fn()>;
pub type Resize = Box<dyn Fn(Size) -> Size>;

/// The widest a panel is unless it asks for more.
pub const MOST_WIDE: f64 = 450.0;
/// Room for a crooked piece, a shadow or a focus ring, which the scrolling part would otherwise cut off.
const LOOSE: f64 = 8.0;

pub struct PanelView {
    pub el: El,
    scroll: El,
    closed: Option<Act>,
    escape: Rc<Escape>,
    /// Receives the keyboard when the panel opens on purpose, such as the text box.
    pub first_focus: Option<El>,
    /// Opening it and clicking in it leave the user's app in front. Its keys are borrowed while it is open.
    pub borrowed_keys: Option<Vec<(Key, Act)>>,
    /// It says Esc stops the wait, so while it is on the screen Esc does that from any app, as its Stop button does.
    pub stops_on_escape: bool,
    /// Clicking anywhere else closes it.
    pub closes_on_outside_click: bool,
    /// Files may be dropped on it, so going to Explorer for them does not close it.
    pub takes_files: bool,
    /// The wait burning on this panel, if it shows one.
    pub cord: Option<Rc<Cord>>,
    /// The moment the island takes this panel's shape, for its sound.
    pub opening: UiMoment,
    /// The part of the panel's size the island takes; what hangs below draws itself. None: all of it.
    pub held: Option<Resize>,
    /// Shown on the screen, with motion or without.
    pub opened: Option<Box<dyn Fn(bool)>>,
    coming_in: RefCell<Option<Timer>>,
}

/// What Esc does here besides closing.
#[derive(Default)]
struct Escape {
    /// Instead of closing. A click on Tia then leaves the panel open too, because closing would lose work.
    instead: RefCell<Option<Act>>,
    /// Before it closes, so Esc can mean more than any other way of closing.
    before: RefCell<Option<Act>>,
}

impl Escape {
    fn act(&self, close: &Act) {
        let (before, instead) = (self.before.borrow().clone(), self.instead.borrow().clone());
        if let Some(before) = before {
            before();
        }
        instead.as_ref().unwrap_or(close)();
    }
}

/// The usual room around the content: Tia's column on the left, the close button's on the right.
pub fn padding(shows_close: bool) -> Edges {
    edges(TIA_ROOM, 6.0, if shows_close { 42.0 } else { 16.0 }, 6.0)
}

impl PanelView {
    /// `closed`: what Esc and the close button do.
    pub fn new(name: &str, content: El, closed: Option<Act>) -> Self {
        let room = padding(closed.is_some());
        Self::padded(name, content, closed, true, room)
    }
    /// Without a close button of its own.
    pub fn bare(name: &str, content: El, closed: Act) -> Self {
        Self::padded(name, content, Some(closed), false, padding(false))
    }
    pub fn padded(name: &str, content: El, closed: Option<Act>, shows_close: bool, room: Edges) -> Self {
        let inside = padded(edges(LOOSE, LOOSE, LOOSE, LOOSE), content);
        let scroll = scroll(BAR, inside).margin(edges(room.left - LOOSE, room.top - LOOSE, room.right - LOOSE, room.bottom - LOOSE));
        let el = El::new(Frame::default())
            .with([scroll.clone()])
            .role(Role::Dialog)
            .name(name)
            .focusable(true)
            .tab_stop(false)
            // Between its words it leaves the keyboard where it is, such as in its text box.
            .click_focus(false)
            .ink(Some(ink::PAPER))
            .max_width(MOST_WIDE);
        if let Some(close) = closed.clone().filter(|_| shows_close) {
            // Same centre as the rounded corner.
            let button = PaperButton::new(Look::Close, words::get("Close"), move || close()).id("Close").margin(0.0, 9.0, 10.0, 0.0);
            el.add(button.el.place(Place::End, Place::Start));
        }
        let escape = Rc::new(Escape::default());
        let (close, asked) = (closed.clone(), escape.clone());
        let el = el.on_first(move |_, event| {
            let (Event::KeyDown { key: Key::ESCAPE, .. }, Some(close)) = (event, &close) else { return false };
            asked.act(close);
            true
        });
        Self {
            el,
            scroll,
            closed,
            escape,
            first_focus: None,
            borrowed_keys: None,
            stops_on_escape: false,
            closes_on_outside_click: false,
            takes_files: false,
            cord: None,
            opening: UiMoment::PanelOpened,
            held: None,
            opened: None,
            coming_in: RefCell::default(),
        }
    }

    pub fn width(self, width: f64) -> Self {
        self.el.set_width(Some(width));
        self
    }
    pub fn at_least(self, width: f64) -> Self {
        self.el.set_min(Size::new(width, 0.0));
        self
    }
    /// The wait burns along the island's bottom edge.
    pub fn burning(mut self, cord: Rc<Cord>) -> Self {
        self.el.add(cord.edge());
        self.cord = Some(cord);
        self
    }
    /// See [`Escape`].
    pub fn escaped(self, instead: Act) -> Self {
        *self.escape.instead.borrow_mut() = Some(instead);
        self
    }
    pub fn before_escape(self, before: Act) -> Self {
        *self.escape.before.borrow_mut() = Some(before);
        self
    }
    pub fn keeps_open(&self) -> bool {
        self.escape.instead.borrow().is_some()
    }
    pub fn close(&self) {
        if let Some(closed) = &self.closed {
            closed();
        }
    }
    /// What Esc does on it.
    pub fn escape(&self) {
        if let Some(close) = &self.closed {
            self.escape.act(close);
        }
    }

    // ---- How its pieces lie

    fn frame(&self) -> &Frame {
        self.el.widget().expect("made with one")
    }
    /// The pieces now on the panel stay as they lie while others are added.
    pub fn keep_slips(&self) {
        let frame = self.frame();
        *frame.kept.borrow_mut() = frame.placed.borrow().clone();
        // A piece added where there already was room changes no size, so nothing else would ask for it to be put down.
        self.el.invalidate_place();
    }
    /// Other content: every piece is put down anew.
    pub fn new_slips(&self) {
        self.frame().kept.borrow_mut().clear();
    }
    #[cfg(test)]
    pub fn slips(&self) -> Vec<Slip> {
        self.frame().placed.borrow().iter().map(|p| p.1).collect()
    }

    /// Nothing shows while the island's shape moves; then the words come in from a blur.
    pub fn play_opening(&self, island_moving: Duration) {
        let el = self.el.weak();
        self.el.set_opacity(0.0);
        self.el.set_blur(BLUR);
        *self.coming_in.borrow_mut() = Some(each_frame(move |t| {
            let Some(el) = el.get() else { return false };
            let share = t.saturating_sub(island_moving).div_duration_f64(FADE_IN).min(1.0);
            el.set_opacity(REST.at(share));
            // Sharp again, it costs nothing while the panel stays.
            el.set_blur(BLUR * (1.0 - share));
            share < 1.0
        }));
    }
    /// All there at once, whatever it was doing.
    pub fn appear(&self) {
        *self.coming_in.borrow_mut() = None;
        self.el.set_opacity(1.0);
        self.el.set_blur(0.0);
    }

    /// Follows new text, only for someone who is already at the end. Call it after the text changed and before it is laid out.
    pub fn scroll_to_end(&self) {
        let bar = self.scroll.widget::<Scroll>().expect("made with one");
        if bar.is_at_end(&self.scroll)
            && let Some(host) = self.el.host()
        {
            host.lay_out();
            bar.go_to(&self.scroll, f64::MAX);
        }
    }
}

/// Puts every loose piece in it down a little crooked, always the same way for the same pieces.
#[derive(Default)]
struct Frame {
    placed: RefCell<Vec<(El, Slip)>>,
    kept: RefCell<Vec<(El, Slip)>>,
}

fn pieces(from: &El, found: &mut Vec<El>) {
    for child in from.children().iter().filter(|c| c.get_visibility() == Visibility::Visible) {
        if slip_of(child) == SlipKind::None { pieces(child, found) } else { found.push(child.clone()) }
    }
}

impl Widget for Frame {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn arrange(&self, el: &El, size: Size) {
        for child in el.children().iter() {
            child.arrange(Rect::at(Point::default(), size));
        }
        let mut all = vec![];
        pieces(el, &mut all);
        let kept = self.kept.borrow();
        let known = |piece: &El| kept.iter().find(|k| k.0 == *piece).map(|k| k.1);
        let loose: Vec<_> = all.iter().filter(|p| known(p).is_none()).map(|p| (slip_of(p), p.size())).collect();
        let mut new = hand::slips("Island", &loose).into_iter();
        let placed: Vec<_> = all.into_iter().filter_map(|p| Some((p.clone(), known(&p).or_else(|| new.next())?))).collect();
        for (piece, slip) in &placed {
            let size = piece.size();
            piece.set_transform(slip.around(pt(size.w / 2.0, size.h / 2.0)));
        }
        drop(kept);
        *self.placed.borrow_mut() = placed;
    }
}
