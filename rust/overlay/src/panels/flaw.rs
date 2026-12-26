//! One flaw on the island: its number shows how bad it is, pointing at it or tapping it shows only its place on the screen and why it
//! matters, and the mark on the right keeps it out of the fix. A flaw the user may keep, after arguing for it, is dimmed and tagged
//! instead.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fuse_contracts::{DesignFlaw, FlawSeverity};
use fuse_ui::*;

use super::controls::{bold, change, dab_shape, line, paint_dab, set_slip, set_text, spec, text, tick};
use super::view::Act;
use super::words;
use crate::drawing::hand::{self, PaperShape, SlipKind};
use crate::drawing::ink;

/// What a row tells the list it is in.
pub struct Told {
    pub skip_changed: Act,
    pub active_changed: Act,
    /// Tapped to stay marked while the pointer goes elsewhere.
    pub pinned: Act,
}

struct Row {
    number: usize,
    flaw: RefCell<DesignFlaw>,
    dab: El,
    text: El,
    why: El,
    include: El,
    tag: El,
    is_pointed_at: Cell<bool>,
    is_pinned: Cell<bool>,
    is_kept: Cell<bool>,
    was_active: Cell<bool>,
    told: RefCell<Option<Rc<Told>>>,
}

#[derive(Clone, PartialEq)]
pub struct FlawRow {
    pub el: El,
}

/// The flaw without its explanation, which may arrive later.
pub fn bare(flaw: &DesignFlaw) -> DesignFlaw {
    DesignFlaw { why: String::new(), principle: String::new(), ..flaw.clone() }
}

fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() || text.ends_with(['.', '!', '?', '…']) { text.to_owned() } else { format!("{text}.") }
}

fn severity_name(severity: FlawSeverity) -> &'static str {
    words::get(&format!("Severity{severity:?}"))
}

impl FlawRow {
    /// `number`: from 1, its place in the list.
    pub fn new(number: usize, flaw: &DesignFlaw) -> Self {
        let dab = severity_dab(number, flaw.severity);
        let words = text(&format!("{} {}", sentence(&flaw.title), sentence(&flaw.fix)), SlipKind::None, 13.0);
        let why = text(&sentence(&flaw.why), SlipKind::None, 12.0).ink(Some(ink::SOFT)).margin(edges(0.0, 2.0, 0.0, 0.0));
        why.show(false);
        let include = include_mark(number).margin(edges(0.0, 9.0, 0.0, 0.0)).place(Place::End, Place::Start).slot((2, 0));
        let tag = fuse_ui::text(spec(words::get("FlawKept"), bold(11.0), false)).ink(Some(ink::SOFT));
        let tag = card(None, Some(pen(ink::SOFT, 1.5)), 6.0, edges(7.0, 1.0, 7.0, 2.0), tag);
        let tag = tag.margin(edges(0.0, 11.0, 2.0, 0.0)).place(Place::End, Place::Start).slot((2, 0)).id(&format!("Flaw{number}Kept"));
        tag.show(false);
        let said = column(0.0, [words.clone(), why.clone()]).margin(edges(10.0, 10.0, 6.0, 9.0)).slot((1, 0));
        let placed = dab.clone().margin(edges(0.0, 7.0, 0.0, 0.0)).place(Place::Start, Place::Start);
        let all = grid(&[Track::Auto, Track::Share(1.0), Track::Auto], &[], [placed, said, include.clone(), tag.clone()]);
        let row = Row {
            number,
            flaw: RefCell::new(flaw.clone()),
            dab,
            text: words,
            why,
            include: include.clone(),
            tag,
            is_pointed_at: Cell::default(),
            is_pinned: Cell::default(),
            is_kept: Cell::default(),
            was_active: Cell::default(),
            told: RefCell::default(),
        };
        let el = El::new(row).with([all]).role(Role::ListItem).name(&flaw.title).id(&format!("Flaw{number}"));
        el.set_status(severity_name(flaw.severity));
        set_slip(&el, SlipKind::Any);
        let me = el.weak();
        include.widget::<Mark>().expect("just made").on_change(move || {
            if let Some(el) = me.get() {
                Self { el }.skip();
            }
        });
        Self { el }
    }
    pub fn of(el: &El) -> Option<Self> {
        el.widget::<Row>().map(|_| Self { el: el.clone() })
    }
    fn row(&self) -> &Row {
        self.el.widget().expect("only made with one")
    }
    pub fn tells(self, told: Told) -> Self {
        *self.row().told.borrow_mut() = Some(Rc::new(told));
        self
    }
    fn tell(&self, what: impl Fn(&Told) -> &Act) {
        let told = self.row().told.borrow().clone();
        if let Some(told) = told {
            what(&told)();
        }
    }

