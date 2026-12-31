//! Beside a circled spot: what Fuse should do there, with pictures to take ideas from pasted or dropped in. Enter sends; while Fuse works
//! it shows the cord and keeps the words.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use fuse_contracts::{PixelPoint, PixelRect};
use fuse_ui::*;

use super::colour_card::paper;
use super::editor::Editor;
use crate::panels::controls::{Field, Look, PaperButton, bold, paper_input, set_plain, spec};
use crate::panels::cord::Cord;
use crate::panels::pasting::{self, Pasting};
use crate::panels::view::Act;
use crate::panels::words::{fill, get};

pub const BOX_WIDTH: f64 = 270.0;

pub struct NoteBox {
    pub el: El,
    pub field: Field,
    files: RefCell<Vec<PathBuf>>,
    ring: RefCell<Vec<PixelPoint>>,
    area: Cell<Option<PixelRect>>,
    list: El,
    problem: El,
    send: PaperButton,
    cord_at: El,
    cord: RefCell<Option<Rc<Cord>>>,
    /// The cord burns, unless the user turned animations off.
    moves: bool,
    sent: Act,
}

impl NoteBox {
    /// `hint`: what the empty box says. `sent` and `closed`: the user is done with it, with something to send or without.
    pub fn new(pasting: &Rc<Pasting>, moves: bool, hint: &str, sent: Act, closed: Act) -> Rc<Self> {
        Rc::new_cyclic(|me: &std::rc::Weak<Self>| {
            let with = |act: fn(&Self)| {
                let me = me.clone();
                move || {
                    if let Some(me) = me.upgrade() {
                        act(&me);
                    }
                }
            };
            let field = paper_input(hint, 14.0).id("MockupNote").most(120.0);
            field.widget().max_length.set(2000);
            field.widget().takes_enter.set(true);
            field.on_change(with(Self::refresh));
            let (adding, telling) = (me.clone(), me.clone());
            let add = move |file| {
                if let Some(me) = adding.upgrade() {
                    me.add(file);
                }
            };
            let tell = move |problem: Option<String>| {
                if let Some(me) = telling.upgrade() {
                    me.tell(problem.as_deref());
                }
            };
            pasting.attach(field.widget(), add, tell);
            let send = PaperButton::new(Look::Send, get("Send"), with(Self::send)).id("Send").down(Place::End).margin(8.0, 0.0, 0.0, 4.0);
            send.el.set_enabled(false);
            let below = |el: El| el.margin(edges(0.0, 8.0, 0.0, 0.0));
            let problem = below(text(spec("", bold(12.0), true))).id("MockupProblem");
            let cord_at = below(row(0.0, []));
            problem.show(false);
            cord_at.show(false);
            let list = column(0.0, []);
            let words = grid(&[Track::Share(1.0), Track::Auto], &[], [field.el.clone(), send.el.clone().slot((1, 0))]);
            let all = column(0.0, [problem.clone(), words, list.clone(), cord_at.clone()]);
            let hears = me.clone();
            let el = paper(8.0, edges(12.0, 4.0, 10.0, 10.0), all)
                .width(BOX_WIDTH)
                .name(hint)
                .on_first(move |_, event| hears.upgrade().is_some_and(|me| me.hears(event, &closed)));
            Self {
                el,
                field,
                files: RefCell::default(),
                ring: RefCell::default(),
                area: Cell::default(),
                list,
                problem,
                send,
                cord_at,
                cord: RefCell::default(),
                moves,
                sent,
            }
        })
    }

    pub fn note(&self) -> String {
        self.field.text().trim().to_owned()
    }
    pub fn files(&self) -> Vec<PathBuf> {
        self.files.borrow().clone()
    }
    /// What it is about, which stays when the user clicks or circles something else meanwhile.
    pub fn be_about(&self, editor: &Editor) {
        *self.ring.borrow_mut() = editor.ring().unwrap_or_default().to_vec();
        self.area.set(editor.focus());
    }
    /// Empty for the whole page.
    pub fn ring(&self) -> Vec<PixelPoint> {
        self.ring.borrow().clone()
    }
    pub fn area(&self) -> Option<PixelRect> {
        self.area.get()
    }
    /// Sent, and Fuse has not answered yet.
    pub fn is_waiting(&self) -> bool {
        self.cord.borrow().is_some()
    }
    pub fn cord(&self) -> Option<Rc<Cord>> {
        self.cord.borrow().clone()
    }
    /// There is something in it to send.
    pub fn is_ready(&self) -> bool {
        !self.is_waiting() && !(self.note().is_empty() && self.files.borrow().is_empty())
    }

