//! The page's own colours to pick from, and a box for any other.

use std::rc::Rc;

use fuse_ui::*;

use super::art::parse;
use crate::drawing::hand::{self, PaperShape};
use crate::drawing::ink;
use crate::panels::controls::{paper_input, tip};

const ROOM: f64 = 34.0;
const ACROSS: f64 = 5.0 * ROOM;

pub struct ColourCard {
    pub el: El,
    #[cfg(test)]
    pub hex: crate::panels::controls::Field,
}

impl ColourCard {
    pub fn new(colours: &[String], pick: impl Fn(&str) + 'static) -> Self {
        let pick: Rc<dyn Fn(&str)> = Rc::new(pick);
        let dabs: Vec<_> = colours.iter().map(|hex| dab(hex, pick.clone())).collect();
        let hex = paper_input("#1F6FEB", 14.0).id("ColourHex");
        hex.widget().max_length.set(7);
        let typed = hex.clone();
        let line = hex.el.clone().width(ACROSS - 20.0).across(Place::Start).on_first(move |_, event| {
            if !matches!(event, Event::KeyDown { key: Key::ENTER, .. }) {
                return false;
            }
            let hex = format!("#{}", typed.text().trim().trim_start_matches('#')).to_uppercase();
            if hex.len() == 7 && parse(Some(&hex)).is_some() {
                pick(&hex);
            } else {
                // The words are left as typed to be corrected.
                typed.widget().select_all(&typed.input);
            }
            true
        });
        let inside = column(0.0, [wrap(Size::default(), dabs).max_width(ACROSS), line]);
        let el = paper(8.0, edges(10.0, 8.0, 10.0, 10.0), inside).id("Colours");
        Self {
            el,
            #[cfg(test)]
            hex,
        }
    }
}

/// A piece of paper lying on the page, on which a press is not a press on the page.
pub fn paper(radius: f64, padding: Edges, inside: El) -> El {
    let el = card(Some(ink::PAPER.into()), Some(pen(ink::IRON, 2.0)), radius, padding, inside);
    el.ink(Some(ink::IRON)).cursor(Some(Cursor::Arrow)).on(|_, event| matches!(event, Event::Down { button: Button::Left, .. }))
}

/// One colour, cut by hand.
fn dab(hex: &str, pick: Rc<dyn Fn(&str)>) -> El {
    let color = parse(Some(hex)).expect("only the page's own, which were read");
    let shape = hand::cut(PaperShape::Cut, ROOM - 8.0, ROOM - 8.0, hex);
    let (picked, said) = (hex.to_owned(), hex.to_owned());
    drawing(Size::new(ROOM, ROOM), move |el, canvas| {
        let is_lit = el.is_hovered() || el.is_focused();
        let edge = if is_lit { pen(ink::ORANGE, 3.0) } else { pen(ink::IRON, 1.6) };
        canvas.with_transform(Matrix::shift(4.0, 4.0), |canvas| {
            canvas.fill(&shape, color);
            canvas.stroke(&shape, &edge);
        });
    })
    .name(hex)
    .role(Role::Button)
    .tip(move || tip(&said))
    .on_click(move || pick(&picked))
    .on(|el, event| {
        if matches!(event, Event::Enter | Event::Leave | Event::Focused | Event::Blurred) {
            el.invalidate_paint();
        }
        false
    })
}
