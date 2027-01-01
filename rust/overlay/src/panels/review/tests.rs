use fuse_contracts::{FlawSeverity, PaletteColor, PixelRect};

use super::*;
use crate::panels::controls::said;

type Seen<T> = Rc<RefCell<Vec<T>>>;

struct Desk {
    review: Rc<ReviewPanel>,
    host: Rc<Host>,
    fixed: Seen<Vec<String>>,
    boxes: Seen<Vec<usize>>,
    sent: Seen<String>,
}

fn flaw(title: &str, why: &str) -> DesignFlaw {
    DesignFlaw {
        title: title.into(),
        fix: "Fix it".into(),
        severity: FlawSeverity::Major,
        bounds: PixelRect { x: 1, y: 2, width: 30, height: 40 },
        why: why.into(),
        principle: String::new(),
        arrangement_ids: vec![],
    }
}
fn idea(title: &str) -> LayoutIdea {
    let preview_svg = r##"<svg viewBox="0 0 160 90"><rect width="80" height="90" fill="#223344"/></svg>"##.into();
    LayoutIdea { title: title.into(), why: format!("Why {title}"), preview_svg }
}
fn palette(name: &str) -> Palette {
    let color = |hex: &str| PaletteColor { hex: hex.into(), role: "Text".into() };
    Palette { name: name.into(), colors: vec![color("#1F3A5F"), color("#F2C94C")], why: "Calm".into() }
}
fn three() -> DesignReview {
    DesignReview { flaws: vec![flaw("One", ""), flaw("Two", "It is hard to read."), flaw("Three", "")], ..Default::default() }
}

fn open(review: DesignReview) -> Desk {
    stop_the_clock();
    let (fixed, boxes, sent) = (Seen::default(), Seen::default(), Seen::default());
    let (to_fixed, to_boxes, to_sent) = (fixed.clone(), boxes.clone(), sent.clone());
    let asks = Asks {
        fix: Box::new(move |f: Vec<DesignFlaw>| to_fixed.borrow_mut().push(f.into_iter().map(|f| f.title).collect())),
        use_layout: Box::new(|_| {}),
        copy: Rc::new(|_| "Copied".into()),
        flaws_shown: Box::new(move |s: Vec<ShownFlaw>| to_boxes.borrow_mut().push(s.iter().map(|s| s.number).collect())),
        look: Box::new(|view| (view == FreshView::Gray).then(|| "No picture.".into())),
        rebuild: Some(Rc::new(|| {})),
        objected: Some(Rc::new(move |text| to_sent.borrow_mut().push(text))),
    };
    let review = ReviewPanel::new(review, asks, Rc::new(|| {}));
    let host = Host::off_screen(layers([review.panel.el.clone().place(Place::Start, Place::Start)]), Size::new(560.0, 900.0), 1.0);
    host.lay_out();
    Desk { review, host, fixed, boxes, sent }
}
impl Desk {
    fn find(&self, id: &str) -> El {
        self.host.lay_out();
        self.review.panel.el.find(id).unwrap_or_else(|| panic!("no {id}"))
    }
    fn shows(&self, id: &str) -> bool {
        self.host.lay_out();
        self.review.panel.el.find(id).is_some_and(|e| e.is_shown())
    }
    fn press(&self, id: &str) {
        self.find(id).press();
        self.settle();
    }
    fn settle(&self) {
        advance(Duration::from_millis(1));
        self.host.lay_out();
    }
    fn boxes(&self) -> Vec<usize> {
        self.boxes.borrow().last().unwrap().clone()
    }
    fn fix(&self) -> String {
        self.review.fix.text()
    }
    fn say(&self, text: &str) {
        self.review.objections.field.set_text(text);
        self.press("ObjectionSend");
    }
    fn move_to(&self, el: &El) {
        let middle = el.to_window().bounds(Rect::at(Point::default(), el.size())).center();
        self.host.pointer_moved(middle, Mods::default());
    }
}
use std::time::Duration;

