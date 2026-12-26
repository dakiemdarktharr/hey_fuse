//! An eye. Each press shows the work another way, and names the way while it is not the normal one.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fuse_ui::*;

use super::controls::{bold, line, tip};
use super::words;
use crate::drawing::fresh_eyes::FreshView;
use crate::drawing::hand::{self, PaperShape};
use crate::drawing::{ink, svg_path};

type Changed = Rc<dyn Fn(FreshView)>;

struct Eye {
    view: Cell<FreshView>,
    label: RefCell<Option<TextLayout>>,
    changed: RefCell<Option<Changed>>,
}

#[derive(Clone)]
pub struct EyesButton {
    pub el: El,
}

fn name_of(view: FreshView) -> &'static str {
    words::get(&format!("View{view:?}"))
}

impl EyesButton {
    pub fn new() -> Self {
        let eye = Eye { view: Cell::default(), label: RefCell::default(), changed: RefCell::default() };
        let el = El::new(eye).role(Role::Button).name(words::get("FreshEyes")).tip(|| tip(words::get("FreshEyes"))).down(Place::Center);
        el.set_status(name_of(FreshView::Normal));
        let me = el.weak();
        let el = el.on_click(move || {
            if let Some(me) = me.get().map(|el| Self { el }) {
                me.set_view(me.view().next());
            }
        });
        Self { el }
    }
    fn eye(&self) -> &Eye {
        self.el.widget().expect("only made with one")
    }
    pub fn on_change(&self, changed: impl Fn(FreshView) + 'static) {
        *self.eye().changed.borrow_mut() = Some(Rc::new(changed));
    }
    pub fn view(&self) -> FreshView {
        self.eye().view.get()
    }
    /// Tells whoever listens, as a press does.
    pub fn set_view(&self, view: FreshView) {
        let eye = self.eye();
        if eye.view.replace(view) == view {
            return;
        }
        *eye.label.borrow_mut() = (view != FreshView::Normal).then(|| line(name_of(view), bold(12.0)));
        self.el.set_status(name_of(view));
        self.el.invalidate_layout();
        let changed = eye.changed.borrow().clone();
        if let Some(changed) = changed {
            changed(view);
        }
    }
}

impl Widget for Eye {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, _: Size) -> Size {
        Size::new(30.0 + self.label.borrow().as_ref().map_or(0.0, |l| l.size().w + 6.0), 30.0)
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let Size { w, h } = el.size();
        let is_normal = self.view.get() == FreshView::Normal;
        let color = if is_normal { el.ink_here() } else { ink::IRON };
        if !is_normal || el.is_hovered() {
            let pill = hand::cut(PaperShape::Pill, w, h, "eyes", None);
            if !is_normal {
                canvas.fill(&pill, ink::ORANGE);
            }
            canvas.stroke(&pill, &pen(color, 1.6));
        }
        let shape = svg_path::parse("M2,12C5,6.5 19,6.5 22,12C19,17.5 5,17.5 2,12ZM12,9A3,3 0 1 1 12,15A3,3 0 1 1 12,9");
        canvas.with_transform(Matrix::shift(4.0, 3.0), |canvas| canvas.stroke(&shape.expect("written here"), &pen(color, 2.0)));
        if let Some(label) = &*self.label.borrow() {
            canvas.text(pt(30.0, (h - label.size().h) / 2.0), label, ink::IRON);
        }
        if el.is_focused() {
            canvas.stroke_rounded(rect(-3.0, -3.0, w + 6.0, h + 6.0), 9.0, &pen(ink::ORANGE, 2.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_press_is_the_next_way_and_only_other_ways_are_named() {
        let button = EyesButton::new();
        let host = Host::off_screen(layers([button.el.clone().place(Place::Start, Place::Start)]), Size::new(200.0, 60.0), 1.0);
        host.lay_out();
        assert_eq!(button.el.size(), Size::new(30.0, 30.0));
        let seen: Rc<RefCell<Vec<_>>> = Rc::default();
        let to = seen.clone();
        button.on_change(move |view| to.borrow_mut().push(view));
        for _ in 0..5 {
            button.el.press();
            host.lay_out();
            assert_eq!(button.el.size().w > 30.0, button.view() != FreshView::Normal);
            assert_eq!(&*button.el.get_status(), name_of(button.view()));
        }
        assert_eq!(*seen.borrow(), [FreshView::Gray, FreshView::Blurred, FreshView::Small, FreshView::Mirrored, FreshView::Normal]);
    }
}
