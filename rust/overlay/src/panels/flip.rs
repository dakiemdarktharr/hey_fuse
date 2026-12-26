//! The area after the change, in the same place as before it, so the eye sees only what moved. Held down with the pointer or Space, it
//! shows the area before; let go, after again.

use std::cell::Cell;

use fuse_ui::*;

use super::controls::{bold, line, set_slip};
use super::words;
use crate::drawing::hand::SlipKind;
use crate::drawing::ink;

const MOST: Size = Size::new(440.0, 300.0);

struct Flip {
    before: Image,
    after: Image,
    size: Size,
    is_before: Cell<bool>,
}

#[derive(Clone)]
pub struct FlipPicture {
    pub el: El,
}

impl FlipPicture {
    pub fn new(before: Image, after: Image) -> Self {
        // Both drawn in the same box, so a crop of another size cannot shift what is compared.
        let (w, h) = (after.width() as f64, after.height() as f64);
        let scale = (MOST.w / w).min(MOST.h / h).min(1.0);
        let flip = Flip { before, after, size: Size::new(w * scale, h * scale), is_before: Cell::default() };
        let el = El::new(flip).role(Role::Image).name(words::get("CompareHint"));
        set_slip(&el, SlipKind::Tilt);
        Self { el: el.focusable(true).click_focus(false).cursor(Some(Cursor::Hand)).across(Place::Start) }
    }
    #[cfg(test)]
    pub fn of(el: &El) -> Option<Self> {
        el.widget::<Flip>().map(|_| Self { el: el.clone() })
    }
    #[cfg(test)]
    fn flip(&self) -> &Flip {
        self.el.widget().expect("only made with one")
    }
    #[cfg(test)]
    pub fn size(&self) -> Size {
        self.flip().size
    }
    #[cfg(test)]
    pub fn is_showing_before(&self) -> bool {
        self.flip().is_before.get()
    }
}

impl Flip {
    fn show(&self, el: &El, is_before: bool) {
        if self.is_before.replace(is_before) != is_before {
            el.set_status(words::get(if is_before { "Before" } else { "After" }));
            el.invalidate_paint();
        }
    }
}

impl Widget for Flip {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, _: Size) -> Size {
        self.size
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let is_before = self.is_before.get();
        let all = Rect::at(Point::default(), self.size);
        canvas.fill_rect(all.shift(pt(3.0, 4.0)), ink::IRON);
        canvas.image(if is_before { &self.before } else { &self.after }, all, None, 1.0);
        canvas.stroke_rect(all, &pen(ink::IRON, 2.0));
        // Which one is showing, pinned in the corner like a note.
        let tag = line(words::get(if is_before { "Before" } else { "After" }), bold(12.0));
        let note = rect(8.0, 8.0, tag.size().w + 18.0, tag.size().h + 8.0);
        canvas.fill_rect(note.shift(pt(2.0, 2.0)), ink::IRON);
        canvas.fill_rect(note, if is_before { ink::PAPER } else { ink::ORANGE });
        canvas.stroke_rect(note, &pen(ink::IRON, 1.2));
        canvas.text(pt(note.x + 9.0, note.y + 4.0), &tag, ink::IRON);
        if el.is_focused() {
            canvas.stroke_rect(all.grow(4.0), &pen(ink::ORANGE, 2.5));
        }
    }
    fn event(&self, el: &El, event: &Event) -> bool {
        match event {
            Event::Down { button: Button::Left, .. } => {
                el.capture();
                self.show(el, true);
            }
            Event::Up { button: Button::Left, .. } => {
                el.release_capture();
                self.show(el, false);
                return false;
            }
            // Also when Windows takes the pointer away in the middle of a press.
            Event::CaptureLost | Event::Blurred => {
                self.show(el, false);
                return false;
            }
            Event::KeyDown { key: Key::SPACE, .. } => self.show(el, true),
            Event::KeyUp { key: Key::SPACE, .. } => self.show(el, false),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_it_shows_how_it_was_and_let_go_how_it_is() {
        let one = |side: u32| Image::new(side, side / 2, vec![255; (side * side * 2) as usize]);
        let flip = FlipPicture::new(one(100), one(880));
        assert_eq!(flip.size(), Size::new(440.0, 220.0));
        let host = Host::off_screen(layers([flip.el.clone()]), Size::new(500.0, 300.0), 1.0);
        host.lay_out();
        let at = pt(50.0, 150.0);
        host.pointer_down(at, Button::Left, 1, Mods::default());
        assert!(flip.is_showing_before());
        host.pointer_up(pt(490.0, 290.0), Button::Left, Mods::default());
        assert!(!flip.is_showing_before());
        flip.el.focus();
        host.key_down(Key::SPACE, Mods::default(), false);
        assert!(flip.is_showing_before() && &*flip.el.get_status() == words::get("Before"));
        host.key_up(Key::SPACE, Mods::default());
        assert!(!flip.is_showing_before());
        host.key_down(Key::SPACE, Mods::default(), false);
        host.set_focus(None);
        assert!(!flip.is_showing_before());
    }
}
