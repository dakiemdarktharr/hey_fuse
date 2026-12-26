//! The box to type in. Empty, every command hangs under it as a fan; typing folds the fan away and offers Send and at most the one
//! command the words name.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use fuse_contracts::{CommandEntry, ScreenEdge, TypedRequest};
use fuse_ui::*;

use super::ask_fan::{AskFan, TALL};
use super::commands;
use super::controls::{BAR, Field, Look, PaperButton, iron_input, spec, tip};
use super::pasting::{self, Pasting};
use super::view::{Act, PanelView};
use super::words;
use crate::drawing::ink;
use crate::island::view::IDLE;

/// The text box's unsent words and files. It outlives the box: closing it by a click elsewhere keeps them.
#[derive(Default)]
pub struct Draft {
    pub text: RefCell<String>,
    pub files: RefCell<Vec<PathBuf>>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.borrow().is_empty() && self.files.borrow().is_empty()
    }
    pub fn clear(&self) {
        self.text.borrow_mut().clear();
        self.files.borrow_mut().clear();
    }
}

/// Space above the fan, under it, and how far its flat top tucks under the island.
const FAN_GAP: f64 = 6.0;
const FAN_FOOT: f64 = 8.0;
const FAN_TUCK: f64 = 3.0;
/// The room around it: Tia's on the left, the close button's on the right.
const ROOM: Edges = edges(12.0, 10.0, 44.0, FAN_FOOT);
/// Tia sits at the island's left end, beside the box.
const BESIDE_TIA: f64 = 34.0;

pub struct Asks {
    /// What was written and dropped last time, kept until it is sent or let go with Esc on an empty box.
    pub draft: Rc<Draft>,
    pub send: Box<dyn Fn(TypedRequest)>,
    pub close: Act,
    /// What the box can run, read as the user types.
    pub commands: Box<dyn Fn() -> Vec<CommandEntry>>,
    /// A command was chosen, by its id. The typed text is let go.
    pub run: Box<dyn Fn(&str)>,
    /// The faint line in the empty box.
    pub hint: String,
    /// Ctrl+V of a picture or of files adds them like a drop.
    pub pasting: Rc<Pasting>,
    /// Something that just went wrong, said over the box.
    pub notice: Option<String>,
    /// A key in the box chose the command; a button clicked has made its own sound.
    pub struck: Act,
    pub edge: ScreenEdge,
}

struct Ask {
    asks: Asks,
    field: Field,
    list: El,
    problem: El,
    send: PaperButton,
    chips: El,
    fan: AskFan,
    /// The one command the words name.
    typed: RefCell<Option<CommandEntry>>,
    /// The line said that there is no such command; it goes once the text is another.
    is_unknown: Cell<bool>,
    has_motion: Cell<bool>,
}

