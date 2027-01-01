//! A box to write in. Text from the keyboard, from an input method and from the clipboard all go in here; Vietnamese keyboards that
//! rewrite a word by sending Backspace and new letters work, because each of those is an ordinary key.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use crate::clipboard::Clipboard;
use crate::element::*;
use crate::events::*;
use crate::geometry::*;
use crate::paint::*;
use crate::text::*;
use crate::timing::*;

const UNDO: usize = 200;
const BLINK: Duration = Duration::from_millis(530);

#[derive(Clone, Default, PartialEq)]
struct State {
    /// UTF-16, as DirectWrite and Windows count.
    text: Vec<u16>,
    /// Where the selection began, and where the caret is.
    anchor: usize,
    caret: usize,
}

impl State {
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    Typing,
    Erasing,
    Other,
}

type Hooks = RefCell<Vec<Rc<dyn Fn()>>>;
type Question = RefCell<Option<Rc<dyn Fn() -> bool>>>;

pub struct Input {
    state: RefCell<State>,
    composing: RefCell<(Vec<u16>, usize)>,
    layout: RefCell<Option<Rc<TextLayout>>>,
    width: Cell<f64>,
    font: Font,
    selection: Color,
    /// Enter starts a new line. Without this it is left to whoever listens.
    pub takes_enter: Cell<bool>,
    pub max_length: Cell<usize>,
    /// The column Up and Down keep to.
    goal: Cell<Option<f64>>,
    undo: RefCell<Vec<State>>,
    redo: RefCell<Vec<State>>,
    doing: Cell<Doing>,
    /// Everything on one line, which slides along to keep the caret in view instead of wrapping.
    is_line: Cell<bool>,
    slide: Cell<f64>,
    is_lit: Cell<bool>,
    blink: RefCell<Option<Timer>>,
    is_selecting: Cell<bool>,
    changed: Hooks,
    pasting: Question,
}

pub fn input(font: Font, selection: Color) -> El {
    El::new(Input {
        state: RefCell::default(),
        composing: RefCell::default(),
        layout: RefCell::default(),
        width: Cell::new(f64::INFINITY),
        font,
        selection,
        takes_enter: Cell::default(),
        max_length: Cell::new(usize::MAX),
        goal: Cell::default(),
        undo: RefCell::default(),
        redo: RefCell::default(),
        doing: Cell::new(Doing::Other),
        is_line: Cell::default(),
        slide: Cell::default(),
        is_lit: Cell::default(),
        blink: RefCell::default(),
        is_selecting: Cell::default(),
        changed: RefCell::default(),
        pasting: RefCell::default(),
    })
    .role(Role::TextInput)
    .focusable(true)
    .cursor(Some(Cursor::Text))
}

fn is_low(u: u16) -> bool {
    (0xDC00..=0xDFFF).contains(&u)
}

#[derive(PartialEq)]
enum Sort {
    Space,
    Word,
    Mark,
}

fn sort(u: u16) -> Sort {
    match char::from_u32(u as u32) {
        Some(c) if c.is_whitespace() => Sort::Space,
        // Combining accents belong to their letter.
        Some(c) if c.is_alphanumeric() || c == '_' || ('\u{300}'..='\u{36F}').contains(&c) => Sort::Word,
        None => Sort::Word,
        _ => Sort::Mark,
    }
}

