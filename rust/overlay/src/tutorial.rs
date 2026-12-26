//! The first-launch practice: a sample poster large enough to circle, the step to do now above it, and a way out. The poster is someone
//! else's design with a weak footer, so the practice review has something real to find.

use std::cell::Cell;

use fuse_contracts::{SummonKey, TutorialStep};
use fuse_ui::*;

use crate::drawing::ink;
use crate::panels::controls::{Look, PaperButton, bold, set_plain, spec};
use crate::panels::words;

pub const POSTER: Size = Size::new(420.0, 560.0);
/// The footer, in units of the poster: what the practice asks to circle.
pub const FOOTER: Rect = rect(36.0, 486.0, 348.0, 40.0);

const EDGE: f64 = 2.5;

pub struct TutorialCard {
    pub el: El,
    step: El,
    notice: El,
    skip: PaperButton,
    finish: PaperButton,
    pub poster: El,
    now: Cell<TutorialStep>,
}

impl TutorialCard {
    /// `skip`: the user left before the end. `finish`: the user closed the last step.
    pub fn new(skip: impl Fn() + 'static, finish: impl Fn() + 'static) -> Self {
        let step = text(spec("", bold(16.0), true)).id("TutorialStep").role(Role::Status).down(Place::Center);
        let step = step.margin(edges(0.0, 0.0, 12.0, 0.0));
        let skip = PaperButton::new(Look::Quiet, "", skip).id("TutorialSkip").down(Place::Center);
        // At the end there is nothing left to skip: one button closes the practice.
        let finish = PaperButton::new(Look::Main, "", finish).id("TutorialFinish").down(Place::Center);
        finish.el.show(false);
        let leave = layers([skip.el.clone(), finish.el.clone()]).slot((1, 0));
        let top = grid(&[Track::Share(1.0), Track::Auto], &[Track::Auto], [step.clone(), leave]).width(POSTER.w);
        // A quiet line at the end, where a first-time user surely reads it.
        let notice = text(spec("", ink::body(12.0), true)).id("UsageNotice").ink(Some(ink::MUTED)).width(POSTER.w);
        let notice = notice.margin(edges(0.0, -4.0, 0.0, 12.0));
        notice.show(false);
        let poster = drawing(POSTER, draw_poster).role(Role::Image).across(Place::Start);
        let inside = column(0.0, [top.margin(edges(0.0, 0.0, 0.0, 12.0)), notice.clone(), poster.clone()]);
        let paper = drawing(Size::default(), |el, canvas| draw_card(canvas, el.size()));
        let room = edges(18.0 + EDGE, 12.0 + EDGE, 18.0 + EDGE, 18.0 + EDGE);
        let el = layers([paper, padded(room, inside)])
            .ink(Some(ink::IRON))
            // Clicks here are the practice's, not the app's underneath.
            .on(|_, event| matches!(event, Event::Down { button: Button::Left, .. }));
        Self { el, step, notice, skip, finish, poster, now: Cell::new(TutorialStep::HoldKeys) }
    }

    /// Measures the card, with the poster drawn smaller if it would be higher than this. The words keep their size.
    pub fn fit(&self, height: f64) -> Size {
        let at = |scale: f64| {
            self.poster.set_width(Some(POSTER.w * scale));
            self.poster.set_height(Some(POSTER.h * scale));
            self.el.measure(Size::INFINITE)
        };
        let size = at(1.0);
        let over = size.h - height;
        if over <= 0.0 { size } else { at((1.0 - over / POSTER.h).max(0.4)) }
    }

    #[cfg(test)]
    pub fn step(&self) -> TutorialStep {
        self.now.get()
    }

    /// `summon_key`: the single key the user chose, said beside Ctrl+Win+Alt. `shares_usage`: anonymous usage stats are on; the last step
    /// says so, and where to turn them off.
    pub fn show(&self, step: TutorialStep, summon_key: SummonKey, shares_usage: bool) {
        self.now.set(step);
        for (button, name) in [(&self.skip, "TutorialSkip"), (&self.finish, "TutorialFinish")] {
            button.set_text(words::get(name));
            button.el.set_name(words::get(name));
        }
        set_plain(&self.notice, words::get("UsageNotice"));
        self.poster.set_name(words::get("TutorialPoster"));
        let said = match (step, summon_key) {
            (TutorialStep::HoldKeys, SummonKey::None) => words::get("TutorialHoldKeys").to_owned(),
            (TutorialStep::HoldKeys, key) => words::fill("TutorialHoldKeysOr", &[&words::get(&format!("SummonKey_{key:?}"))]),
            _ => words::get(&format!("Tutorial{step:?}")).to_owned(),
        };
        set_plain(&self.step, &said);
        let is_done = step == TutorialStep::Done;
        self.skip.el.show(!is_done);
        self.finish.el.show(is_done);
        self.notice.show(is_done && shares_usage);
        self.poster.set_tag((step == TutorialStep::Circle) as u32);
        self.poster.invalidate_paint();
    }

