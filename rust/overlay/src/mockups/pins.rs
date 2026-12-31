//! A flaw from the review, or a note of the user's own, pinned where it was found, and the card that says what a pin is about. Pins are
//! on the editor only, never part of the page or of its picture.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fuse_contracts::{DesignFlaw, MockupNote};
use fuse_ui::*;

use super::brief::severity;
use super::colour_card::paper;
use crate::drawing::ink;
use crate::panels::controls::{Look, PaperButton, PaperCheck, bold, line, set_plain, spec};
use crate::panels::flaw::severity_dab;
use crate::panels::words::get;

pub const PIN: f64 = 30.0;
pub const NOTE_WIDTH: f64 = 280.0;

/// Its number in the same dab as in the review's list. Ticked done, it fades and shows a tick instead.
pub struct Pin {
    pub el: El,
    pub number: usize,
    pub flaw: DesignFlaw,
    /// The user's own note, which the pin then stands for instead of a flaw.
    pub note: Option<MockupNote>,
    dab: El,
    tick: El,
    is_done: Cell<bool>,
}

impl Pin {
    pub fn new(number: usize, flaw: DesignFlaw, note: Option<MockupNote>, click: impl Fn() + 'static) -> Rc<Self> {
        let dab = severity_dab(number, flaw.severity);
        let words = line("✓", Font { weight: 900, ..ink::body(17.0) });
        let tick = drawing(Size::new(PIN, PIN), move |el, canvas| {
            let (room, size) = (el.size(), words.size());
            canvas.text(pt((room.w - size.w) / 2.0, (room.h - size.h) / 2.0), &words, ink::IRON);
        })
        .hit(HitTest::Nothing);
        tick.show(false);
        // While it has the keyboard, so Tab through the pins shows where it is.
        let ring = drawing(Size::new(PIN, PIN), |el, canvas| {
            if el.parent().is_some_and(|pin| pin.is_focused()) {
                let (middle, r) = (pt(PIN / 2.0, PIN / 2.0), PIN / 2.0 + 3.0);
                canvas.stroke_ellipse(middle, r, r, &pen(ink::IRON, 2.0).flat().dashed(&[2.0, 2.0]));
            }
        })
        .bleed(5.0);
        let changed = ring.weak();
        let el = layers([dab.clone(), tick.clone(), ring])
            .width(PIN)
            .height(PIN)
            .ink(Some(ink::IRON))
            .role(Role::Button)
            .name(&flaw.title)
            .id(&format!("Pin{number}"))
            .on_click(click)
            .on(move |_, event| {
                if let (Event::Focused | Event::Blurred, Some(ring)) = (event, changed.get()) {
                    ring.invalidate_paint();
                }
                false
            });
        el.set_status(severity(flaw.severity));
        Rc::new(Self { el, number, flaw, note, dab, tick, is_done: Cell::default() })
    }

    /// The user says this one is fixed.
    pub fn is_done(&self) -> bool {
        self.is_done.get()
    }
    pub fn set_done(&self, is_done: bool) {
        self.is_done.set(is_done);
        self.tick.show(is_done);
        // The number stays readable under the tick, faded.
        self.dab.set_opacity(if is_done { 0.35 } else { 1.0 });
        self.el.set_status(if is_done { get("PinDone") } else { severity(self.flaw.severity) });
    }
}

/// What a pin says: the flaw, what to do, why, and a tick for done; or the user's own words, which can be taken away.
pub struct PinNote {
    pub el: El,
    title: El,
    fix: El,
    why: El,
    pub done: PaperCheck,
    remove: PaperButton,
    pin: Rc<RefCell<Option<Rc<Pin>>>>,
}

impl PinNote {
    /// `remove`: takes the user's own note away.
    pub fn new(remove: impl Fn(MockupNote) + 'static) -> Self {
        let pin: Rc<RefCell<Option<Rc<Pin>>>> = Rc::default();
        let below = |el: El, by: f64| el.margin(edges(0.0, by, 0.0, 0.0));
        let title = text(spec("", bold(14.0), true));
        // What another AI has to put right can be a page of words; the start of it is enough to know which one it is.
        let fix = below(text(TextSpec { max_lines: Some(10), ..spec("", ink::body(13.0), true) }), 4.0);
        let why = below(text(spec("", ink::body(12.5), true)), 4.0).ink(Some(ink::mix(ink::IRON, ink::PAPER, 0.78)));
        let ticked = pin.clone();
        let done = PaperCheck::new(get("PinDone"), false, move |is_done| {
            if let Some(pin) = &*ticked.borrow() {
                pin.set_done(is_done);
            }
        })
        .id("PinDone");
        let of = pin.clone();
        let remove = PaperButton::new(Look::Quiet, get("LiveRemove"), move || {
            let note = of.borrow().as_ref().and_then(|pin| pin.note.clone());
            if let Some(note) = note {
                remove(note);
            }
        });
        let remove = remove.id("RemoveNote").margin(0.0, 4.0, 0.0, 0.0);
        remove.el.set_across(Place::Start);
        let all = [title.clone(), fix.clone(), why.clone(), below(done.el.clone(), 8.0), remove.el.clone()];
        let el = paper(8.0, edges(12.0, 8.0, 12.0, 10.0), column(0.0, all)).width(NOTE_WIDTH).id("PinNote");
        el.show(false);
        Self { el, title, fix, why, done, remove, pin }
    }

    pub fn pin(&self) -> Option<Rc<Pin>> {
        self.pin.borrow().clone()
    }
    pub fn show(&self, pin: &Rc<Pin>) {
        *self.pin.borrow_mut() = Some(pin.clone());
        set_plain(&self.title, &format!("{}. {}", pin.number, pin.flaw.title.trim()));
        for (el, said) in [(&self.fix, &pin.flaw.fix), (&self.why, &pin.flaw.why)] {
            set_plain(el, said.trim());
            el.show(!said.trim().is_empty());
        }
        self.done.set_on(pin.is_done());
        self.done.el.show(pin.note.is_none());
        self.remove.el.show(pin.note.is_some());
        self.el.show(true);
    }
    pub fn hide(&self) {
        *self.pin.borrow_mut() = None;
        self.el.show(false);
    }
    #[cfg(test)]
    pub fn lines(&self) -> Vec<String> {
        let shown = [&self.title, &self.fix, &self.why].into_iter().filter(|l| l.get_visibility() == Visibility::Visible);
        shown.filter_map(crate::panels::controls::said).collect()
    }
}