impl Input {
    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.state.borrow().text)
    }
    /// Replaces all of it and puts the caret at the end. Cannot be undone.
    pub fn set_text(&self, el: &El, text: &str) {
        let text: Vec<u16> = text.replace("\r\n", "\n").encode_utf16().collect();
        let end = text.len();
        *self.state.borrow_mut() = State { text, anchor: end, caret: end };
        self.undo.borrow_mut().clear();
        self.redo.borrow_mut().clear();
        // What is typed next is a step of its own.
        self.doing.set(Doing::Other);
        self.after_change(el);
    }
    pub fn on_change(&self, changed: impl Fn() + 'static) {
        self.changed.borrow_mut().push(Rc::new(changed));
    }
    /// Asked before text is pasted; true means it took what is on the clipboard itself, such as a picture.
    pub fn on_paste(&self, pasting: impl Fn() -> bool + 'static) {
        *self.pasting.borrow_mut() = Some(Rc::new(pasting));
    }
    pub fn select_all(&self, el: &El) {
        let end = self.state.borrow().text.len();
        self.select(el, 0..end);
    }
    pub fn select(&self, el: &El, range: Range<usize>) {
        {
            let mut s = self.state.borrow_mut();
            let end = s.text.len();
            (s.anchor, s.caret) = (range.start.min(end), range.end.min(end));
        }
        self.after_move(el);
    }
    pub fn selected(&self) -> String {
        let s = self.state.borrow();
        String::from_utf16_lossy(&s.text[s.selection()])
    }

    /// One line only, however long the text gets.
    pub fn keep_to_one_line(&self) {
        self.is_line.set(true);
    }
    /// The caret is on the last line, so Down has nowhere to go in the box.
    pub fn is_on_last_line(&self) -> bool {
        let layout = self.layout();
        let (at, h) = layout.caret(self.state.borrow().caret as u32);
        at.y + h * 1.5 >= layout.size().h
    }
    fn follow_caret(&self, width: f64) {
        let layout = self.layout();
        let caret = layout.caret(self.shown().1 as u32).0.x;
        let most = (layout.size().w + 1.0 - width).max(0.0);
        self.slide.set(self.slide.get().max(caret + 1.0 - width).min(caret).clamp(0.0, most));
    }

    /// What is seen: the text with what an input method has open put in at the caret.
    fn shown(&self) -> (Vec<u16>, usize, Range<usize>) {
        let (s, c) = (self.state.borrow(), self.composing.borrow());
        let mut text = s.text.clone();
        text.splice(s.caret..s.caret, c.0.iter().copied());
        (text, s.caret + c.1.min(c.0.len()), s.caret..s.caret + c.0.len())
    }
    fn layout(&self) -> Rc<TextLayout> {
        let mut layout = self.layout.borrow_mut();
        if let Some(found) = layout.as_ref() {
            return found.clone();
        }
        let (text, _, open) = self.shown();
        let made = Rc::new(TextLayout::new(&TextSpec {
            text: String::from_utf16_lossy(&text),
            font: self.font.clone(),
            runs: vec![Run { range: open.start as u32..open.end as u32, underline: true, ..Default::default() }],
            max_width: if self.is_line.get() { f64::INFINITY } else { self.width.get() },
            align: Align::Left,
            wrap: !self.is_line.get(),
            line_height: None,
            max_lines: None,
        }));
        *layout = Some(made.clone());
        made
    }
    /// In its own units.
    fn caret_box(&self) -> Rect {
        let (at, h) = self.layout().caret(self.shown().1 as u32);
        rect(at.x - self.slide.get(), at.y, 1.0, h)
    }

    fn after_change(&self, el: &El) {
        *self.layout.borrow_mut() = None;
        el.set_name(&el.get_name());
        el.invalidate_layout();
        self.after_move(el);
        let changed = self.changed.borrow().clone();
        changed.iter().for_each(|c| c());
    }
    fn after_move(&self, el: &El) {
        self.goal.set(None);
        self.restart_blink(el);
        el.invalidate_paint();
        // Once it is laid out: what was typed may have added a line.
        let el = el.clone();
        later(move || {
            let (Some(host), Some(me)) = (el.host(), el.widget::<Input>()) else { return };
            host.lay_out();
            if me.is_line.get() {
                me.follow_caret(el.size().w);
                el.invalidate_paint();
            }
            let caret = me.caret_box();
            for around in el.ancestors().skip(1) {
                if let (Some(scroll), Some(m)) = (around.widget::<crate::Scroll>(), el.to(&around)) {
                    scroll.show(&around, m.bounds(caret));
                }
            }
            if el.is_focused() {
                host.set_caret(el.to_window().bounds(caret));
            }
        });
    }
    fn restart_blink(&self, el: &El) {
        if !el.is_focused() {
            self.is_lit.set(false);
            *self.blink.borrow_mut() = None;
            return;
        }
        self.is_lit.set(true);
        let weak = el.weak();
        *self.blink.borrow_mut() = Some(every(BLINK, move || {
            let Some(el) = weak.get() else { return };
            if let Some(me) = el.widget::<Input>() {
                me.is_lit.set(!me.is_lit.get());
                el.invalidate_paint();
            }
        }));
    }

    /// Notes how it was, so it can be brought back. Letters typed in a row are one step.
    fn remember(&self, doing: Doing) {
        self.redo.borrow_mut().clear();
        if doing != Doing::Other && self.doing.replace(doing) == doing {
            return;
        }
        self.doing.set(doing);
        let mut undo = self.undo.borrow_mut();
        if undo.len() == UNDO {
            undo.remove(0);
        }
        undo.push(self.state.borrow().clone());
    }
    fn go_back(&self, el: &El, from: &RefCell<Vec<State>>, to: &RefCell<Vec<State>>) {
        let Some(before) = from.borrow_mut().pop() else { return };
        to.borrow_mut().push(self.state.replace(before));
        self.doing.set(Doing::Other);
        self.after_change(el);
    }

    /// Puts this in the place of the selection.
    pub fn insert(&self, el: &El, text: &str) {
        self.put(el, text, Doing::Other);
    }
    fn put(&self, el: &El, text: &str, doing: Doing) {
        let mut new: Vec<u16> = text.replace("\r\n", "\n").replace('\r', "\n").encode_utf16().collect();
        if !self.takes_enter.get() {
            new.iter_mut().filter(|u| **u == b'\n' as u16).for_each(|u| *u = b' ' as u16);
        }
        let selection = self.state.borrow().selection();
        let room = self.max_length.get().saturating_sub(self.state.borrow().text.len() - selection.len());
        if new.len() > room {
            new.truncate(room);
            // Not half a character.
            if new.last().is_some_and(|u| (0xD800..=0xDBFF).contains(u)) {
                new.pop();
            }
        }
        if new.is_empty() && selection.is_empty() {
            return;
        }
        self.remember(if selection.is_empty() { doing } else { Doing::Other });
        // A new word is a new step.
        if new.last().is_some_and(|u| sort(*u) == Sort::Space) {
            self.doing.set(Doing::Other);
        }
        {
            let mut s = self.state.borrow_mut();
            let end = selection.start + new.len();
            s.text.splice(selection, new);
            (s.anchor, s.caret) = (end, end);
        }
        self.after_change(el);
    }
    fn erase(&self, el: &El, range: Range<usize>, doing: Doing) {
        if range.is_empty() {
            return;
        }
        self.remember(doing);
        {
            let mut s = self.state.borrow_mut();
            (s.anchor, s.caret) = (range.start, range.start);
            s.text.drain(range);
        }
        self.after_change(el);
    }

    fn before(&self, at: usize) -> usize {
        let s = self.state.borrow();
        let mut to = at.saturating_sub(1);
        // An arrow steps over a letter with all its accents.
        while to > 0 && (is_low(s.text[to]) || (0x300..=0x36F).contains(&s.text[to])) {
            to -= 1;
        }
        to
    }
    fn behind(&self, at: usize) -> usize {
        let s = self.state.borrow();
        let mut to = (at + 1).min(s.text.len());
        while to < s.text.len() && (is_low(s.text[to]) || (0x300..=0x36F).contains(&s.text[to])) {
            to += 1;
        }
        to
    }
    fn word_before(&self, mut at: usize) -> usize {
        let s = self.state.borrow();
        while at > 0 && sort(s.text[at - 1]) == Sort::Space {
            at -= 1;
        }
        if at > 0 {
            let kind = sort(s.text[at - 1]);
            while at > 0 && sort(s.text[at - 1]) == kind {
                at -= 1;
            }
        }
        at
    }
    fn word_behind(&self, mut at: usize) -> usize {
        let s = self.state.borrow();
        if at < s.text.len() {
            let kind = sort(s.text[at]);
            while at < s.text.len() && sort(s.text[at]) == kind {
                at += 1;
            }
        }
        while at < s.text.len() && sort(s.text[at]) == Sort::Space {
            at += 1;
        }
        at
    }
    /// The word around a place, for a double click.
    fn word_at(&self, at: usize) -> Range<usize> {
        let s = self.state.borrow();
        let Some(kind) = s.text.get(at.min(s.text.len().saturating_sub(1))).map(|u| sort(*u)) else { return 0..0 };
        let mut r = at.min(s.text.len() - 1)..at.min(s.text.len() - 1) + 1;
        while r.start > 0 && sort(s.text[r.start - 1]) == kind {
            r.start -= 1;
        }
        while r.end < s.text.len() && sort(s.text[r.end]) == kind {
            r.end += 1;
        }
        r
    }

    fn move_to(&self, el: &El, to: usize, keep: bool) {
        {
            let mut s = self.state.borrow_mut();
            s.caret = to;
            if !keep {
                s.anchor = to;
            }
        }
        self.doing.set(Doing::Other);
        self.after_move(el);
    }
    /// A line up or down, keeping to the column. None at the first or last line.
    fn line(&self, down: bool) -> Option<usize> {
        let layout = self.layout();
        let (at, h) = layout.caret(self.state.borrow().caret as u32);
        let x = self.goal.get().unwrap_or(at.x);
        self.goal.set(Some(x));
        let y = if down { at.y + h * 1.5 } else { at.y - h * 0.5 };
        (y > 0.0 && y < layout.size().h).then(|| layout.index_at(pt(x, y)) as usize)
    }
    /// The start or the end of the line as it is wrapped.
    fn line_end(&self, end: bool) -> usize {
        let layout = self.layout();
        let caret = self.state.borrow().caret as u32;
        let (at, h) = layout.caret(caret);
        let to = layout.index_at(pt(if end { 1e6 } else { -1.0 }, at.y + h / 2.0)) as usize;
        // The end of a line that was broken by Enter is before the break.
        let s = self.state.borrow();
        if end && to > 0 && to <= s.text.len() && s.text[to - 1] == b'\n' as u16 && to > s.caret { to - 1 } else { to }
    }

    fn copy(&self) -> bool {
        let text = self.selected();
        if text.is_empty() {
            return false;
        }
        let done = Clipboard::open().and_then(|c| {
            c.clear()?;
            c.put_text(&text)
        });
        if let Err(error) = &done {
            crate::note(format!("The text was not copied: {error}"));
        }
        done.is_ok()
    }
    fn paste(&self, el: &El) {
        let pasting = self.pasting.borrow().clone();
        if pasting.is_some_and(|p| p()) {
            return;
        }
        let text = Clipboard::open().ok().and_then(|c| c.text());
        if let Some(text) = text {
            self.insert(el, &text);
        }
    }

    fn key(&self, el: &El, key: Key, mods: Mods) -> bool {
        let s = self.state.borrow().clone();
        let selection = s.selection();
        // AltGr is Ctrl and Alt together: it types letters.
        if mods.alt {
            return false;
        }
        match key {
            Key::LEFT if !mods.ctrl && !mods.shift && !selection.is_empty() => self.move_to(el, selection.start, false),
            Key::RIGHT if !mods.ctrl && !mods.shift && !selection.is_empty() => self.move_to(el, selection.end, false),
            Key::LEFT => self.move_to(el, if mods.ctrl { self.word_before(s.caret) } else { self.before(s.caret) }, mods.shift),
            Key::RIGHT => self.move_to(el, if mods.ctrl { self.word_behind(s.caret) } else { self.behind(s.caret) }, mods.shift),
            Key::UP | Key::DOWN => {
                let Some(to) = self.line(key == Key::DOWN) else {
                    // Whoever listens may use it: a list under the box, for one.
                    return false;
                };
                let goal = self.goal.get();
                self.move_to(el, to, mods.shift);
                self.goal.set(goal);
            }
            Key::HOME => self.move_to(el, if mods.ctrl { 0 } else { self.line_end(false) }, mods.shift),
            Key::END => self.move_to(el, if mods.ctrl { s.text.len() } else { self.line_end(true) }, mods.shift),
            Key::BACK if !selection.is_empty() => self.erase(el, selection, Doing::Other),
            Key::DELETE if !selection.is_empty() => {
                if !mods.shift || self.copy() {
                    self.erase(el, selection, Doing::Other);
                }
            }
            Key::BACK if mods.ctrl => self.erase(el, self.word_before(s.caret)..s.caret, Doing::Other),
            // One character, not the letter with its accents: a keyboard program takes back exactly what it sent.
            Key::BACK => {
                let one = if s.caret >= 2 && is_low(s.text[s.caret - 1]) { 2 } else { 1 };
                self.erase(el, s.caret.saturating_sub(one)..s.caret, Doing::Erasing);
            }
            Key::DELETE => {
                self.erase(el, s.caret..if mods.ctrl { self.word_behind(s.caret) } else { self.behind(s.caret) }, Doing::Erasing)
            }
            Key::ENTER if self.takes_enter.get() && !mods.ctrl => self.put(el, "\n", Doing::Other),
            Key::INSERT if mods.shift => self.paste(el),
            Key::INSERT if mods.ctrl => {
                self.copy();
            }
            _ if !mods.ctrl => return false,
            _ if key == Key::char('A') => self.select_all(el),
            _ if key == Key::char('C') => {
                self.copy();
            }
            _ if key == Key::char('X') => {
                if self.copy() {
                    self.erase(el, selection, Doing::Other);
                }
            }
            _ if key == Key::char('V') => self.paste(el),
            _ if key == Key::char('Z') && mods.shift => self.go_back(el, &self.redo, &self.undo),
            _ if key == Key::char('Z') => self.go_back(el, &self.undo, &self.redo),
            _ if key == Key::char('Y') => self.go_back(el, &self.redo, &self.undo),
            _ => return false,
        }
        true
    }

    fn index_at(&self, el: &El, at: Point) -> usize {
        let own = el.to_window().inverse().map_or(at, |m| m.apply(at));
        (self.layout().index_at(own + pt(self.slide.get(), 0.0)) as usize).min(self.state.borrow().text.len())
    }

    /// The words, what is selected of them, and the caret.
    fn paint_words(&self, el: &El, canvas: &mut Canvas) {
        let layout = self.layout();
        let start = pt(-self.slide.get(), 0.0);
        let selection = self.state.borrow().selection();
        if el.is_focused() && self.composing.borrow().0.is_empty() {
            for b in layout.boxes(selection.start as u32..selection.end as u32) {
                canvas.fill_rect(b.shift(start), self.selection);
            }
        }
        canvas.text(start, &layout, el.ink_here());
        if self.is_lit.get() && el.is_focused() {
            canvas.fill_rect(self.caret_box(), el.ink_here());
        }
    }
}

