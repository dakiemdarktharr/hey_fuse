//! The page editor's window on a pretend desktop, pressed and typed in as a user would.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use fuse_contracts::*;
use fuse_ui::*;

use crate::mockups::art::{MOTION_LENGTH, motion};
use crate::mockups::editor::{Editor, Press};
use crate::mockups::note_box::{BOX_WIDTH, NoteBox};
use crate::mockups::note_sheet;
use crate::mockups::pins::PIN;
use crate::mockups::samples::*;
use crate::mockups::window::{Asks, MockupWindow};
use crate::panels::controls::{PaperButton, said};
use crate::panels::cord::CordEnd;
use crate::panels::pasting::{Pasted, Pasting};
use crate::stage::offscreen::{Desktop, color_at, screen};
use crate::stage::{Layer, Stage, Surface};

const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const SHIFT: Mods = Mods { shift: true, ..NONE };

struct Desk {
    stage: Rc<Desktop>,
    revisions: Rc<RefCell<Vec<MockupRevision>>>,
    copied: Rc<RefCell<Vec<(Image, String)>>>,
    closed: Rc<RefCell<u32>>,
    clip: Rc<RefCell<Option<Pasted>>>,
    /// Another program holds the clipboard.
    is_busy: Rc<Cell<bool>>,
    folder: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        stop_the_clock();
        let folder = std::env::temp_dir().join(format!("fuse-mockup-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (revisions, copied, closed, clip, is_busy) = Default::default();
        Self { stage: Desktop::plain(), revisions, copied, closed, clip, is_busy, folder }
    }
    fn make(&self, mockup: Mockup, flaws: &[DesignFlaw]) -> Outcome<Rc<MockupWindow>> {
        let (revisions, copied, closed, clip) = (self.revisions.clone(), self.copied.clone(), self.closed.clone(), self.clip.clone());
        let is_busy = self.is_busy.clone();
        let asks = Asks {
            revise: Box::new(move |r| revisions.borrow_mut().push(r)),
            copy: Box::new(move |picture, brief| {
                if is_busy.get() {
                    return Err("busy".into());
                }
                copied.borrow_mut().push((picture.clone(), brief.into()));
                Ok(())
            }),
            copied: Box::new(|_, _| {}),
            close: Box::new(move || *closed.borrow_mut() += 1),
        };
        let pasting = Pasting::new(move || clip.borrow_mut().take(), self.folder.clone());
        MockupWindow::new(self.stage.clone(), mockup, pasting, self.folder.clone(), flaws, asks)
    }
    fn open(&self, mockup: Mockup, flaws: &[DesignFlaw]) -> Rc<MockupWindow> {
        let window = self.make(mockup, flaws).unwrap();
        window.show();
        self.host().lay_out();
        window
    }
    fn host(&self) -> Rc<Host> {
        self.stage.visible(Layer::Board).unwrap().host().clone()
    }
    fn key(&self, key: Key, mods: Mods) {
        self.host().key_down(key, mods, false);
        self.host().key_up(key, mods);
    }
    /// With the mouse, where it is seen.
    fn click(&self, el: &El) {
        self.host().lay_out();
        assert!(el.is_shown(), "{} is not there to be clicked", el.get_id());
        let at = el.to_window().bounds(Rect::at(Point::default(), el.size())).center();
        self.host().pointer_down(at, Button::Left, 1, NONE);
        self.host().pointer_up(at, Button::Left, NONE);
    }
    fn click_on(&self, window: &MockupWindow, id: &str) {
        self.click(&window.view.el.find(id).unwrap());
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

const fn at(x: i32, y: i32) -> PixelPoint {
    PixelPoint::new(x, y)
}
fn draw(window: &MockupWindow, ring: &[PixelPoint]) {
    window.view.edit(|e| e.press(ring[0], Press::Loop));
    ring[1..].iter().for_each(|p| window.view.edit(|e| e.drag(*p)));
    window.view.release();
}
fn element(window: &MockupWindow, id: &str) -> MockupElement {
    window.view.see(|e| e.find(id).cloned()).unwrap()
}
fn note(window: &MockupWindow) -> Rc<NoteBox> {
    window.view.note().unwrap()
}
fn texts(el: &El) -> Vec<String> {
    el.descendants().iter().filter(|e| e.is_shown()).filter_map(said).collect()
}
fn buttons(window: &MockupWindow) -> Vec<String> {
    let all = window.view.el.descendants();
    all.iter().filter(|e| e.is_shown() && PaperButton::of(e).is_some()).map(|e| e.get_id().to_string()).collect()
}

#[test]
fn the_page_fits_the_screen_and_only_copy_and_close_are_there() {
    let desk = Desk::new("fits");
    let window = desk.open(pricing(), &[]);
    let to_units = window.view.to_units();
    let page = to_units.bounds(rect(0.0, 0.0, 800.0, 500.0));
    assert!((1.0..=2.0).contains(&(page.w / 800.0)));
    assert!(page.x >= 0.0 && page.right() <= 1920.0 && page.bottom() <= 1200.0, "{page:?}");
    assert_eq!(window.view.to_image(to_units.apply(pt(144.5, 354.5))), at(144, 354));
    assert_eq!(buttons(&window), ["CopyForAi", "Close"]);
    window.view.edit(|e| e.select(Some("button")));
    assert!(buttons(&window).contains(&"Motion".into()));
    desk.click_on(&window, "Close");
    assert_eq!(*desk.closed.borrow(), 1);
    drop(window);
    assert!(desk.stage.visible(Layer::Board).is_none());
}

#[test]
fn the_mouse_moves_an_element_and_the_right_button_draws_a_loop_on_it() {
    let desk = Desk::new("mouse");
    let window = desk.open(pricing(), &[]);
    let (host, to_units) = (desk.host(), window.view.to_units());
    let on = |x: i32, y: i32| to_units.apply(pt(x as f64 + 0.5, y as f64 + 0.5));
    host.pointer_down(on(144, 354), Button::Left, 1, NONE);
    host.pointer_moved(on(160, 360), NONE);
    host.pointer_moved(on(174, 364), NONE);
    host.pointer_up(on(174, 364), Button::Left, NONE);
    assert_eq!(element(&window, "button").bounds, PixelRect::new(94, 340, 160, 48));
    desk.key(Key::RIGHT, SHIFT);
    assert_eq!(element(&window, "button").bounds.x, 104);
    desk.key(Key::char('Z'), CTRL);
    desk.key(Key::char('Z'), CTRL);
    assert_eq!(element(&window, "button").bounds.x, 64);
    host.pointer_down(on(60, 325), Button::Right, 1, NONE);
    [(240, 325), (240, 382), (60, 382)].iter().for_each(|(x, y)| host.pointer_moved(on(*x, *y), NONE));
    host.pointer_up(on(60, 382), Button::Right, NONE);
    assert_eq!(window.view.see(Editor::focus_ids), ["button"]);
    assert!(note(&window).field.input.is_focused());
    // Esc puts the note and the loop away, and the keys are the page's again.
    desk.key(Key::ESCAPE, NONE);
    assert!(window.view.note().is_none() && window.view.see(|e| e.ring().is_none()) && window.view.el.is_focused());
    // Twice on words opens them for typing.
    host.pointer_down(on(60, 50), Button::Left, 2, NONE);
    host.pointer_up(on(60, 50), Button::Left, NONE);
    assert!(window.view.retyping().is_some());
}

#[test]
fn the_motion_chip_steps_through_the_presets_and_plays_each() {
    let desk = Desk::new("motion");
    let window = desk.open(pricing(), &[]);
    window.view.edit(|e| e.select(Some("button")));
    let chip = window.view.el.find("Motion").and_then(|el| PaperButton::of(&el)).unwrap();
    assert_eq!(chip.text(), "Still");
    desk.click(&chip.el);
    let button = element(&window, "button");
    assert_eq!((button.motion, chip.text()), (MockupMotion::Fade, "Fade in".into()));
    assert!(window.view.is_playing());
    // Halfway through a fade the button is half there; at the end it is whole.
    assert!((0.5..=0.95).contains(&motion(&button, MOTION_LENGTH / 2.0).0));
    assert_eq!(motion(&button, MOTION_LENGTH).0, 1.0);
    assert_eq!(motion(&MockupElement { motion: MockupMotion::None, ..button }, 0.0).0, 1.0);
    advance(Duration::from_secs(2));
    assert!(!window.view.is_playing());
    window.view.edit(Editor::undo);
    assert_eq!(element(&window, "button").motion, MockupMotion::None);
}

#[test]
fn the_picture_is_the_page_at_its_source_size_with_the_photo_from_the_capture() {
    let desk = Desk::new("picture");
    let window = desk.open(pricing(), &[]);
    // Moved away from where it was captured, the photo still shows what it showed.
    window.view.edit(|e| e.select(Some("photo")));
    window.view.edit(|e| e.nudge(-100, 0));
    desk.click_on(&window, "CopyForAi");
    let (picture, brief) = desk.copied.borrow()[0].clone();
    assert_eq!((picture.width(), picture.height()), (800, 500));
    assert_eq!(color_at(&picture, 80, 340), [0xFF, 0x5C, 0x00]);
    let source = Image::decode(&pricing().source.png, None).unwrap();
    let (expected, drawn) = (color_at(&source, 600, 250), color_at(&picture, 500, 250));
    let off: i32 = expected.iter().zip(drawn).map(|(a, b)| (*a as i32 - b as i32).abs()).sum();
    assert!(off <= 6, "expected {expected:?} from the capture, drew {drawn:?}");
    assert_eq!(window.view.told().unwrap(), "Picture and brief copied. Paste them into your AI.");
    // The brief names the file that was saved, which holds the same picture.
    let file = brief.lines().find_map(|l| l.strip_prefix("Picture: ")).unwrap();
    let saved = Image::decode(&std::fs::read(file).unwrap(), None).unwrap();
    assert!(saved.pixels() == picture.pixels());
}

#[test]
fn a_loop_opens_the_note_and_enter_sends_what_fuse_needs() {
    let desk = Desk::new("note");
    desk.stage.motion.set(true);
    let window = desk.open(pricing(), &[]);
    window.view.edit(|e| e.select(Some("button")));
    window.view.edit(|e| e.nudge(10, 0));
    draw(&window, &[at(60, 325), at(240, 325), at(240, 382), at(60, 382)]);
    let note = note(&window);
    assert!(note.field.text().is_empty() && texts(&note.el).contains(&"Tell Fuse…".into()));
    // A picture to take ideas from, pasted; a file that is not a picture is left out, and said so.
    let picture = Image::decode(&photo(64, 48), None).unwrap();
    *desk.clip.borrow_mut() = Some(Pasted { image: Some(picture), files: vec![] });
    desk.key(Key::char('V'), CTRL);
    *desk.clip.borrow_mut() = Some(Pasted { image: None, files: vec![desk.folder.join("notes.txt")] });
    desk.key(Key::char('V'), CTRL);
    assert!(note.problem().unwrap().starts_with("notes.txt is not a picture"));
    assert_eq!(note.files().len(), 1);
    note.field.set_text("Nút này to hơn, giống ảnh mẫu");
    desk.key(Key::ENTER, NONE);
    let sent = desk.revisions.borrow()[0].clone();
    assert_eq!((&*sent.note, sent.focus), ("Nút này to hơn, giống ảnh mẫu", Some(PixelRect::new(60, 325, 180, 57))));
    assert_eq!((sent.focus_ids, sent.references), (vec!["button".into()], note.files()));
    assert_eq!(sent.current.elements.iter().find(|e| e.id == "button").unwrap().bounds.x, 74);
    let picture = Image::decode(&sent.current_png, None).unwrap();
    assert_eq!((picture.width(), picture.height()), (800, 500));
    // Waiting: the cord burns, a second Enter sends nothing, and neither typing nor Esc changes anything.
    assert!(window.is_waiting() && note.el.find("Cord").is_some());
    desk.key(Key::ENTER, NONE);
    desk.host().text("x");
    desk.key(Key::BACK, NONE);
    desk.key(Key::ESCAPE, NONE);
    assert_eq!(desk.revisions.borrow().len(), 1);
    assert_eq!(note.note(), "Nút này to hơn, giống ảnh mẫu");
    assert!(window.view.note().is_some());

    let mut result = sent.current;
    let button = result.elements.iter_mut().find(|e| e.id == "button").unwrap();
    (button.bounds.width, button.bounds.height) = (240, 60);
    let summary = "Nút to hơn và cùng màu cam với thương hiệu.";
    window.update(MockupChange { result, summary: summary.into() }).unwrap();
    assert_eq!(window.view.ending(), Some(CordEnd::Pop));
    assert!(window.view.note().is_none() && window.view.see(|e| e.ring().is_none()));
    assert_eq!(window.view.told().unwrap(), summary);
    assert_eq!(element(&window, "button").bounds.width, 240);
    advance(Duration::from_secs(3));
    assert_eq!(window.view.ending(), None);
    // Undo gives back what the user had before Fuse changed it.
    window.view.edit(Editor::undo);
    assert_eq!(element(&window, "button").bounds, PixelRect::new(74, 330, 160, 48));
}

#[test]
fn a_circle_drawn_while_fuse_works_leaves_the_note_it_will_answer() {
    let desk = Desk::new("waiting");
    let window = desk.open(pricing(), &[]);
    let round_the_button = [at(60, 325), at(240, 325), at(240, 382), at(60, 382)];
    let second = Some(PixelRect::new(300, 100, 120, 100));
    draw(&window, &round_the_button);
    let open = note(&window);
    open.field.set_text("Bigger");
    // Not sent yet, its words go along to the next circle.
    draw(&window, &[at(300, 100), at(420, 100), at(420, 200), at(300, 200)]);
    assert!(Rc::ptr_eq(&open, &note(&window)) && open.note() == "Bigger");
    desk.key(Key::ENTER, NONE);
    assert_eq!(desk.revisions.borrow().iter().map(|r| r.focus).collect::<Vec<_>>(), [second]);
    draw(&window, &round_the_button);
    assert!(Rc::ptr_eq(&open, &note(&window)) && window.is_waiting());
    assert_eq!(window.view.see(Editor::focus), second);
}

#[test]
fn a_failed_revision_keeps_the_words_and_says_why() {
    let desk = Desk::new("failed");
    desk.stage.motion.set(true);
    let window = desk.open(pricing(), &[]);
    desk.key(Key::ENTER, NONE);
    let note = note(&window);
    note.field.set_text("Đổi cả trang sang tối");
    desk.key(Key::ENTER, NONE);
    // Enter on the page: a note about the whole page.
    assert_eq!(desk.revisions.borrow()[0].focus, None);
    assert!(desk.revisions.borrow()[0].focus_ids.is_empty());
    window.fail("Fuse hết thời gian chờ.");
    assert_eq!(window.view.ending(), Some(CordEnd::Fizzle));
    assert!(!window.is_waiting() && Rc::ptr_eq(&note, &window.view.note().unwrap()));
    assert_eq!((note.note(), note.problem().unwrap()), ("Đổi cả trang sang tối".into(), "Fuse hết thời gian chờ.".into()));
    desk.key(Key::ENTER, NONE);
    assert_eq!(desk.revisions.borrow().len(), 2);
}

#[test]
fn shift_enter_in_the_note_is_a_new_line_not_a_send() {
    let desk = Desk::new("lines");
    let window = desk.open(pricing(), &[]);
    desk.key(Key::ENTER, NONE);
    note(&window).field.set_text("Dòng một");
    desk.key(Key::ENTER, SHIFT);
    assert!(desk.revisions.borrow().is_empty());
    assert_eq!(note(&window).field.text(), "Dòng một\n");
    desk.key(Key::ENTER, NONE);
    assert_eq!(desk.revisions.borrow()[0].note, "Dòng một");
}

#[test]
fn two_pins_on_one_button_are_both_reachable_by_mouse() {
    let desk = Desk::new("shared-pins");
    let flaw = pricing_flaws()[0].clone();
    let window = desk.open(pricing(), &[flaw.clone(), flaw]);
    let view = &window.view;
    let pins = view.pins();
    for pin in &pins {
        desk.click(&pin.el);
        assert!(Rc::ptr_eq(pin, &view.pin_note.pin().unwrap()), "Pin {} is covered", pin.number);
        desk.click(&view.pin_note.done.el);
        desk.key(Key::ESCAPE, NONE);
    }
    assert!(pins.iter().all(|p| p.is_done()));
}

#[test]
fn a_reviews_flaws_are_pinned_where_they_were_found_and_say_what_to_do() {
    let desk = Desk::new("pins");
    let window = desk.open(pricing(), &pricing_flaws());
    let (view, host) = (&window.view, desk.host());
    let pins = view.pins();
    assert_eq!(pins.iter().map(|p| p.number).collect::<Vec<_>>(), [1, 2, 3]);
    // Centred on the top left corner of its flaw.
    let corner = view.to_units().apply(pt(64.0, 330.0));
    let first = pins[0].el.get_at();
    assert!((first.x + PIN / 2.0 - corner.x).abs() < 0.01 && (first.y + PIN / 2.0 - corner.y).abs() < 0.01);

    // Pointing at a pin opens its note; leaving closes it.
    let away = pt(4.0, 4.0);
    host.pointer_moved(corner, NONE);
    assert_eq!(view.pin_note.lines(), ["1. Nút mua quá nhỏ", "Tăng nút lên cao 56 px và rộng hơn chữ", "Khó bấm trên màn cảm ứng."]);
    host.pointer_moved(away, NONE);
    assert!(view.pin_note.pin().is_none());

    // A click keeps it open; ticking it marks the pin done.
    desk.click(&pins[1].el);
    host.pointer_moved(away, NONE);
    assert!(Rc::ptr_eq(&pins[1], &view.pin_note.pin().unwrap()));
    assert_eq!(view.pin_note.lines(), ["2. Tiêu đề sát đường kẻ", "Chừa 24 px dưới tiêu đề"]);
    desk.click(&view.pin_note.done.el);
    assert!(pins[1].is_done() && !pins[0].is_done());
    desk.key(Key::ESCAPE, NONE);
    assert!(view.pin_note.pin().is_none());
    // Opened again, it remembers.
    desk.click(&pins[1].el);
    assert!(view.pin_note.done.is_on());
    desk.click(&pins[1].el);
    assert!(view.pin_note.pin().is_none());
    // Another pin is not done because this one is.
    desk.click(&pins[2].el);
    assert!(!view.pin_note.done.is_on() && pins[1].is_done() && !pins[2].is_done());
}

#[test]
fn a_page_of_words_to_put_right_does_not_make_the_card_of_a_pin_taller_than_the_screen() {
    let desk = Desk::new("long-pin");
    let flaw = DesignFlaw { fix: "a long sentence ".repeat(125), ..pricing_flaws().remove(0) };
    let window = desk.open(pricing(), &[flaw]);
    desk.click(&window.view.pins()[0].el);
    desk.host().lay_out();
    let high = window.view.pin_note.el.size().h;
    assert!((150.0..320.0).contains(&high), "{high}");
}

#[test]
fn a_copy_the_clipboard_refused_is_not_counted() {
    let desk = Desk::new("busy");
    let window = desk.open(pricing(), &[]);
    desk.is_busy.set(true);
    desk.click_on(&window, "CopyForAi");
    assert!(window.view.told().unwrap().contains("busy"));
    assert_eq!(window.session().copies, 0);
    desk.is_busy.set(false);
    desk.click_on(&window, "CopyForAi");
    assert_eq!(window.session().copies, 1);
}

#[test]
fn how_it_was_used_is_told_as_counts_only() {
    let desk = Desk::new("counts");
    let window = desk.open(pricing(), &pricing_flaws());
    assert_eq!(window.session(), MockupSession::default());
    window.view.edit(|e| {
        e.select(Some("button"));
        e.nudge(4, 0);
        e.retype("title", "Giá các gói");
        e.set_motion("card", MockupMotion::Fade);
    });
    window.view.pins()[1].set_done(true);
    for _ in 0..2 {
        desk.click_on(&window, "CopyForAi");
    }
    window.view.on_key(Key::ENTER, NONE);
    note(&window).field.set_text("Tối hơn");
    desk.key(Key::ENTER, NONE);
    // Fuse's answer is not the user's work.
    let result = Mockup { background_hex: "#101010".into(), ..desk.revisions.borrow()[0].current.clone() };
    window.update(MockupChange { result, summary: "Đã tối hơn.".into() }).unwrap();
    advance(Duration::from_secs(5));
    let used =
        MockupSession { moves: 1, resizes: 0, retypes: 1, motions_set: 1, notes: 1, pins_done: 1, copies: 2, open: window.session().open };
    assert_eq!(window.session(), used);
    assert_eq!(used.open, Duration::from_secs(5));
}

#[test]
fn pins_are_never_in_the_copied_picture() {
    let desk = Desk::new("unpinned");
    for flaws in [pricing_flaws(), vec![]] {
        let window = desk.open(pricing(), &flaws);
        window.view.pins().first().inspect(|pin| desk.click(&pin.el));
        desk.click_on(&window, "CopyForAi");
    }
    let copied = desk.copied.borrow();
    assert!(copied[0].0.pixels() == copied[1].0.pixels());
}

#[test]
fn double_click_words_retype_them_in_place() {
    let desk = Desk::new("retype");
    let window = desk.open(pricing(), &[]);
    window.view.start_retyping(&element(&window, "title"));
    let input = window.view.retyping().unwrap();
    let field = input.widget::<Input>().unwrap();
    assert_eq!((field.text(), field.selected()), ("Bảng giá".into(), "Bảng giá".into()));
    desk.host().text("Giá cho nhóm");
    desk.key(Key::ENTER, NONE);
    assert!(window.view.retyping().is_none());
    let title = || element(&window, "title").text.unwrap();
    assert_eq!(title(), "Giá cho nhóm");
    desk.key(Key::char('Z'), CTRL);
    assert_eq!(title(), "Bảng giá");
    desk.key(Key::char('Y'), CTRL);
    assert_eq!(title(), "Giá cho nhóm");
    // Esc leaves the words as they were.
    window.view.start_retyping(&element(&window, "title"));
    desk.host().text("x");
    desk.key(Key::ESCAPE, NONE);
    assert!(window.view.retyping().is_none() && title() == "Giá cho nhóm");
}

#[test]
fn a_mockup_that_cannot_be_drawn_is_refused() {
    let desk = Desk::new("refused");
    let mut wrong_size = pricing();
    wrong_size.source.width = 900;
    for broken in [Mockup { background_hex: "paper".into(), ..pricing() }, wrong_size.clone()] {
        let Err(Fail::Because { message, .. }) = desk.make(broken, &[]) else { panic!("it was taken") };
        assert!(message.contains("cannot draw"), "{message}");
        assert!(desk.stage.visible(Layer::Board).is_none());
    }
    let window = desk.open(pricing(), &[]);
    let before = window.view.see(|e| e.state().clone());
    assert!(window.update(MockupChange { result: wrong_size, summary: String::new() }).is_err());
    assert!(Rc::ptr_eq(&before, &window.view.see(|e| e.state().clone())));
}

// ---- A live page

#[test]
fn a_note_still_being_written_goes_with_the_copy() {
    let desk = Desk::new("live");
    let page = live();
    let window = desk.open(page.clone(), &[]);
    draw(&window, &[at(100, 100), at(300, 100), at(300, 260), at(100, 260), at(102, 104)]);
    note(&window).field.set_text("Warmer photo");
    desk.click_on(&window, "CopyForAi");
    let (picture, brief) = desk.copied.borrow()[0].clone();
    assert!(brief.contains("1. \"Warmer photo\""), "{brief}");
    assert!(picture.width() as i32 > page.source.width);
    window.view.see(|e| assert!(e.state().notes.len() == 1 && e.state().notes[0].ring.len() >= 4));
    // It stays as a pin, whose card can take it away again.
    let pin = window.view.pins()[0].clone();
    desk.click(&pin.el);
    desk.click_on(&window, "RemoveNote");
    assert!(window.view.pins().is_empty() && window.view.see(|e| e.state().notes.is_empty()));
}

/// Round a spot 200 pixels wide and 160 high.
fn circle(window: &MockupWindow, x: i32, y: i32) {
    draw(window, &[at(x, y), at(x + 200, y), at(x + 200, y + 160), at(x, y + 160), at(x + 2, y + 4)]);
}

#[test]
fn a_second_circle_keeps_the_note_written_for_the_first() {
    let desk = Desk::new("second-circle");
    let window = desk.open(live(), &[]);
    circle(&window, 100, 100);
    note(&window).field.set_text("Warmer photo");
    circle(&window, 500, 450);
    let kept = window.view.see(|e| e.state().notes.clone());
    assert_eq!(kept.len(), 1);
    assert_eq!((&*kept[0].text, kept[0].area), ("Warmer photo", Some(PixelRect::new(100, 100, 200, 160))));
    assert_eq!(note(&window).note(), "");
    // The new one is about the new circle.
    note(&window).field.set_text("Larger");
    desk.click_on(&window, "CopyForAi");
    let brief = desk.copied.borrow()[0].1.clone();
    assert!(brief.contains("2. \"Larger\" (at 500, 450,"), "{brief}");
}

#[test]
fn a_click_beside_an_open_note_leaves_it_its_circle() {
    let desk = Desk::new("beside");
    let window = desk.open(live(), &[]);
    circle(&window, 100, 100);
    note(&window).field.set_text("Warmer photo");
    window.view.edit(|e| e.press(at(5, 5), Press::Plain));
    window.view.release();
    assert!(window.view.see(|e| e.ring().is_some()));
    desk.click_on(&window, "CopyForAi");
    let brief = desk.copied.borrow()[0].1.clone();
    assert!(brief.contains("1. \"Warmer photo\" (at 100, 100,"), "{brief}");
    assert!(window.view.see(|e| e.ring().is_none()));
}

#[test]
fn removing_the_last_of_two_equal_notes_keeps_the_first_in_place() {
    let desk = Desk::new("equal-notes");
    let window = desk.open(live(), &[]);
    for text in ["A", "B", "A"] {
        window.view.edit(|e| e.add_note(MockupNote { text: text.into(), area: None, pictures: vec![], ring: vec![] }));
    }
    let pin = window.view.pins()[2].clone();
    desk.click(&pin.el);
    desk.click_on(&window, "RemoveNote");
    assert_eq!(window.view.pins().len(), 2);
    desk.click_on(&window, "CopyForAi");
    let brief = desk.copied.borrow()[0].1.clone();
    assert!(brief.contains("1. \"A\"") && brief.contains("2. \"B\""), "{brief}");
}

#[test]
fn a_note_has_the_number_of_its_pin_in_the_copy_too() {
    let desk = Desk::new("numbers");
    let window = desk.open(live(), &pricing_flaws()[..2]);
    let calmer = MockupNote { text: "Calmer".into(), area: Some(PixelRect::new(60, 60, 460, 56)), pictures: vec![], ring: vec![] };
    window.view.edit(|e| e.add_note(calmer.clone()));
    assert_eq!(window.view.pins().iter().find(|p| p.note.is_some()).unwrap().number, 3);
    desk.click_on(&window, "CopyForAi");
    let brief = desk.copied.borrow()[0].1.clone();
    assert!(brief.contains("3. \"Calmer\""), "{brief}");
    let page = window.picture().unwrap();
    let numbered = |first| note_sheet::draw(&page, std::slice::from_ref(&calmer), &[], first).unwrap();
    assert!(numbered(1).pixels() != numbered(3).pixels());
}

#[test]
fn a_note_undone_with_the_pointer_on_its_pin_takes_the_pin_away() {
    let desk = Desk::new("undone-pin");
    let window = desk.open(live(), &[]);
    let warmer = MockupNote { text: "Warmer".into(), area: Some(PixelRect::new(100, 100, 200, 160)), pictures: vec![], ring: vec![] };
    window.view.edit(|e| e.add_note(warmer));
    desk.host().lay_out();
    let pin = window.view.pins()[0].el.clone();
    let middle = pin.to_window().bounds(Rect::at(Point::default(), pin.size())).center();
    desk.host().pointer_moved(middle, NONE);
    window.view.el.focus();
    desk.key(Key::char('Z'), CTRL);
    assert!(window.view.pins().is_empty());
}

#[test]
fn enter_on_a_button_or_a_pin_presses_it_and_opens_no_note() {
    let desk = Desk::new("enter");
    let window = desk.open(live(), &pricing_flaws());
    window.view.el.find("Close").unwrap().focus();
    desk.key(Key::ENTER, NONE);
    assert!(*desk.closed.borrow() == 1 && window.view.note().is_none());
    window.view.pins()[0].el.focus();
    desk.key(Key::ENTER, NONE);
    assert!(window.view.pin_note.pin().is_some() && window.view.note().is_none());
    window.view.el.focus();
    desk.key(Key::ENTER, NONE);
    assert!(window.view.note().is_some());
}

#[test]
fn a_part_of_a_live_page_is_coloured_turned_into_a_column_and_removed_from_under_it() {
    let desk = Desk::new("tools");
    let page = live();
    let window = desk.open(page.clone(), &[]);
    let view = &window.view;
    view.edit(|e| e.select(Some(&panel(&page, "Kettles").id)));
    // What is on one panel can be arranged too.
    assert_eq!(buttons(&window), ["CopyForAi", "Close", "Colour", "Arrange", "Remove"]);
    desk.click_on(&window, "Colour");
    let dabs = view.colours.el.descendants().into_iter().filter(|e| e.get_name().starts_with('#') && e.get_id().is_empty());
    let dab = dabs.into_iter().find(|e| &*e.get_name() == "#0B4A3A").unwrap();
    desk.click(&dab);
    assert_eq!(view.see(|e| panel(e.state(), "Kettles").fill_hex.clone()).unwrap(), "#0B4A3A");
    // A colour of their own; what is not one is left to be corrected.
    view.colours.hex.input.focus();
    view.colours.hex.set_text("ff00zz");
    desk.key(Key::ENTER, NONE);
    assert_eq!(view.colours.hex.text(), "ff00zz");
    view.colours.hex.set_text("ff00aa");
    desk.key(Key::ENTER, NONE);
    assert_eq!(view.see(|e| panel(e.state(), "Kettles").fill_hex.clone()).unwrap(), "#FF00AA");
    view.edit(|e| {
        e.toggle(&panel(&page, "Lamps").id);
        e.toggle(&panel(&page, "Bikes").id);
    });
    let arrange = view.el.find("Arrange").and_then(|e| PaperButton::of(&e)).unwrap();
    assert_eq!(arrange.text(), "Make a column");
    desk.click(&arrange.el);
    assert_eq!(arrange.text(), "Make a row");
    desk.click_on(&window, "Remove");
    assert!(view.see(|e| e.state().elements.iter().all(|e| e.kind != MockupKind::Box)));
}

#[test]
fn the_strip_stands_where_the_island_is_not() {
    let desk = Desk::new("strip");
    let window = desk.open(live(), &[]);
    let edges = [
        (ScreenEdge::Top, 0.5, false),
        (ScreenEdge::Top, 0.76, true),
        (ScreenEdge::Top, 0.2, false),
        (ScreenEdge::Right, 0.1, true),
        (ScreenEdge::Left, 0.9, false),
    ];
    for (edge, along, is_left) in edges {
        window.view.keep_clear_of(edge, along);
        desk.host().lay_out();
        assert_eq!(window.view.strip().rect().x < 400.0, is_left, "{edge:?} {along}");
    }
}

#[test]
fn another_screen_layout_keeps_the_work() {
    let desk = Desk::new("display");
    let window = desk.open(pricing(), &[]);
    window.view.edit(|e| e.select(Some("button")));
    window.view.edit(|e| e.nudge(10, 0));
    desk.stage.change_display(&[screen(1600, 900, 1.25, 0, 0)]);
    assert_eq!(desk.stage.visible(Layer::Board).unwrap().bounds(), PixelRect::new(0, 0, 1600, 900));
    assert_eq!(element(&window, "button").bounds.x, 74);
    let page = window.view.to_units().bounds(rect(0.0, 0.0, 800.0, 500.0));
    assert!(page.right() <= 1280.0 && page.bottom() <= 720.0, "{page:?}");
}

#[test]
fn an_open_note_stays_in_sight_when_the_screen_gets_smaller() {
    let desk = Desk::new("smaller");
    let window = desk.open(live(), &[]);
    circle(&window, 780, 400);
    desk.stage.change_display(&[screen(900, 700, 1.0, 0, 0)]);
    desk.host().lay_out();
    let place = note(&window).el.rect();
    assert!((0.0..=900.0 - BOX_WIDTH).contains(&place.x) && (0.0..=650.0).contains(&place.y), "{place:?}");
}

#[test]
fn words_being_retyped_are_kept_when_the_screen_changes() {
    let desk = Desk::new("retyped");
    let window = desk.open(pricing(), &[]);
    window.view.start_retyping(&element(&window, "button"));
    let field = window.view.retyping().unwrap();
    field.widget::<Input>().unwrap().set_text(&field, "Mua");
    desk.stage.change_display(&[screen(1600, 900, 1.25, 0, 0)]);
    assert!(window.view.retyping().is_none());
    assert_eq!(element(&window, "button").text.as_deref(), Some("Mua"));
}

/// Not a check: draws the editor for looking at. `FUSE_PICTURES` names the folder.
#[test]
#[ignore = "only draws pictures to look at"]
fn pictures_to_look_at() {
    let folder = PathBuf::from(std::env::var("FUSE_PICTURES").expect("FUSE_PICTURES names the folder"));
    let desk = Desk::new("look");
    let save = |name: &str| {
        let area = desk.stage.monitors()[0].bounds;
        let picture = desk.stage.picture(area, crate::stage::offscreen::plain);
        std::fs::write(folder.join(name), picture.encode_png().unwrap()).unwrap();
    };
    let window = desk.open(pricing(), &pricing_flaws());
    window.view.pins()[1].set_done(true);
    window.view.edit(|e| e.select(Some("photo")));
    desk.click(&window.view.pins()[0].el);
    window.view.tell(Some("The button is bigger and keeps the orange of the brand."));
    save("mockup-pins.png");
    drop(window);
    let page = live();
    let window = desk.open(page.clone(), &[]);
    window.view.edit(|e| e.select(Some(&panel(&page, "Lamps").id)));
    desk.click_on(&window, "Colour");
    save("mockup-live.png");
    draw(&window, &[at(360, 180), at(500, 165), at(650, 200), at(640, 380), at(400, 410), at(350, 300)]);
    note(&window).field.set_text("Warmer photo, and more room under it");
    save("mockup-note.png");
}
