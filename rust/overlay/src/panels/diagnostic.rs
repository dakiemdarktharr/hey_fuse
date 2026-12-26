//! One check in the diagnostics panel: a dot and a plain line. A problem gets an orange dot and bold words. A line that can do something
//! is a button with no chrome, underlined while pointed at; the others are only text.

use fuse_contracts::DiagnosticRow;
use fuse_ui::*;

use super::controls::{bold, change, spec};
use super::view::Act;
use crate::drawing::ink;

struct Dot {
    is_problem: bool,
}

/// Without `act` the line only informs: it then takes no clicks and no keyboard.
pub fn diagnostic_line(row: &DiagnosticRow, act: Option<Act>) -> El {
    let font = if row.is_problem { bold(13.0) } else { ink::body(13.0) };
    let words = text(TextSpec { line_height: Some(19.0), ..spec(&row.text, font, true) }).margin(edges(20.0, 0.0, 0.0, 0.0));
    let line = El::new(Dot { is_problem: row.is_problem }).with([words.clone()]);
    let Some(act) = act else { return line.hit(HitTest::Nothing) };
    let all = 0..row.text.encode_utf16().count() as u32;
    line.role(Role::Button).name(&row.text).on_click(move || act()).on(move |el, event| {
        if matches!(event, Event::Enter | Event::Leave | Event::Focused | Event::Blurred) {
            let is_hot = el.is_hovered() || el.is_focused();
            let under = Run { range: all.clone(), underline: true, ..Default::default() };
            change(&words, |spec| spec.runs = if is_hot { vec![under] } else { vec![] });
        }
        false
    })
}

impl Widget for Dot {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        // In the middle of the first line.
        let center = pt(6.0, 9.5);
        if self.is_problem {
            canvas.fill_ellipse(center, 5.0, 5.0, ink::ORANGE);
            canvas.stroke_ellipse(center, 5.0, 5.0, &pen(ink::IRON, 1.4));
        } else {
            canvas.fill_ellipse(center, 3.0, 3.0, ink::MUTED);
        }
        if el.shows_focus() {
            let Size { w, h } = el.size();
            canvas.stroke_rounded(rect(-4.0, -3.0, w + 8.0, h + 6.0), 6.0, &pen(ink::ORANGE, 2.0));
        }
    }
}