    #[cfg(test)]
    /// While circling is the step, a dashed ring shows where.
    pub fn shows_target(&self) -> bool {
        self.poster.get_tag() == 1
    }
}

/// Paper with an iron edge, and no two corners the same.
fn draw_card(canvas: &mut Canvas, size: Size) {
    let h = EDGE / 2.0;
    let (left, top, right, bottom) = (h, h, size.w - h, size.h - h);
    let shape = Path::build(|b| {
        b.move_to(pt(left, top + 14.0));
        let mut corner = |from: Point, to: Point, r: f64| {
            b.line_to(from);
            b.arc_to(to, r, r, 0.0, false, true);
        };
        corner(pt(left, top + 14.0), pt(left + 14.0, top), 14.0);
        corner(pt(right - 8.0, top), pt(right, top + 8.0), 8.0);
        corner(pt(right, bottom - 16.0), pt(right - 16.0, bottom), 16.0);
        corner(pt(left + 10.0, bottom), pt(left, bottom - 10.0), 10.0);
        b.close();
    });
    canvas.fill(&shape, ink::PAPER);
    canvas.stroke(&shape, &pen(ink::IRON, EDGE));
}

/// A concert poster in its own units. Its footer is small and faint on purpose: that is the flaw the practice circles.
fn draw_poster(el: &El, canvas: &mut Canvas) {
    const NIGHT: Color = Color::rgb(0x12, 0x3A, 0x44);
    const HILLS: Color = Color::rgb(0x0B, 0x29, 0x31);
    const SUN: Color = Color::rgb(0xF2, 0xA6, 0x3B);
    const CREAM: Color = Color::rgb(0xF6, 0xEC, 0xD6);
    const FAINT: Color = Color::rgb(0x3E, 0x62, 0x6A);
    let scale = el.size().w / POSTER.w;
    canvas.with_transform(Matrix::scale(scale, scale), |canvas| {
        let page = Path::rounded(Rect::at(Point::default(), POSTER), 6.0);
        canvas.fill(&page, NIGHT);
        canvas.with_shape(&page, |canvas| {
            // A low sun behind hills.
            canvas.fill_ellipse(pt(270.0, 300.0), 120.0, 120.0, SUN);
            let hills = Path::build(|b| {
                b.move_to(pt(0.0, 330.0));
                b.cubic_to(pt(110.0, 270.0), pt(190.0, 380.0), pt(280.0, 340.0));
                b.cubic_to(pt(340.0, 312.0), pt(390.0, 330.0), pt(420.0, 318.0));
                b.line_to(pt(420.0, 560.0));
                b.line_to(pt(0.0, 560.0));
                b.close();
            });
            canvas.fill(&hills, HILLS);
        });
        let mut write = |said: &str, x: f64, y: f64, size: f64, weight: u16, color: Color, width: f64| {
            let layout = TextLayout::new(&TextSpec { max_width: width, ..spec(said, Font { weight, ..ink::body(size) }, true) });
            canvas.text(pt(x, y), &layout, color);
        };
        write("LIVE MUSIC", 34.0, 46.0, 22.0, 700, SUN, 360.0);
        write("Autumn", 34.0, 74.0, 68.0, 900, CREAM, 360.0);
        write("On the Hill", 36.0, 150.0, 40.0, 300, CREAM, 360.0);
        write("Saturday, September 26", 36.0, 420.0, 19.0, 600, CREAM, 360.0);
        // The flaw: small, faint, and hard to read on the dark ground.
        let footer = "Tickets at the door from 6:30 pm, Hillside Culture House, 4 Garden Street";
        write(footer, 38.0, 494.0, 11.0, 400, FAINT, 340.0);

        if el.get_tag() == 1 {
            let ring = rect(FOOTER.x - 10.0, FOOTER.y - 8.0, FOOTER.w + 20.0, FOOTER.h + 16.0);
            canvas.stroke_rounded(ring, 12.0, &pen(ink::PAPER, 3.5).flat().dashed(&[2.5, 2.0]));
            canvas.stroke_rounded(ring, 12.0, &pen(ink::ORANGE, 2.0).flat().dashed(&[4.0, 3.5]));
        }
    });
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::panels::controls::said;

    fn counted() -> (Rc<Cell<(u32, u32)>>, TutorialCard) {
        let count: Rc<Cell<(u32, u32)>> = Rc::default();
        let (skips, ends) = (count.clone(), count.clone());
        let add = |to: &Cell<(u32, u32)>, s, f| to.set((to.get().0 + s, to.get().1 + f));
        (count, TutorialCard::new(move || add(&skips, 1, 0), move || add(&ends, 0, 1)))
    }
    fn buttons(card: &TutorialCard) -> Vec<El> {
        card.el.descendants().into_iter().filter(|e| e.is_shown() && PaperButton::of(e).is_some()).collect()
    }
    fn step(card: &TutorialCard) -> String {
        said(&card.step).unwrap()
    }

    #[test]
    fn the_practice_shows_the_sample_poster_and_one_step_and_skip_leaves_it() {
        let (count, card) = counted();
        card.show(TutorialStep::HoldKeys, SummonKey::None, true);
        assert_eq!(step(&card), "Hold Ctrl+Win+Alt");
        // Large enough to circle.
        let size = card.fit(2000.0);
        assert!(size.w >= POSTER.w && size.h >= POSTER.h);
        assert_eq!(buttons(&card).iter().map(|b| b.get_id().to_string()).collect::<Vec<_>>(), ["TutorialSkip"]);
        card.show(TutorialStep::Circle, SummonKey::None, true);
        assert_eq!(step(&card), "Keep holding, and circle the footer text");
        assert!(card.shows_target());
        card.show(TutorialStep::ReadReview, SummonKey::None, true);
        assert_eq!(step(&card), "Read the review, and click a flaw to see why");
        assert!(!card.shows_target());
        buttons(&card)[0].press();
        assert_eq!(count.get(), (1, 0));
    }

    #[test]
    fn the_last_step_says_where_everything_else_is_and_closes_without_skipping() {
        let (count, card) = counted();
        card.show(TutorialStep::HoldKeys, SummonKey::CapsLock, true);
        assert_eq!(step(&card), "Hold Ctrl+Win+Alt (or Caps Lock)");
        card.show(TutorialStep::Done, SummonKey::CapsLock, true);
        assert_eq!(step(&card), "Type in the box to find everything else: settings, rebuild, diagnostics.");
        let shown = buttons(&card);
        assert_eq!(shown.len(), 1);
        assert_eq!(&*shown[0].get_id(), "TutorialFinish");
        shown[0].press();
        assert_eq!(count.get(), (0, 1));
    }

    #[test]
    fn a_first_time_user_reads_at_the_end_that_usage_stats_are_on_and_only_when_they_are() {
        let (_, card) = counted();
        for (now, shares, shown) in
            [(TutorialStep::ReadReview, true, false), (TutorialStep::Done, true, true), (TutorialStep::Done, false, false)]
        {
            card.show(now, SummonKey::None, shares);
            assert_eq!(card.notice.is_shown(), shown);
        }
        let notice = "Fuse sends anonymous usage stats to improve the Beta; turn them off in Settings.";
        assert_eq!(said(&card.notice).as_deref(), Some(notice));
    }

    #[test]
    fn on_a_low_screen_the_poster_gives_way_and_the_words_do_not() {
        let (_, card) = counted();
        card.show(TutorialStep::Circle, SummonKey::None, true);
        let full = card.fit(2000.0);
        let low = card.fit(500.0);
        assert!((low.h - 500.0).abs() < 1.0 && low.w == full.w, "{low:?} of {full:?}");
        assert!(card.poster.desired().h >= POSTER.h * 0.4);
        // Never so small that nothing can be circled, and it grows back.
        card.fit(50.0);
        assert!((card.poster.desired().h - POSTER.h * 0.4).abs() < 1e-6);
        assert_eq!(card.fit(2000.0), full);
    }
}
