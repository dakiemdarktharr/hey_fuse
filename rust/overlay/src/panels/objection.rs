//! Under the flaws: what the user and Fuse said about them, oldest first, and a one-line box to argue against one. It lives as long as
//! its review; while an answer is coming the box can still be used.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use fuse_contracts::ObjectionReply;
use fuse_ui::*;

use super::controls::{Field, Look, PaperButton, iron_line, spec};
use super::words;
use crate::drawing::ink;

pub struct ObjectionBox {
    me: Weak<Self>,
    pub el: El,
    pub field: Field,
    thread: El,
    scroll: El,
    thinking: RefCell<Option<El>>,
    is_unanswered: Cell<bool>,
    send: Box<dyn Fn(String)>,
    keep: Box<dyn Fn(usize)>,
}

impl ObjectionBox {
    /// `send`: the user sent this text. `keep`: the user chose Keep for this flaw, numbered from 1.
    pub fn new(send: impl Fn(String) + 'static, keep: impl Fn(usize) + 'static) -> Rc<Self> {
        Rc::new_cyclic(|me: &Weak<Self>| {
            let thread = column(0.0, []);
            // It scrolls without a bar: the newest is always at the bottom, in view.
            let scroll = scroll(Color::CLEAR, thread.clone()).max_height(132.0).margin(edges(0.0, 12.0, 0.0, 8.0));
            scroll.show(false);
            let field = iron_line(words::get("ObjectionHint")).id("ObjectionInput");
            field.widget().max_length.set(500);
            let (on_enter, on_send) = (me.clone(), me.clone());
            let send_it = |me: &Weak<Self>| {
                if let Some(me) = me.upgrade() {
                    me.send();
                }
            };
            let _ = field.input.clone().on_first(move |_, event| {
                let is_enter = matches!(event, Event::KeyDown { key: Key::ENTER, .. });
                if is_enter {
                    send_it(&on_enter);
                }
                is_enter
            });
            let button = PaperButton::new(Look::Send, words::get("Send"), move || send_it(&on_send));
            let button = button.id("ObjectionSend").margin(8.0, -3.0, 0.0, 0.0).down(Place::Center);
            let row = grid(&[Track::Share(1.0), Track::Auto], &[], [field.el.clone(), button.el.slot((1, 0))]);
            let seam = drawing(Size::new(0.0, 1.0), |el, canvas| canvas.fill_rect(Rect::at(Point::default(), el.size()), ink::SEAM));
            let all = [scroll.clone(), seam.margin(edges(0.0, 0.0, 0.0, 8.0)), row.margin(edges(0.0, 4.0, 0.0, 0.0))];
            Self {
                me: me.clone(),
                el: column(0.0, all),
                field,
                thread,
                scroll,
                thinking: RefCell::default(),
                is_unanswered: Cell::default(),
                send: Box::new(send),
                keep: Box::new(keep),
            }
        })
    }

    /// An answer is on its way.
    pub fn is_waiting(&self) -> bool {
        self.thinking.borrow().is_some()
    }

    fn send(&self) {
        let text = self.field.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.field.set_text("");
        self.add(&mine(&text));
        self.is_unanswered.set(true);
        self.think(true);
        (self.send)(text);
    }

    /// One thinking line, however many messages are on their way.
    fn think(&self, is_on: bool) {
        if !is_on {
            if let Some(line) = self.thinking.take() {
                self.thread.remove(&line);
            }
        } else if !self.is_waiting() {
            let line = fuses(&format!("{}…", words::get("Thinking")), true);
            self.add(&line);
            *self.thinking.borrow_mut() = Some(line);
        }
    }

    /// Fuse started or stopped working. Stopped without an answer, it was cancelled, and the thinking line goes. A second message cancels
    /// the first and starts again at once, which brings the line back.
    pub fn working(&self, is_on: bool) {
        self.think(is_on && self.is_unanswered.get());
    }
    /// No answer is coming: it failed.
    pub fn give_up(&self) {
        self.is_unanswered.set(false);
        self.think(false);
    }

    /// Fuse's answer, below the user's message; with Keep and Fix for a flaw it still wants changed.
    pub fn answer(&self, reply: &ObjectionReply) {
        self.give_up();
        let line = fuses(&reply.text, false);
        if let Some(number) = reply.confirm.and_then(|n| usize::try_from(n).ok()) {
            let chip = |name: &str, is_kept: bool| {
                let (me, line) = (self.me.clone(), line.weak());
                let word = words::get(&format!("Chip{name}"));
                let chip = PaperButton::new(Look::Chip, word, move || {
                    if let (Some(me), Some(line)) = (me.upgrade(), line.get()) {
                        me.choose(&line, number, is_kept);
                    }
                });
                chip.id(&format!("Objection{name}{number}"))
            };
            line.add(row(6.0, [chip("Keep", true).el, chip("Fix", false).el]).margin(edges(0.0, 5.0, 0.0, 0.0)));
        }
        self.add(&line);
    }
    fn choose(&self, line: &El, number: usize, is_kept: bool) {
        if let Some(chips) = line.children().get(1) {
            line.remove(chips);
        }
        if is_kept {
            (self.keep)(number);
        }
        self.add(&fuses(&words::fill(if is_kept { "ObjectionKeptLine" } else { "ObjectionFixLine" }, &[&number]), false));
    }

    fn add(&self, message: &El) {
        message.set_margin(edges(0.0, if self.thread.children().is_empty() { 0.0 } else { 6.0 }, 0.0, 0.0));
        self.thread.add(message.clone());
        self.scroll.show(true);
        // The newest at the bottom, in view, once it is laid out.
        let scroll = self.scroll.weak();
        later(move || {
            if let Some(scroll) = scroll.get()
                && let Some(host) = scroll.host()
            {
                host.lay_out();
                scroll.widget::<Scroll>().expect("made with one").go_to(&scroll, f64::MAX);
            }
        });
    }

    /// Messages so far, oldest first, as they read.
    #[cfg(test)]
    pub fn said(&self) -> Vec<String> {
        let read = |message: &El| {
            let who = if &*message.get_id() == "ObjectionMine" { "me" } else { "fuse" };
            format!("{who}: {}", message.descendants().iter().find_map(super::controls::said).unwrap())
        };
        self.thread.children().iter().map(read).collect()
    }
}

/// The user's own words: a grey bubble with one sharper corner, at the right.
struct Bubble;

impl Widget for Bubble {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let Size { w, h } = el.size();
        canvas.fill_rounded(rect(0.0, 0.0, w, h), 12.0, ink::CAP);
        canvas.fill_rounded(rect(w - 14.0, h - 17.0, 14.0, 17.0), 3.0, ink::CAP);
    }
}

fn mine(text: &str) -> El {
    let words = fuse_ui::text(spec(text, ink::body(12.5), true)).ink(Some(ink::PAPER)).margin(edges(10.0, 6.0, 10.0, 6.0));
    El::new(Bubble).with([words]).across(Place::End).max_width(320.0).id("ObjectionMine")
}

fn fuses(text: &str, is_italic: bool) -> El {
    let font = Font { italic: is_italic, ..ink::body(12.5) };
    let words = fuse_ui::text(spec(text, font, true)).ink(Some(ink::SAID)).role(Role::Status).name(text);
    column(0.0, [words]).across(Place::Start).max_width(340.0).id(if is_italic { "ObjectionThinking" } else { "ObjectionFuse" })
}