#[test]
fn an_objection_keeps_a_flaw_out_of_fix_and_asks_about_one_it_still_wants_changed() {
    let desk = open(three());
    let talk = &desk.review.objections;
    assert_eq!((desk.fix(), desk.boxes()), ("Fix 3 issues".into(), vec![1, 2, 3]));
    desk.say("  Two is on purpose  ");
    assert_eq!(*desk.sent.borrow(), ["Two is on purpose"]);
    assert!(talk.is_waiting() && talk.field.text().is_empty());
    assert_eq!(talk.said(), ["me: Two is on purpose", "fuse: Analyzing…"]);
    // Nothing is sent for an empty box.
    desk.press("ObjectionSend");
    assert_eq!(desk.sent.borrow().len(), 1);

    desk.review.answer(&ObjectionReply { text: "Fine, two stays.".into(), kept: vec![2, 9, -1], confirm: None });
    assert_eq!(talk.said(), ["me: Two is on purpose", "fuse: Fine, two stays."]);
    let kept = || desk.review.rows().map(|r| r.is_kept()).collect::<Vec<_>>();
    assert_eq!(kept(), [false, true, false]);
    assert_eq!(&*desk.find("Flaw2").get_status(), "Kept");
    assert!(desk.shows("Flaw2Kept") && !desk.shows("Flaw2Include"));
    assert_eq!((desk.fix(), desk.boxes()), ("Fix 2 issues".into(), vec![1, 3]));

    // Sent with Enter, about the third: Fuse asks, and Keep keeps it, here, without telling anyone.
    talk.field.set_text("Keep 3");
    desk.host.set_focus(Some(&talk.field.input));
    desk.host.key_down(Key::ENTER, Mods::default(), false);
    desk.review.answer(&ObjectionReply { text: "It is hard to read. Keep it?".into(), kept: vec![], confirm: Some(3) });
    assert_eq!(kept(), [false, true, false]);
    desk.press("ObjectionKeep3");
    assert_eq!((kept(), desk.sent.borrow().len()), (vec![false, true, true], 2));
    assert_eq!(talk.said().last().unwrap(), "fuse: Kept flaw 3.");
    assert!(desk.review.panel.el.find("ObjectionKeep3").is_none());
    assert_eq!(desk.fix(), "Fix this issue");
    desk.press("Fix");
    assert_eq!(*desk.fixed.borrow(), [["One"]]);
}

#[test]
fn the_thinking_line_is_there_once_and_only_while_an_answer_may_come() {
    let desk = open(three());
    let talk = &desk.review.objections;
    desk.say("One");
    desk.review.fail("No internet.");
    assert!(!talk.is_waiting() && talk.said() == ["me: One"]);
    assert!(desk.review.panel.el.descendants().iter().any(|e| e.is_shown() && said(e).as_deref() == Some("No internet.")));
    // A second message cancels the first: the line goes as the first ends and is back for the second, below both.
    desk.say("Two");
    desk.say("Three");
    desk.review.working(false);
    desk.review.working(true);
    assert_eq!(talk.said(), ["me: One", "me: Two", "me: Three", "fuse: Analyzing…"]);
    desk.review.answer(&ObjectionReply { text: "Yes.".into(), ..Default::default() });
    // Once answered, later work does not bring it back.
    desk.review.working(true);
    assert!(!talk.is_waiting());
}