    fn hears(self: &Rc<Self>, event: &Event, closed: &Act) -> bool {
        match event {
            Event::DragOver(_) => return true,
            Event::Drop(files) => {
                self.tell(None);
                files.iter().for_each(|file| self.add(file.clone()));
                return true;
            }
            _ if !self.field.input.is_focused() => return false,
            Event::KeyDown { key: Key::ENTER, mods, .. } if !mods.shift => self.send(),
            Event::KeyDown { key: Key::ESCAPE, .. } => closed(),
            // The words cannot change while Fuse works on them, but can be read and copied.
            Event::Text(_) | Event::Composing { .. } => return self.is_waiting(),
            Event::KeyDown { key, mods, .. } => {
                let is_copy = mods.ctrl && [Key::char('C'), Key::char('A')].contains(key);
                let is_way = [Key::LEFT, Key::RIGHT, Key::UP, Key::DOWN, Key::HOME, Key::END, Key::TAB].contains(key);
                return self.is_waiting() && !is_copy && !is_way;
            }
            _ => return false,
        }
        true
    }
    fn send(&self) {
        if self.is_ready() {
            (self.sent)();
        }
    }

    /// Only pictures help here; anything else is said to be left out.
    fn add(self: &Rc<Self>, file: PathBuf) {
        if !pasting::is_picture(&file) {
            return self.tell(Some(&fill("MockupNotPicture", &[&pasting::name(&file)])));
        }
        if !pasting::has(&self.files.borrow(), &file) {
            self.files.borrow_mut().push(file);
        }
        self.list_files();
    }
    fn list_files(self: &Rc<Self>) {
        let damaged = pasting::drop_damaged(&mut self.files.borrow_mut());
        if damaged.is_some() {
            self.tell(damaged.as_deref());
        }
        let row = |(i, file): (usize, &PathBuf)| self.file_row(i + 1, file);
        let rows: Vec<_> = self.files.borrow().iter().enumerate().map(row).collect();
        self.list.set_children(rows);
        self.refresh();
    }
    fn file_row(self: &Rc<Self>, number: usize, file: &Path) -> El {
        let (me, gone) = (Rc::downgrade(self), file.to_owned());
        let row = pasting::file_row(number, file, 36.0, move || {
            if let Some(me) = me.upgrade() {
                me.files.borrow_mut().retain(|f| *f != gone);
                me.list_files();
            }
        });
        row.margin(edges(0.0, 6.0, 0.0, 0.0))
    }

    pub fn tell(&self, problem: Option<&str>) {
        set_plain(&self.problem, problem.unwrap_or_default());
        self.problem.show(problem.is_some());
    }
    #[cfg(test)]
    /// What it says went wrong.
    pub fn problem(&self) -> Option<String> {
        crate::panels::controls::said(&self.problem).filter(|said| !said.is_empty())
    }
    fn refresh(&self) {
        self.send.el.set_enabled(self.is_ready());
    }

    /// The cord burns under the words until Fuse answers; the words cannot change meanwhile.
    pub fn wait(&self) {
        self.tell(None);
        let cord = Cord::new(self.moves, None);
        self.cord_at.set_children([cord.picture()]);
        self.cord_at.show(true);
        *self.cord.borrow_mut() = Some(cord);
        self.refresh();
    }
    /// Fuse could not do it: the words come back, with what went wrong above them.
    pub fn fail(&self, problem: &str) {
        *self.cord.borrow_mut() = None;
        self.cord_at.set_children([]);
        self.cord_at.show(false);
        self.tell(Some(problem));
        self.refresh();
    }
}