pub fn ask(asks: Asks) -> PanelView {
    // On the bottom edge there is no room under the island: the list stands on it.
    let is_up = asks.edge == ScreenEdge::Bottom;
    let (hint, close, notice) = (asks.hint.clone(), asks.close.clone(), asks.notice.clone());
    let me = Rc::new_cyclic(|me: &Weak<Ask>| Ask::new(me, asks, is_up, &hint));
    let told = notice.map(|notice| {
        let said = fuse_ui::text(TextSpec { line_height: Some(18.0), ..spec(&notice, ink::body(12.5), true) }).role(Role::Status);
        said.margin(edges(BESIDE_TIA, 4.0, 0.0, 8.0)).name(&notice).id("AskNotice")
    });
    let line = grid(&[Track::Share(1.0), Track::Auto], &[], [me.field.el.clone().down(Place::End), me.send.el.clone().slot((1, 0))]);
    let line = line.margin(edges(BESIDE_TIA, 0.0, 0.0, 0.0));
    let chips = scroll(BAR, me.chips.clone()).max_height(128.0);
    let (fan, list) = (me.fan.el.clone(), me.list.clone());
    let content = if is_up {
        column(0.0, [fan].into_iter().chain(told).chain([list, chips, line]))
    } else {
        column(0.0, told.into_iter().chain([line, list, chips, fan]))
    };
    let room = if is_up { edges(ROOM.left, ROOM.bottom, ROOM.right, ROOM.top) } else { ROOM };
    let draft = me.asks.draft.clone();
    // Esc on an empty box means the user is done with it, dropped files included.
    let let_go: Act = Rc::new(move || {
        if draft.text.borrow().trim().is_empty() {
            draft.clear();
        }
    });
    let mut panel = PanelView::padded(words::get("AskHint"), content, Some(close), true, room).width(450.0).before_escape(let_go);
    // The close button stays beside the box, which is then the last line.
    if is_up && let Some(close) = panel.el.find("Close") {
        let _ = close.margin(edges(0.0, 0.0, 10.0, 9.0)).down(Place::End);
    }
    panel.first_focus = Some(me.field.input.clone());
    panel.takes_files = true;
    panel.closes_on_outside_click = true;
    let (held, all) = (me.clone(), panel.el.weak());
    // The island is the box; the fan hangs below it and draws itself.
    panel.held = Some(Box::new(move |size| if held.is_fanned() { held.box_of(size, all.get().as_ref(), is_up) } else { size }));
    let opened = me.clone();
    panel.opened = Some(Box::new(move |with_motion| {
        opened.has_motion.set(with_motion);
        opened.fan.set_motion(with_motion);
        if opened.is_fanned() {
            opened.fan.open();
        }
    }));
    // Before the text box, which would otherwise take a drop as text. The wheel turns the fan wherever the pointer is.
    let on = me.clone();
    let _ = panel.el.clone().on_first(move |_, event| on.over_all(event));
    me.list_files();
    panel
}

impl Ask {
    fn new(me: &Weak<Self>, asks: Asks, is_up: bool, hint: &str) -> Self {
        let on = |act: fn(&Rc<Self>)| {
            let me = me.clone();
            move || {
                if let Some(me) = me.upgrade() {
                    act(&me);
                }
            }
        };
        let field = iron_input(hint, 13.0).most(110.0).id("AskText");
        let input = field.widget();
        input.max_length.set(4000);
        // Shift+Enter writes a new line.
        input.takes_enter.set(true);
        field.set_text(&asks.draft.text.borrow());
        field.on_change(on(Self::changed));
        let (add, tell) = (me.clone(), me.clone());
        let add = move |file: PathBuf| {
            if let Some(me) = add.upgrade() {
                me.add_files(&[file]);
            }
        };
        asks.pasting.attach(input, add, move |said| {
            if let Some(me) = tell.upgrade() {
                me.tell(said.as_deref());
            }
        });
        let keys = me.clone();
        let _ = field.input.clone().on_first(move |_, event| match (event, keys.upgrade()) {
            (Event::KeyDown { key, mods, .. }, Some(me)) => me.key(*key, mods.shift),
            _ => false,
        });
        let send = PaperButton::new(Look::Send, words::get("Send"), on(|me| me.submit(false))).id("Send");
        let send = send.margin(10.0, 0.0, 0.0, 0.0).down(Place::End);
        let problem = fuse_ui::text(spec("", ink::body(12.0), true)).role(Role::Status).margin(edges(0.0, 6.0, 0.0, 0.0));
        problem.show(false);
        let run = me.clone();
        let all = commands::for_empty_box(&(asks.commands)(), true).into_iter().cloned().collect();
        let fan = AskFan::new(all, FAN_TUCK, is_up, move |command| {
            if let Some(me) = run.upgrade() {
                me.run(command);
            }
        });
        // Centred on the island rather than on its padded content, so it hangs equally clear of both round ends.
        let shift = (ROOM.right - ROOM.left) / 2.0;
        let (above, below) = if is_up { (0.0, FAN_GAP) } else { (FAN_GAP, 0.0) };
        let fan = AskFan { el: fan.el.across(Place::Center).margin(edges(shift, above, -shift, below)) };
        // Shown by the first look at the box, which then opens it.
        fan.el.show(false);
        Self {
            asks,
            field,
            list: column(0.0, []),
            problem,
            send,
            chips: wrap(Size::default(), []).margin(edges(0.0, 10.0, 0.0, 0.0)),
            fan,
            typed: RefCell::default(),
            is_unknown: Cell::default(),
            has_motion: Cell::default(),
        }
    }