    pub fn number(&self) -> usize {
        self.row().number
    }
    pub fn flaw(&self) -> DesignFlaw {
        self.row().flaw.borrow().clone()
    }
    /// The same flaw, explained now: only the why line changes, the mark and the pointer stay.
    pub fn explain(&self, flaw: &DesignFlaw) {
        let row = self.row();
        debug_assert_eq!(bare(flaw), bare(&row.flaw.borrow()), "only the explanation of a flaw can change in place");
        if row.flaw.replace(flaw.clone()) != *flaw {
            set_text(&row.why, &sentence(&flaw.why));
            self.refresh();
        }
    }
    pub fn is_skipped(&self) -> bool {
        !self.row().include.widget::<Mark>().expect("made with one").is_on.get()
    }
    pub fn is_kept(&self) -> bool {
        self.row().is_kept.get()
    }
    /// The user argued for it and Fuse agreed: it stays as it is, out of the fix, dimmed and tagged.
    pub fn keep(&self) {
        let row = self.row();
        if row.is_kept.replace(true) {
            return;
        }
        row.dab.widget::<Dab>().expect("made with one").is_kept.set(true);
        row.dab.invalidate_paint();
        row.tag.show(true);
        row.include.show(false);
        self.el.set_status(words::get("FlawKept"));
        self.skip();
    }
    /// Goes into the fix: ticked and not kept.
    pub fn is_included(&self) -> bool {
        !self.is_skipped() && !self.is_kept()
    }
    /// Pointed at, tapped, or its mark has the keyboard: only this flaw is marked on the screen.
    pub fn is_active(&self) -> bool {
        let row = self.row();
        row.is_pointed_at.get() || row.is_pinned.get() || row.include.is_focused()
    }
    /// A tap on another row moves the pin there.
    pub fn unpin(&self) {
        if self.row().is_pinned.replace(false) {
            self.refresh();
        }
    }

    fn skip(&self) {
        self.refresh();
        self.tell(|t| &t.skip_changed);
    }
    fn refresh(&self) {
        let (row, is_active) = (self.row(), self.is_active());
        let (is_kept, is_skipped) = (self.is_kept(), self.is_skipped());
        row.why.show(is_active && !row.flaw.borrow().why.trim().is_empty());
        let share = match (is_kept, is_skipped) {
            (true, _) => 0.45,
            (_, true) => 0.4,
            _ => 1.0,
        };
        row.dab.set_opacity(share);
        row.text.set_opacity(share);
        row.why.set_opacity(if is_kept { 0.45 } else { 1.0 });
        change(&row.text, |spec| {
            spec.runs.retain(|r| !r.strike);
            if is_skipped && !is_kept {
                let range = 0..spec.text.encode_utf16().count() as u32;
                spec.runs.push(Run { range, strike: true, ..Default::default() });
            }
        });
        if row.was_active.replace(is_active) != is_active {
            self.tell(|t| &t.active_changed);
        }
    }
}