#[test]
fn news_adds_to_the_paper_and_leaves_what_is_there() {
    let desk = open(DesignReview { flaws: vec![flaw("One", "")], ..Default::default() });
    let first = desk.find("Flaw1");
    assert!(!desk.shows("TabColors"));
    desk.find("Flaw1Include").press();
    assert_eq!((desk.shows("Fix"), desk.boxes()), (false, vec![]));
    let mut more = three();
    more.flaws[0].why = "Now explained.".into();
    more.palettes = vec![palette("A")];
    more.ideas = vec![idea("X"), idea("Y")];
    desk.review.update(more.clone());
    assert!(desk.find("Flaw1") == first);
    assert!(desk.review.fix.is_paused() && desk.fix() == "Fix 2 issues" && desk.boxes() == [2, 3]);
    let texts = |id: &str| desk.find(id).descendants().iter().filter(|e| e.is_shown()).filter_map(said).collect::<Vec<_>>();
    desk.move_to(&desk.find("Flaw1"));
    assert_eq!(desk.boxes(), [1]);
    assert!(texts("Flaw1").contains(&"Now explained.".into()));

    // Tabs move with the arrows, and layouts keep the chosen one.
    desk.find("TabFlaws").focus();
    desk.host.key_down(Key::LEFT, Mods::default(), false);
    assert!(desk.find("TabLayouts").is_focused() && desk.boxes().is_empty());
    desk.press("Layout2");
    let height = desk.review.panel.el.size().h;
    more.ideas = vec![idea("X"), idea("Y"), idea("Z"), idea("W")];
    desk.review.update(more.clone());
    desk.settle();
    assert_eq!(desk.review.chosen.borrow().as_ref().unwrap().idea().title, "Y");
    assert!(!desk.review.use_layout.is_paused());
    // A second row of cards is scrolled to; nothing below moves.
    assert!((desk.review.panel.el.size().h - height).abs() < 0.5, "{} {height}", desk.review.panel.el.size().h);
    // Gone, the one in its place is chosen, and Use waits a moment.
    more.ideas.remove(1);
    desk.review.update(more.clone());
    assert_eq!(desk.review.chosen.borrow().as_ref().unwrap().idea().title, "Z");
    assert!(desk.review.use_layout.is_paused());
    more.ideas.clear();
    desk.review.update(more);
    assert!(!desk.shows("TabLayouts") && desk.shows("Flaw1"));
}

#[test]
fn a_tap_pins_one_flaw_and_a_look_that_fails_goes_back_to_normal() {
    let desk = open(three());
    let tap = |id: &str| {
        let el = desk.find(id);
        let at = el.to_window().apply(pt(60.0, 20.0));
        desk.host.pointer_down(at, Button::Left, 1, Mods::default());
        desk.host.pointer_up(at, Button::Left, Mods::default());
        desk.host.pointer_left();
        desk.host.lay_out();
    };
    tap("Flaw2");
    assert_eq!(desk.boxes(), [2]);
    tap("Flaw3");
    assert_eq!(desk.boxes(), [3]);
    tap("Flaw3");
    assert_eq!(desk.boxes(), [1, 2, 3]);
    desk.press("FreshEyes");
    assert_eq!(desk.review.eyes.view(), FreshView::Normal);
    assert_eq!(desk.boxes(), [1, 2, 3]);
    desk.review.eyes.set_view(FreshView::Mirrored);
    assert!(desk.boxes().is_empty());
}

#[test]
fn a_swatch_copied_twice_says_so_each_time_and_only_that_swatch() {
    // The same colour in two palettes, and nothing to fix: it starts with the colours.
    let desk = open(DesignReview { palettes: vec![palette("One"), palette("Two")], ..Default::default() });
    let swatch = |strip: &str| PaperButton::of(&desk.find(strip).find("Color1").unwrap()).unwrap();
    let (one, two) = (swatch("Palette1"), swatch("Palette2"));
    two.el.press();
    assert_eq!((one.text().as_str(), two.text().as_str()), ("#1F3A5F", "Copied"));
    advance(Duration::from_millis(800));
    two.el.press();
    advance(Duration::from_millis(900));
    assert_eq!(two.text(), "Copied");
    advance(Duration::from_millis(800));
    assert_eq!(two.text(), "#1F3A5F");
    assert!(two.el.get_help().starts_with("Text. White text 1"), "{}", two.el.get_help());
}

#[test]
fn the_tabs_start_beside_tia_on_an_island_four_hundred_and_fifty_wide() {
    let desk = open(three());
    let panel = &desk.review.panel.el;
    assert_eq!(panel.size().w, 450.0);
    // The line for objections fits its box: nothing to scroll, so no bar.
    let line = &desk.review.objections.field;
    assert!(line.input.size().h + 13.0 <= line.el.size().h - 3.0, "{:?} in {:?}", line.input.size(), line.el.size());
    let x = desk.find("TabFlaws").to(panel).unwrap().apply(Point::default()).x;
    assert!((50.0..=60.0).contains(&x), "{x}");
}