    fn is_fanned(&self) -> bool {
        self.fan.el.get_visibility() == Visibility::Visible
    }
    /// The size of the part above the fan, or below it: from where the fan is once laid out, and before that from the sizes.
    fn box_of(&self, size: Size, all: Option<&El>, is_up: bool) -> Size {
        let fan = &self.fan.el;
        let laid = all.filter(|_| fan.size().h > 0.0).and_then(|all| fan.to(all)).map(|m| m.bounds(Rect::at(Point::default(), fan.size())));
        let height =
            if is_up { size.h - laid.map_or(FAN_FOOT + TALL, |r| r.bottom()) } else { laid.map_or(size.h - FAN_FOOT - TALL, |r| r.y) };
        Size::new(size.w, (height + FAN_TUCK).max(IDLE.h))
    }

    fn is_ready(&self) -> bool {
        !self.field.text().trim().is_empty() || !self.asks.draft.files.borrow().is_empty()
    }
    /// Enter and Send ask, so a question that happens to start like a command is never taken for one. A command's whole name, as the hint
    /// says to type it, runs the command, unless files came with it. A slash runs the one its words find, and is never a question.
    fn submit(&self, by_key: bool) {
        let text = self.field.text();
        let is_command = commands::is_command(&text);
        let all = (self.asks.commands)();
        let has_files = !self.asks.draft.files.borrow().is_empty();
        let named = if is_command || !has_files { commands::named(&text, &all) } else { None };
        let named = named.or_else(|| if is_command { commands::best_match(&text, &all) } else { None }).cloned();
        match named {
            Some(command) if by_key => self.strike(&command),
            Some(command) => self.run(&command),
            None if is_command => {
                self.tell(Some(&words::fill("NoSuchCommand", &[&text.trim()])));
                self.is_unknown.set(true);
            }
            None if self.is_ready() => {
                let request = TypedRequest { text: text.trim().to_owned(), files: self.asks.draft.files.borrow().clone() };
                self.asks.draft.clear();
                (self.asks.send)(request);
            }
            None => {}
        }
    }
    fn run(&self, command: &CommandEntry) {
        self.asks.draft.text.borrow_mut().clear();
        (self.asks.run)(&command.id);
    }
    fn strike(&self, command: &CommandEntry) {
        (self.asks.struck)();
        self.run(command);
    }

    fn offer(self: &Rc<Self>) {
        let text = self.field.text();
        let is_empty = text.trim().is_empty();
        let all = (self.asks.commands)();
        let typed = if is_empty { None } else { commands::named(&text, &all).or_else(|| commands::best_match(&text, &all)).cloned() };
        self.chips.set_children(typed.clone().map(|command| {
            let (me, id) = (Rc::downgrade(self), commands::automation_id(&command.id));
            let chip = PaperButton::new(Look::Chip, &command.label.clone(), move || {
                if let Some(me) = me.upgrade() {
                    me.run(&command);
                }
            });
            chip.margin(0.0, 0.0, 10.0, 8.0).id(&id).el
        }));
        self.chips.show(typed.is_some());
        *self.typed.borrow_mut() = typed;
        let is_fanned = is_empty && self.asks.draft.files.borrow().is_empty() && self.fan.current().is_some();
        if is_fanned && !self.is_fanned() {
            self.fan.set_motion(self.has_motion.get());
            self.fan.open();
        }
        self.fan.el.show(is_fanned);
        self.send.el.set_enabled(self.is_ready());
        self.send.el.show(self.is_ready());
    }
    fn changed(self: &Rc<Self>) {
        *self.asks.draft.text.borrow_mut() = self.field.text();
        if self.is_unknown.take() {
            self.tell(None);
        }
        self.offer();
    }
    fn tell(&self, message: Option<&str>) {
        super::controls::set_plain(&self.problem, message.unwrap_or_default());
        self.problem.show(message.is_some());
    }