impl Widget for Row {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    /// The seam above each row.
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        canvas.fill_rect(rect(0.0, 0.0, el.size().w, 1.0), ink::SEAM);
    }
    fn event(&self, el: &El, event: &Event) -> bool {
        let me = FlawRow { el: el.clone() };
        match event {
            Event::Enter | Event::Leave => self.is_pointed_at.set(matches!(event, Event::Enter)),
            // Pointing at the mark is pointing at its flaw.
            Event::Focused | Event::Blurred => {}
            Event::Up { button: Button::Left, .. } => {
                let is_pinned = !self.is_pinned.get();
                self.is_pinned.set(is_pinned);
                me.refresh();
                if is_pinned {
                    me.tell(|t| &t.pinned);
                }
                return false;
            }
            _ => return false,
        }
        me.refresh();
        false
    }
}

/// Ticked: this flaw is fixed with the others. Not ticked: it is left as it is.
struct Mark {
    is_on: Cell<bool>,
    changed: RefCell<Option<Act>>,
}

impl Mark {
    fn on_change(&self, changed: impl Fn() + 'static) {
        *self.changed.borrow_mut() = Some(Rc::new(changed));
    }
}

fn include_mark(number: usize) -> El {
    let el = El::new(Mark { is_on: Cell::new(true), changed: RefCell::default() })
        .role(Role::CheckBox)
        .name(&words::fill("IncludeFlaw", &[&number]))
        .id(&format!("Flaw{number}Include"));
    let me = el.weak();
    el.on_click(move || {
        let Some(me) = me.get() else { return };
        let mark = me.widget::<Mark>().expect("just made");
        mark.is_on.set(!mark.is_on.get());
        me.invalidate_paint();
        let changed = mark.changed.borrow().clone();
        if let Some(changed) = changed {
            changed();
        }
    })
}

impl Widget for Mark {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, _: Size) -> Size {
        Size::new(26.0, 26.0)
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let own = el.ink_here();
        canvas.with_transform(Matrix::shift(3.0, 3.0), |canvas| {
            let frame = pen(own, if el.is_hovered() { 2.4 } else { 1.8 });
            canvas.stroke(&hand::cut(PaperShape::Square, 20.0, 20.0, "include", None), &frame);
            if self.is_on.get() {
                canvas.stroke(&tick(), &pen(own, 2.6));
            }
        });
        if el.is_focused() {
            canvas.stroke_rounded(rect(-1.0, -1.0, 28.0, 28.0), 6.0, &pen(ink::ORANGE, 2.0));
        }
    }
}

/// The flaw's number, painted by how bad it is: critical is a solid dab with a heavy rim, major a solid dab, minor only an outline. Fill
/// and rim both change, so it reads without colour too. Kept, it is a grey dab with a paper number, whatever its severity.
struct Dab {
    number: usize,
    severity: FlawSeverity,
    is_kept: Cell<bool>,
}

pub fn severity_dab(number: usize, severity: FlawSeverity) -> El {
    El::new(Dab { number, severity, is_kept: Cell::default() }).hit(HitTest::Nothing)
}

impl Widget for Dab {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, _: Size) -> Size {
        Size::new(30.0, 30.0)
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let (is_kept, mut size) = (self.is_kept.get(), 14.0);
        if is_kept {
            canvas.fill(&dab_shape(self.number), ink::EDGE);
        } else if self.severity == FlawSeverity::Minor {
            canvas.stroke_ellipse(pt(15.0, 15.0), 11.0, 11.0, &pen(ink::ORANGE, 2.4));
            size = 12.5;
        } else {
            paint_dab(canvas, self.number);
            if self.severity == FlawSeverity::Critical {
                canvas.stroke(&dab_shape(self.number), &pen(ink::IRON, 2.6));
            }
        }
        // Dark on orange; a minor flaw's number stands on what is behind the dab, in that place's own ink.
        let color = match self.severity {
            _ if is_kept => ink::PAPER,
            FlawSeverity::Minor => el.ink_here(),
            _ => ink::IRON,
        };
        let number = line(&self.number.to_string(), ink::display(size));
        canvas.text(pt((30.0 - number.size().w) / 2.0, (30.0 - number.size().h) / 2.0), &number, color);
    }
}
