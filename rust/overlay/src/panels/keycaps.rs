//! One choice of several, as mechanical keys seen from above. Keys are machine-made: straight, level and all the same size, so they
//! never slip.

use std::cell::Cell;

use fuse_ui::*;

use super::controls::{bold, line};
use crate::drawing::{ink, smudge};

const LEFT: f64 = 9.0;
const TOP: f64 = 4.0;

struct Cap {
    words: TextLayout,
    is_checked: Cell<bool>,
    choose: Box<dyn Fn()>,
}

/// One key. The keys of a tray are one choice: pressing one lets go of the others.
#[derive(Clone)]
pub struct Keycap {
    pub el: El,
}

impl Keycap {
    pub fn new(text: &str, is_checked: bool, choose: impl Fn() + 'static) -> Self {
        let cap = Cap { words: line(text, bold(11.5)), is_checked: Cell::new(is_checked), choose: Box::new(choose) };
        let el = El::new(cap).role(Role::Radio).name(text).height(48.0).tab_stop(is_checked);
        let me = el.weak();
        let el = el.on_click(move || {
            if let Some(el) = me.get() {
                Self { el }.check();
            }
        });
        Self { el }
    }
    pub fn of(el: &El) -> Option<Self> {
        el.widget::<Cap>().map(|_| Self { el: el.clone() })
    }
    pub fn id(self, id: &str) -> Self {
        Self { el: self.el.id(id) }
    }
    fn cap(&self) -> &Cap {
        self.el.widget().expect("only made with one")
    }
    pub fn is_checked(&self) -> bool {
        self.cap().is_checked.get()
    }
    fn set(&self, is_checked: bool) {
        self.cap().is_checked.set(is_checked);
        // Tab reaches only the chosen one.
        self.el.set_tab_stop(is_checked);
        self.el.invalidate_paint();
    }
    pub fn check(&self) {
        if self.is_checked() {
            return;
        }
        for other in self.el.parent().iter().flat_map(|p| p.children().to_vec()).filter_map(|e| Self::of(&e)) {
            other.set(false);
        }
        self.set(true);
        (self.cap().choose)();
    }
}

impl Widget for Cap {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    /// Wide enough for its word with room on both sides inside the top face; the tray gives every key the widest one's width.
    fn measure(&self, _: &El, _: Size) -> Size {
        Size::new((self.words.size().w + 2.0 * LEFT + 16.0).max(52.0), 48.0)
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let Size { w, h } = el.size();
        let (right, bottom) = (w - 9.0, h - 12.0);
        if right <= LEFT {
            return;
        }
        let is_checked = self.is_checked.get();
        let key = if is_checked {
            ink::ORANGE
        } else if el.is_hovered() {
            ink::mix(ink::PAPER, ink::ORANGE, 0.86)
        } else {
            ink::mix(ink::PAPER, ink::IRON, 0.93)
        };
        let down = if el.is_pressed() {
            4.0
        } else if is_checked {
            2.0
        } else {
            0.0
        };
        canvas.with_transform(Matrix::shift(0.0, down), |canvas| {
            let body = Path::rounded(rect(1.0, 1.0, w - 2.0, h - 2.0), 9.0);
            canvas.fill(&body, ink::mix(key, ink::IRON, 0.62));
            let scale = canvas.scale();
            canvas.with_shape(&body, |canvas| {
                // Four slopes that run into each other, with no line between them.
                smudge::SMALL.draw(canvas, &format!("key {key:?} {w:.1} {h:.1}"), rect(0.0, 0.0, w, h), scale, |c| {
                    let mut side = |color, points: [(f64, f64); 4]| c.fill(&Path::lines(&points.map(|(x, y)| pt(x, y)), true), color);
                    side(ink::mix(key, Color::WHITE, 0.92), [(0.0, 0.0), (w, 0.0), (right, TOP + 3.0), (LEFT, TOP + 3.0)]);
                    side(ink::mix(key, ink::IRON, 0.84), [(0.0, 0.0), (LEFT + 3.0, TOP), (LEFT + 3.0, bottom), (0.0, h)]);
                    side(ink::mix(key, ink::IRON, 0.74), [(w, 0.0), (right - 3.0, TOP), (right - 3.0, bottom), (w, h)]);
                });
            });
            canvas.stroke(&body, &pen(ink::IRON, 1.5));
            let face = rect(LEFT, TOP, right - LEFT, bottom - TOP);
            canvas.fill_rounded(face, 8.0, key);
            canvas.stroke_rounded(face, 8.0, &pen(ink::mix(key, Color::WHITE, 0.70), 1.2));
            let words = self.words.size();
            canvas.text(pt((w - words.w) / 2.0, (TOP + bottom - words.h) / 2.0), &self.words, ink::IRON);
        });
        if el.shows_focus() {
            let ring = pen(if is_checked { ink::PAPER } else { ink::ORANGE }, 2.5);
            canvas.stroke_rounded(rect(1.0, 1.0, w - 2.0, h - 2.0), 10.0, &ring);
        }
    }
}