    fn key(&self, key: Key, is_shifted: bool) -> bool {
        let is_fanned = self.is_fanned();
        let typed = self.typed.borrow().clone();
        match key {
            // Over the fan the arrows turn it, and Enter runs what is on its pick row.
            Key::LEFT | Key::DOWN if is_fanned => self.fan.rotate(1),
            Key::RIGHT | Key::UP if is_fanned => self.fan.rotate(-1),
            Key::ENTER if !is_shifted => match self.fan.current().filter(|_| is_fanned) {
                Some(command) => self.strike(&command),
                None => self.submit(true),
            },
            // Tab takes the command the words name; with none, Tab moves on as everywhere else.
            Key::TAB if !is_shifted => match typed {
                Some(command) => self.strike(&command),
                None => return false,
            },
            // Down from the last line reaches the commands and Send without leaving the keyboard's usual path.
            Key::DOWN if self.field.widget().is_on_last_line() => {
                let chips = self.chips.children().to_vec().into_iter().filter(|_| self.chips.get_visibility() == Visibility::Visible);
                let next = chips.chain([self.send.el.clone()]).find(|b| b.get_visibility() == Visibility::Visible);
                match next {
                    Some(next) => next.focus(),
                    None => return false,
                }
            }
            _ => return false,
        }
        true
    }
    /// What happens anywhere on the panel.
    fn over_all(self: &Rc<Self>, event: &Event) -> bool {
        match event {
            Event::Wheel { by, .. } if self.is_fanned() => self.fan.wheel(*by),
            Event::DragOver(_) => {}
            Event::Drop(files) => {
                self.tell(None);
                self.add_files(files);
            }
            _ => return false,
        }
        true
    }

    fn add_files(self: &Rc<Self>, new: &[PathBuf]) {
        for file in new {
            let mut files = self.asks.draft.files.borrow_mut();
            if !pasting::has(&files, file) {
                files.push(file.clone());
            }
        }
        self.list_files();
    }
    fn list_files(self: &Rc<Self>) {
        let damaged = pasting::drop_damaged(&mut self.asks.draft.files.borrow_mut());
        if damaged.is_some() {
            self.tell(damaged.as_deref());
        }
        let files = self.asks.draft.files.borrow().clone();
        let rows = files.iter().enumerate().map(|(i, file)| self.file_row(i + 1, file));
        // The line saying a paste failed stays at the end.
        self.list.set_children(rows.chain([self.problem.clone()]));
        self.offer();
    }
    fn file_row(self: &Rc<Self>, number: usize, file: &Path) -> El {
        let (name, me, gone) = (pasting::name(file), Rc::downgrade(self), file.to_owned());
        let remove = PaperButton::new(Look::Close, &words::fill("RemoveFile", &[&name]), move || {
            if let Some(me) = me.upgrade() {
                me.asks.draft.files.borrow_mut().retain(|f| *f != gone);
                me.list_files();
            }
        });
        let whole = file.display().to_string();
        let said = TextSpec { max_lines: Some(1), ..spec(&name, Font { weight: 600, ..ink::body(12.0) }, true) };
        let said = fuse_ui::text(said).down(Place::Center).slot((1, 0)).hit(HitTest::All).tip(move || tip(&whole));
        let all = pasting::thumbnail(file, 28.0).into_iter().chain([said, remove.id(&format!("RemoveFile{number}")).el.slot((2, 0))]);
        grid(&[Track::Auto, Track::Share(1.0), Track::Auto], &[], all).margin(edges(0.0, 4.0, 0.0, 0.0))
    }
}

#[cfg(test)]
mod tests;