impl Widget for Input {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, room: Size) -> Size {
        // Room for the caret behind the last letter.
        let width = (room.w - 1.0).max(1.0);
        if self.width.replace(width) != width {
            *self.layout.borrow_mut() = None;
        }
        let size = self.layout().size();
        Size::new(if self.is_line.get() { (size.w + 1.0).min(room.w) } else { size.w + 1.0 }, size.h)
    }
    fn arrange(&self, _: &El, size: Size) {
        if self.is_line.get() {
            self.follow_caret(size.w);
            return;
        }
        let width = (size.w - 1.0).max(1.0);
        if self.width.get() > width && self.layout().size().w > width {
            self.width.set(width);
            *self.layout.borrow_mut() = None;
        }
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        if self.is_line.get() {
            let Size { w, h } = el.size();
            canvas.with_clip(rect(0.0, -4.0, w, h + 8.0), |canvas| self.paint_words(el, canvas));
        } else {
            self.paint_words(el, canvas);
        }
    }
    fn event(&self, el: &El, event: &Event) -> bool {
        match event {
            Event::Text(text) => {
                self.put(el, text, Doing::Typing);
                true
            }
            Event::Composing { text, caret } => {
                let new: Vec<u16> = text.encode_utf16().collect();
                if new.is_empty() && self.composing.borrow().0.is_empty() {
                    return true;
                }
                // A let of its own: erasing changes what is borrowed here.
                let selection = self.state.borrow().selection();
                if !new.is_empty() && !selection.is_empty() {
                    self.erase(el, selection, Doing::Other);
                }
                *self.composing.borrow_mut() = (new, *caret as usize);
                *self.layout.borrow_mut() = None;
                el.invalidate_layout();
                self.after_move(el);
                true
            }
            Event::KeyDown { key, mods, .. } => self.key(el, *key, *mods),
            Event::Down { at, button: Button::Left, clicks, mods } => {
                // A half-typed word stays where it was typed; only the caret moves.
                let is_composing = !self.composing.borrow().0.is_empty();
                if is_composing && let Some(host) = el.host() {
                    host.commit_composition();
                }
                let to = self.index_at(el, *at);
                match clicks {
                    1 => {
                        self.move_to(el, to, mods.shift);
                        self.is_selecting.set(true);
                        el.capture();
                    }
                    2 => self.select(el, self.word_at(to)),
                    _ => self.select_all(el),
                }
                true
            }
            Event::Move { at, .. } if self.is_selecting.get() => {
                self.move_to(el, self.index_at(el, *at), true);
                true
            }
            Event::Up { .. } if self.is_selecting.take() => {
                el.release_capture();
                true
            }
            Event::CaptureLost => {
                self.is_selecting.set(false);
                false
            }
            Event::Focused | Event::Blurred => {
                self.after_move(el);
                false
            }
            _ => false,
        }
    }
}