/// The dark tray the keys stand in.
struct Tray;

impl Widget for Tray {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let all = Rect::at(Point::default(), el.size());
        canvas.fill_rounded(all.shift(pt(0.0, 2.0)), 14.0, ink::mix(ink::IRON, ink::PAPER, 0.45));
        canvas.fill_rounded(all, 14.0, ink::IRON);
    }
}

/// Keys on an even grid in their tray. Tab reaches the chosen key; arrows move the choice.
pub fn key_tray(name: &str, columns: usize, keys: impl IntoIterator<Item = Keycap>) -> El {
    let grid = uniform(columns, keys.into_iter().map(|k| k.el.margin(edges(2.0, 2.0, 2.0, 2.0)))).margin(edges(5.0, 5.0, 5.0, 7.0));
    let on = grid.weak();
    El::new(Tray).with([grid]).role(Role::Group).name(name).on_first(move |_, event| {
        let (Event::KeyDown { key, .. }, Some(grid)) = (event, on.get()) else { return false };
        let step = match *key {
            Key::LEFT => -1,
            Key::RIGHT => 1,
            Key::UP => -(columns as isize),
            Key::DOWN => columns as isize,
            _ => return false,
        };
        let keys = grid.children();
        let Some(at) = keys.iter().position(El::is_focused) else { return false };
        if let Some(next) = at.checked_add_signed(step).and_then(|i| keys.get(i)) {
            Keycap::of(next).expect("a tray holds only keys").check();
            next.focus();
        }
        true
    })
}

/// A key to hold, drawn like the keycaps but small and not pressable: it shows which key, it does nothing.
pub fn key_label(text: &str) -> El {
    let words = line(text, bold(11.5));
    drawing(Size::new((words.size().w + 18.0).max(34.0), 30.0), move |el, canvas| {
        let Size { w, h } = el.size();
        let paper = ink::mix(ink::PAPER, ink::IRON, 0.93);
        let body = rect(0.7, 0.7, w - 1.4, h - 1.4);
        canvas.fill_rounded(body, 7.0, ink::mix(paper, ink::IRON, 0.62));
        canvas.stroke_rounded(body, 7.0, &pen(ink::IRON, 1.4));
        canvas.fill_rounded(rect(4.0, 2.5, w - 8.0, h - 9.0), 6.0, paper);
        canvas.text(pt((w - words.size().w) / 2.0, (h - 6.0 - words.size().h) / 2.0), &words, ink::IRON);
    })
    .role(Role::Text)
    .name(text)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn arrows_move_the_choice_and_tab_reaches_only_the_chosen_key() {
        stop_the_clock();
        let chosen: Rc<RefCell<Vec<usize>>> = Rc::default();
        let keys: Vec<_> = ["Select", "Pen", "Arrow", "Text"]
            .iter()
            .enumerate()
            .map(|(i, word)| {
                let to = chosen.clone();
                Keycap::new(word, i == 0, move || to.borrow_mut().push(i))
            })
            .collect();
        let tray = key_tray("Tools", 2, keys.clone()).place(Place::Start, Place::Start);
        let host = Host::off_screen(layers([tray]), Size::new(400.0, 300.0), 1.0);
        host.lay_out();
        // All the same size, whatever their word.
        assert!(keys.iter().all(|k| k.el.size() == keys[0].el.size()));
        let is_checked = || keys.iter().map(Keycap::is_checked).collect::<Vec<_>>();
        let press = |key| host.key_down(key, Mods::default(), false);
        press(Key::TAB);
        assert!(keys[0].el.is_focused());
        press(Key::DOWN);
        assert_eq!(is_checked(), [false, false, true, false]);
        assert!(keys[2].el.is_focused());
        press(Key::RIGHT);
        // Past the last one there is nothing, and the choice stays.
        press(Key::RIGHT);
        press(Key::DOWN);
        assert_eq!(is_checked(), [false, false, false, true]);
        keys[3].el.press();
        assert_eq!(*chosen.borrow(), [2, 3]);
        keys[1].el.press();
        assert_eq!((is_checked(), chosen.borrow().len()), (vec![false, true, false, false], 3));
    }
}
