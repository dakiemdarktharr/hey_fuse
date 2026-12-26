//! The top of Fuse's own paper windows, instead of the bar Windows draws: a small black island hanging from the edge, as on the screen,
//! with Tia and the window's name in it, and two hand-cut marks to put the window away. The whole strip drags the window.

use std::rc::Rc;

use fuse_contracts::{Outcome, PixelRect};
use fuse_ui::*;

use crate::drawing::{ink, tia};
use crate::panels::controls::{Look, PaperButton, bold, line};
use crate::panels::view::Act;
use crate::panels::words;
use crate::placement::{MonitorArea, monitor_at};
use crate::stage::Stage;

pub const HEIGHT: f64 = 46.0;

const START: f64 = 26.0;
const EAR: f64 = 9.0;
const ROUND: f64 = 15.0;
const DEEP: f64 = 36.0;
const TIA: f64 = 27.0;

pub fn title_bar(title: &str, minimize: Act, close: Act) -> El {
    let minimize = PaperButton::new(Look::Minimize, words::get("Minimize"), move || minimize()).id("Minimize").margin(0.0, 0.0, 8.0, 0.0);
    let close = PaperButton::new(Look::Close, words::get("Close"), move || close()).id("Close");
    let marks = row(0.0, [minimize.el, close.el]).place(Place::End, Place::Start).margin(edges(0.0, 9.0, 12.0, 0.0));
    layers([tab(title), marks]).height(HEIGHT)
}

fn tab(title: &str) -> El {
    let words = line(title, bold(13.0));
    let (left, after_tia) = (START, START + 12.0 + TIA + 7.0);
    let right = after_tia + words.size().w + 18.0;
    let shape = Path::build(|p| {
        p.move_to(pt(left - EAR, 0.0));
        p.quad_to(pt(left, 0.0), pt(left, EAR));
        p.line_to(pt(left, DEEP - ROUND));
        p.quad_to(pt(left, DEEP), pt(left + ROUND, DEEP));
        // The lower edge bows a little, as everything cut by hand here does.
        p.quad_to(pt((left + right) / 2.0, DEEP + 1.6), pt(right - ROUND, DEEP - 0.6));
        p.quad_to(pt(right, DEEP - 0.6), pt(right, DEEP - ROUND));
        p.line_to(pt(right, EAR));
        p.quad_to(pt(right, 0.0), pt(right + EAR, 0.0));
        p.close();
    });
    drawing(Size::new(right + EAR, HEIGHT), move |_, canvas| {
        canvas.fill(&shape, ink::IRON);
        tia::draw_idle(canvas, pt(left + 12.0, 4.0), TIA);
        canvas.text(pt(after_tia, (DEEP - words.size().h) / 2.0), &words, ink::PAPER);
    })
    .name(title)
    .hit(HitTest::Nothing)
    .place(Place::Start, Place::Start)
}

/// A paper window around this content: as large as it needs to be, in the middle of the screen the mouse is on, and shown.
pub fn dressed(stage: &dyn Stage, title: &str, content: El) -> Outcome<Rc<Ordinary>> {
    let monitors = stage.monitors();
    let on = stage.cursor().map_or_else(|| crate::placement::primary(&monitors), |at| monitor_at(&monitors, at));
    let window = in_frame(title, content, Ordinary::on_screen).map_err(crate::windows::no_window)?;
    settle(&window, &on);
    window.show();
    window.bring_forward();
    Ok(window)
}

/// The same without a real window.
#[cfg(test)]
pub fn dressed_off_screen(title: &str, content: El, scale: f64) -> Rc<Ordinary> {
    let window = in_frame(title, content, |root, frame| Ok::<_, ()>(Ordinary::off_screen(root, frame, scale))).unwrap();
    window.keep_to_content();
    window
}

fn in_frame<E>(title: &str, content: El, make: impl FnOnce(El, Frame) -> Result<Rc<Ordinary>, E>) -> Result<Rc<Ordinary>, E> {
    let window: Rc<std::cell::OnceCell<std::rc::Weak<Ordinary>>> = Rc::default();
    let with = |act: fn(&Ordinary)| -> Act {
        let window = window.clone();
        Rc::new(move || {
            if let Some(window) = window.get().and_then(std::rc::Weak::upgrade) {
                act(&window);
            }
        })
    };
    let bar = title_bar(title, with(Ordinary::minimize), with(Ordinary::close));
    let all = column(0.0, [bar, padded(edges(26.0, 16.0, 30.0, 26.0), content)]);
    let root = card(Some(ink::PAPER.into()), None, 0.0, Edges::default(), all).ink(Some(ink::IRON));
    let made = make(root, Frame { title: title.into(), caption: HEIGHT, ..Default::default() })?;
    let _ = window.set(Rc::downgrade(&made));
    Ok(made)
}

fn settle(window: &Rc<Ordinary>, on: &MonitorArea) {
    window.place(PixelRect::new(on.work.x, on.work.y, 1, 1), on.scale);
    window.keep_to_content();
    let size = window.bounds().unwrap_or_default();
    let (x, y) = (on.work.x + (on.work.width - size.width) / 2, on.work.y + (on.work.height - size.height) / 2);
    window.place(PixelRect::new(x, y.max(on.work.y), size.width, size.height), on.scale);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::offscreen::color_at;

    #[test]
    fn the_name_hangs_from_the_top_beside_tia_and_the_marks_put_the_window_away() {
        stop_the_clock();
        let window = dressed_off_screen("Settings", block(), 1.0);
        let size = window.host().size();
        assert_eq!(size, Size::new(26.0 + 300.0 + 30.0, HEIGHT + 16.0 + 100.0 + 26.0));
        let picture = window.host().snapshot().unwrap().to_image();
        let dark = |x, y| color_at(&picture, x, y) == [0, 0, 0];
        let paper = |x, y| color_at(&picture, x, y) == [0xF4, 0xF0, 0xE6];
        assert!(dark(30, 20) && paper(10, 20) && paper(30, 42) && paper(250, 20));

        window.host().root().find("Minimize").unwrap().press();
        assert!(window.is_minimized() && window.is_open());
        window.host().root().find("Close").unwrap().press();
        assert!(!window.is_open());
    }

    fn block() -> El {
        drawing(Size::new(300.0, 100.0), |_, _| {})
    }
}
