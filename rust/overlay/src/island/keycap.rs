//! A key on the island's menu: its word and the key that does the same, on a raised dark cap that turns orange under the pointer.

use std::cell::Cell;
use std::rc::Rc;

use fuse_ui::{Align, Color, El, Font, Role, Size, TextLayout, TextSpec, drawing, pt, rect};

use crate::drawing::ink;

const DEEP: Color = Color::rgb(0x11, 0x11, 0x11);
const FACE: f64 = 38.0;
const END: f64 = 14.0;
const GAP: f64 = 8.0;

pub struct Keycap {
    pub el: El,
    pub word: &'static str,
    shows_key: Rc<Cell<bool>>,
    is_selected: Rc<Cell<bool>>,
}

fn line(text: &str, font: Font) -> TextLayout {
    TextLayout::new(&TextSpec {
        text: text.to_owned(),
        font,
        runs: vec![],
        max_width: f64::INFINITY,
        align: Align::Left,
        wrap: false,
        line_height: None,
        max_lines: None,
    })
}

impl Keycap {
    pub fn new(id: &str, word: &'static str, key: &'static str, press: impl Fn() + 'static) -> Self {
        let (shows_key, is_selected) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let words = line(word, Font { weight: 700, ..ink::body(13.5) });
        let keys = line(key, Font { weight: 700, ..ink::code(10.0) });
        let size = Size::new(END + words.size().w + GAP + keys.size().w + END, FACE + 3.0);
        let (shows, selected) = (shows_key.clone(), is_selected.clone());
        let el = drawing(size, move |el, canvas| {
            let width = el.size().w;
            let is_lit = selected.get() || el.is_hovered();
            let face = rect(0.0, if el.is_pressed() { 3.0 } else { 0.0 }, width, FACE);
            if !el.is_pressed() {
                canvas.fill_rounded(face.shift(pt(0.0, 3.0)), 9.0, DEEP);
            }
            canvas.fill_rounded(face, 9.0, if is_lit { ink::ORANGE } else { ink::CAP });
            let on = if is_lit { ink::IRON } else { ink::PAPER };
            let (w, k) = (words.size(), keys.size());
            // The cap is as wide without its key, so nothing moves when it comes.
            let x = if shows.get() { END } else { (width - w.w) / 2.0 };
            canvas.text(pt(x, face.y + (FACE - w.h) / 2.0), &words, on);
            if shows.get() {
                canvas.with_opacity(0.6, |canvas| canvas.text(pt(END + w.w + GAP, face.y + (FACE - k.h) / 2.0 + 1.0), &keys, on));
            }
        });
        let el = el.role(Role::Button).name(word).id(id).on_click(press).focusable(false);
        Self { el, word, shows_key, is_selected }
    }
    pub fn shows_key(&self) -> bool {
        self.shows_key.get()
    }
    pub fn set_shows_key(&self, shows: bool) {
        if self.shows_key.replace(shows) != shows {
            self.el.invalidate_paint();
        }
    }
    pub fn set_selected(&self, is_selected: bool) {
        if self.is_selected.replace(is_selected) != is_selected {
            self.el.invalidate_paint();
        }
    }
}
