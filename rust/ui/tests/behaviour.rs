//! Windows without a screen: laid out, pressed and typed in like real ones.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use fuse_ui::*;

const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const SHIFT: Mods = Mods { shift: true, ..NONE };

fn block(w: f64, h: f64) -> El {
    drawing(Size::new(w, h), |el, c| c.fill_rect(Rect::at(Point::default(), el.size()), Color::BLACK)).place(Place::Start, Place::Start)
}
fn words(text: &str) -> TextSpec {
    TextSpec {
        text: text.into(),
        font: Font { family: "Segoe UI".into(), size: 14.0, weight: 400, italic: false },
        runs: vec![],
        max_width: f64::INFINITY,
        align: Align::Left,
        wrap: true,
        line_height: None,
        max_lines: None,
    }
}
fn shown(root: El, w: f64, h: f64) -> Rc<Host> {
    stop_the_clock();
    let host = Host::off_screen(root, Size::new(w, h), 1.0);
    host.lay_out();
    host
}
fn click(host: &Host, at: Point) {
    host.pointer_down(at, Button::Left, 1, NONE);
    host.pointer_up(at, Button::Left, NONE);
}
fn counter() -> (Rc<Cell<u32>>, impl Fn() + Clone) {
    let count = Rc::new(Cell::new(0));
    let c = count.clone();
    (count, move || c.set(c.get() + 1))
}

#[test]
fn a_column_leaves_out_what_is_collapsed_with_its_gap() {
    let (a, b, c) = (block(10.0, 10.0), block(20.0, 10.0), block(30.0, 10.0));
    let all = column(5.0, [a, b.clone(), c.clone()]);
    assert_eq!(all.measure(Size::new(100.0, 100.0)), Size::new(30.0, 40.0));
    b.show(false);
    assert_eq!(all.measure(Size::new(100.0, 100.0)), Size::new(30.0, 25.0));
    let host = shown(all, 100.0, 100.0);
    assert_eq!(c.rect(), rect(0.0, 15.0, 30.0, 10.0));
    b.show(true);
    host.lay_out();
    assert_eq!(c.rect().y, 30.0);
}

#[test]
fn margins_alignment_and_limits_work_as_in_wpf() {
    let e = block(20.0, 10.0).margin(edges(1.0, 2.0, 3.0, 4.0));
    let host = shown(layers([e.clone()]), 100.0, 50.0);
    assert_eq!(e.rect(), rect(1.0, 2.0, 20.0, 10.0));
    e.set_across(Place::End);
    e.set_down(Place::Center);
    host.lay_out();
    assert_eq!(e.rect(), rect(77.0, 19.0, 20.0, 10.0));
    e.set_across(Place::Stretch);
    host.lay_out();
    assert_eq!((e.rect().x, e.rect().w), (1.0, 96.0));
    e.set_max(Size::new(50.0, f64::INFINITY));
    host.lay_out();
    assert_eq!((e.rect().x, e.rect().w), (24.0, 50.0));
}

#[test]
fn a_grid_gives_shares_what_the_others_leave() {
    let (a, b, c) = (block(30.0, 10.0).slot((0, 0)), block(5.0, 20.0).slot((1, 0)), block(5.0, 5.0).slot((2, 1)));
    for e in [&a, &b, &c] {
        e.set_across(Place::Stretch);
    }
    let g =
        grid(&[Track::Auto, Track::Share(1.0), Track::Share(2.0)], &[Track::Auto, Track::Fixed(12.0)], [a.clone(), b.clone(), c.clone()]);
    let host = shown(layers([g.clone().place(Place::Stretch, Place::Start)]), 120.0, 90.0);
    assert_eq!((a.rect().w, b.rect().x, b.rect().w, c.rect().x, c.rect().w), (30.0, 30.0, 30.0, 60.0, 60.0));
    assert_eq!((c.rect().y, g.rect().h), (20.0, 32.0));
    drop(host);
}

#[test]
fn words_in_a_share_wrap_in_the_width_they_get_and_the_row_grows() {
    let long = text(words("Nâng tương phản của tiêu đề này lên một chút để dễ đọc hơn")).slot((1, 0));
    let g = grid(&[Track::Auto, Track::Share(1.0)], &[Track::Auto], [block(30.0, 30.0), long.clone()]);
    let d = g.measure(Size::new(150.0, 500.0));
    assert!(d.h > 50.0 && d.w <= 150.0, "{d:?}");
}

#[test]
fn a_press_counts_only_when_let_go_on_the_same_thing() {
    let (count, add) = counter();
    let button = block(40.0, 20.0).on_click(add);
    let host = shown(layers([button.clone()]), 100.0, 100.0);
    click(&host, pt(10.0, 10.0));
    assert_eq!(count.get(), 1);
    host.pointer_down(pt(10.0, 10.0), Button::Left, 1, NONE);
    assert!(button.is_pressed());
    host.pointer_moved(pt(90.0, 90.0), NONE);
    assert!(!button.is_pressed());
    host.pointer_up(pt(90.0, 90.0), Button::Left, NONE);
    assert_eq!(count.get(), 1);
    button.set_enabled(false);
    click(&host, pt(10.0, 10.0));
    assert_eq!(count.get(), 1);
}

#[test]
fn a_button_on_paper_that_keeps_presses_to_itself_can_still_be_pressed() {
    let (count, add) = counter();
    let (kept, keep) = counter();
    let (passed, pass) = counter();
    let is_press = |event: &Event| matches!(event, Event::Down { .. });
    let paper = layers([block(60.0, 60.0), block(40.0, 20.0).on_click(add)]).on(move |_, event| {
        if is_press(event) {
            keep();
        }
        is_press(event)
    });
    let behind = layers([paper]).on(move |_, event| {
        if is_press(event) {
            pass();
        }
        false
    });
    let host = shown(behind, 100.0, 100.0);
    click(&host, pt(10.0, 10.0));
    assert_eq!((count.get(), kept.get()), (1, 0));
    // Beside the button it is the paper's, and what is behind the paper hears of neither.
    click(&host, pt(50.0, 50.0));
    assert_eq!((count.get(), kept.get(), passed.get()), (1, 1, 0));
}

#[test]
fn a_turned_thing_is_pressed_where_it_is_seen() {
    let (count, add) = counter();
    let bar = block(80.0, 10.0).margin(edges(10.0, 45.0, 0.0, 0.0)).origin(pt(0.5, 0.5)).transform(Matrix::turn(90.0)).on_click(add);
    let host = shown(layers([bar]), 100.0, 100.0);
    click(&host, pt(15.0, 50.0));
    assert_eq!(count.get(), 0);
    click(&host, pt(50.0, 15.0));
    assert_eq!(count.get(), 1);
}

#[test]
fn keys_go_round_the_buttons_and_press_them() {
    let ((one, add_one), (two, add_two)) = (counter(), counter());
    let (a, b) = (block(10.0, 10.0).on_click(add_one), block(10.0, 10.0).on_click(add_two));
    let host = shown(row(0.0, [a.clone(), b.clone()]), 100.0, 20.0);
    host.key_down(Key::TAB, NONE, false);
    assert!(a.is_focused() && a.shows_focus());
    host.key_down(Key::TAB, NONE, false);
    host.key_down(Key::ENTER, NONE, false);
    host.key_down(Key::ENTER, NONE, true);
    assert_eq!((one.get(), two.get()), (0, 1));
    host.key_down(Key::TAB, NONE, false);
    assert!(a.is_focused());
    host.key_down(Key::SPACE, NONE, false);
    assert!(a.is_pressed() && one.get() == 0);
    host.key_up(Key::SPACE, NONE);
    advance(Duration::from_millis(1));
    assert_eq!(one.get(), 1);
    host.key_down(Key::TAB, SHIFT, false);
    assert!(b.is_focused());
}

#[test]
fn a_button_held_with_space_is_not_pressed_once_the_keyboard_has_left_it() {
    let (count, add) = counter();
    let (a, b) = (block(10.0, 10.0).on_click(add), block(10.0, 10.0).on_click(|| ()));
    let host = shown(row(0.0, [a.clone(), b.clone()]), 100.0, 20.0);
    a.focus();
    host.key_down(Key::SPACE, NONE, false);
    host.key_down(Key::TAB, NONE, false);
    assert!(b.is_focused() && !a.is_pressed());
    host.key_up(Key::SPACE, NONE);
    advance(Duration::from_millis(1));
    assert_eq!(count.get(), 0);

    // Nor after another window had the keyboard.
    a.focus();
    host.set_active(true);
    host.key_down(Key::SPACE, NONE, false);
    host.set_active(false);
    assert!(!a.is_pressed());
    host.set_active(true);
    host.key_up(Key::SPACE, NONE);
    advance(Duration::from_millis(1));
    assert_eq!(count.get(), 0);
}

#[test]
fn something_taken_away_while_pressed_is_let_go() {
    let (count, add) = counter();
    let button = block(40.0, 20.0).on_click(add);
    let all = layers([button.clone()]);
    let host = shown(all.clone(), 100.0, 100.0);
    host.pointer_down(pt(5.0, 5.0), Button::Left, 1, NONE);
    all.set_children([]);
    host.pointer_up(pt(5.0, 5.0), Button::Left, NONE);
    assert!(count.get() == 0 && !button.is_pressed() && !button.is_hovered() && host.focused().is_none());
}

#[test]
fn a_long_list_scrolls_and_shows_what_gets_the_keyboard() {
    let items: Vec<El> = (0..20).map(|_| block(50.0, 20.0).on_click(|| ())).collect();
    let s = scroll(Color::BLACK, column(0.0, items.clone()));
    let host = shown(s.clone(), 100.0, 100.0);
    let bar = s.widget::<Scroll>().unwrap();
    assert_eq!(bar.most(&s), 300.0);
    host.wheel(pt(10.0, 10.0), -1.0, NONE);
    assert_eq!(bar.offset(), 48.0);
    host.wheel(pt(10.0, 10.0), -100.0, NONE);
    assert!(bar.is_at_end(&s));
    host.key_down(Key::TAB, NONE, false);
    assert_eq!(bar.offset(), 0.0);
    host.key_down(Key::TAB, SHIFT, false);
    assert_eq!(bar.offset(), 300.0);
    // The bar itself can be dragged.
    host.pointer_down(pt(96.0, 90.0), Button::Left, 1, NONE);
    host.pointer_moved(pt(96.0, 0.0), NONE);
    host.pointer_up(pt(96.0, 0.0), Button::Left, NONE);
    assert_eq!(bar.offset(), 0.0);
}

fn typing() -> (Rc<Host>, El) {
    let e = input(Font { family: "Segoe UI".into(), size: 14.0, weight: 400, italic: false }, Color::rgb(255, 92, 0));
    let host = shown(e.clone(), 200.0, 100.0);
    e.focus();
    (host, e)
}
fn said(e: &El) -> String {
    e.widget::<Input>().unwrap().text()
}
fn key(host: &Host, k: Key, mods: Mods) {
    host.key_down(k, mods, false);
}

#[test]
fn a_vietnamese_keyboard_that_rewrites_a_word_leaves_the_word() {
    let (host, e) = typing();
    // What Unikey sends for "tieengs" in Telex: letters, then Backspaces and the letters with their marks.
    for step in ["t", "i", "e", "<ê", "n", "g", "<<<ếng", " ", "Việt"] {
        for c in step.chars() {
            if c == '<' { key(&host, Key::BACK, NONE) } else { host.text(&c.to_string()) }
        }
    }
    assert_eq!(said(&e), "tiếng Việt");
}

#[test]
fn an_input_method_shows_its_word_and_then_puts_it_in() {
    let (host, e) = typing();
    host.text("a b");
    key(&host, Key::LEFT, NONE);
    let send = |text: &str, caret| {
        e.widget::<Input>().unwrap().event(&e, &Event::Composing { text: text.into(), caret });
    };
    send("việ", 3);
    assert_eq!(said(&e), "a b");
    send("", 0);
    host.text("việt ");
    assert_eq!(said(&e), "a việt b");
}

#[test]
fn an_input_method_takes_the_place_of_what_is_selected() {
    let (host, e) = typing();
    host.text("abc");
    key(&host, Key::char('A'), CTRL);
    let send = |text: &str, caret| {
        e.widget::<Input>().unwrap().event(&e, &Event::Composing { text: text.into(), caret });
    };
    send("v", 1);
    assert_eq!(said(&e), "");
    send("", 0);
    host.text("việt");
    assert_eq!(said(&e), "việt");
}

#[test]
fn words_are_erased_undone_and_done_again() {
    let (host, e) = typing();
    for c in "đẹp hơn nhiều".chars() {
        host.text(&c.to_string());
    }
    key(&host, Key::BACK, CTRL);
    assert_eq!(said(&e), "đẹp hơn ");
    key(&host, Key::char('Z'), CTRL);
    assert_eq!(said(&e), "đẹp hơn nhiều");
    key(&host, Key::char('Z'), CTRL);
    assert_eq!(said(&e), "đẹp hơn ");
    key(&host, Key::char('Y'), CTRL);
    assert_eq!(said(&e), "đẹp hơn nhiều");
    key(&host, Key::LEFT, Mods { ctrl: true, shift: true, alt: false });
    assert_eq!(e.widget::<Input>().unwrap().selected(), "nhiều");
    host.text("x");
    assert_eq!(said(&e), "đẹp hơn x");
}

#[test]
fn what_is_typed_after_a_box_was_emptied_can_be_undone() {
    let (host, e) = typing();
    host.text("no");
    e.widget::<Input>().unwrap().set_text(&e, "");
    host.text("why");
    key(&host, Key::char('Z'), CTRL);
    assert_eq!(said(&e), "");
}

#[test]
fn words_that_could_not_be_copied_are_not_cut() {
    let (host, e) = typing();
    host.text("abc");
    key(&host, Key::char('A'), CTRL);
    let (is_held, held) = std::sync::mpsc::channel();
    let (let_go, may_let_go) = std::sync::mpsc::channel::<()>();
    let holding = std::thread::spawn(move || {
        let _clipboard = Clipboard::open().unwrap();
        is_held.send(()).unwrap();
        let _ = may_let_go.recv();
    });
    held.recv().unwrap();
    key(&host, Key::DELETE, SHIFT);
    key(&host, Key::char('X'), CTRL);
    let left = said(&e);
    drop(let_go);
    holding.join().unwrap();
    assert_eq!(left, "abc");
}

#[test]
fn arrows_never_stop_inside_a_letter() {
    let (host, e) = typing();
    host.text("a😀e\u{302}\u{301}b");
    for _ in 0..2 {
        key(&host, Key::LEFT, NONE);
    }
    host.text("|");
    assert_eq!(said(&e), "a😀|e\u{302}\u{301}b");
    key(&host, Key::BACK, NONE);
    key(&host, Key::BACK, NONE);
    assert_eq!(said(&e), "ae\u{302}\u{301}b");
}

#[test]
fn enter_makes_a_line_only_where_it_may_and_a_limit_holds() {
    let (host, e) = typing();
    let box_ = e.widget::<Input>().unwrap();
    host.text("ab");
    assert!(!host.key_down(Key::ENTER, NONE, false));
    box_.insert(&e, "c\r\nd");
    assert_eq!(said(&e), "abc d");
    box_.takes_enter.set(true);
    key(&host, Key::ENTER, NONE);
    host.text("e");
    assert_eq!(said(&e), "abc d\ne");
    key(&host, Key::UP, NONE);
    key(&host, Key::END, NONE);
    host.text("!");
    assert_eq!(said(&e), "abc d!\ne");
    box_.max_length.set(9);
    host.text("wxyz😀");
    assert_eq!(said(&e), "abc d!w\ne");
}

#[test]
fn a_box_grows_with_its_words() {
    let (host, e) = typing();
    let one = e.desired().h;
    for _ in 0..12 {
        host.text("tương phản ");
    }
    advance(Duration::from_millis(1));
    assert!(e.desired().h > one * 2.5);
}

#[test]
fn only_what_changed_is_drawn_and_a_blurred_thing_is_soft() {
    let b = block(20.0, 20.0).margin(edges(40.0, 40.0, 0.0, 0.0));
    let host = shown(layers([b.clone()]), 100.0, 100.0);
    let alpha = |x: usize, y: usize| host.snapshot().unwrap().pixels()[(y * 100 + x) * 4 + 3];
    assert_eq!((alpha(50, 50), alpha(41, 50), alpha(37, 50)), (255, 255, 0));
    b.set_blur(12.0);
    let (inside, edge, outside) = (alpha(50, 50), alpha(41, 50), alpha(37, 50));
    assert!(inside > edge && edge > outside && outside > 0, "{inside} {edge} {outside}");
}

#[test]
fn a_listener_may_change_the_tree_it_is_in() {
    let holder: Rc<RefCell<Option<El>>> = Rc::default();
    let h = holder.clone();
    let button = block(40.0, 20.0).on_click(move || h.borrow().as_ref().unwrap().set_children([]));
    let all = layers([button]);
    *holder.borrow_mut() = Some(all.clone());
    let host = shown(all.clone(), 100.0, 100.0);
    click(&host, pt(5.0, 5.0));
    assert!(all.children().is_empty());
    holder.borrow_mut().take();
}

#[test]
fn whoever_is_around_something_may_take_its_events_first() {
    let heard = Rc::new(RefCell::new(String::new()));
    let note = |c: char| {
        let heard = heard.clone();
        move |_: &El, e: &Event| {
            if matches!(e, Event::KeyDown { .. }) {
                heard.borrow_mut().push(c);
            }
            c == 'b' && matches!(e, Event::KeyDown { key: Key::ESCAPE, .. })
        }
    };
    let inside = block(10.0, 10.0).focusable(true).on(note('d'));
    let root = column(0.0, [column(0.0, [inside.clone()]).on_first(note('b')).on(note('e'))]).on_first(note('a'));
    let host = shown(root, 100.0, 100.0);
    inside.focus();
    host.key_down(Key::HOME, NONE, false);
    host.key_down(Key::ESCAPE, NONE, false);
    assert_eq!(*heard.borrow(), "abdeab");
}

#[test]
fn a_press_that_is_called_off_does_not_count() {
    let (count, press) = counter();
    let e = block(10.0, 10.0).on_click(press);
    let host = shown(e.clone(), 100.0, 100.0);
    let at = pt(5.0, 5.0);
    host.pointer_down(at, Button::Left, 1, NONE);
    e.cancel_press();
    assert!(!e.is_pressed());
    host.pointer_up(at, Button::Left, NONE);
    assert_eq!(count.get(), 0);
    host.key_down(Key::SPACE, NONE, false);
    e.cancel_press();
    host.key_up(Key::SPACE, NONE);
    advance(Duration::from_millis(50));
    assert_eq!(count.get(), 0);
    click(&host, at);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_tip_comes_when_the_pointer_rests_and_goes_with_it() {
    let e = block(10.0, 10.0).tip(|| block(40.0, 20.0).id("card"));
    let host = shown(e, 100.0, 100.0);
    host.pointer_moved(pt(5.0, 5.0), NONE);
    advance(Duration::from_millis(900));
    assert!(host.tip().is_none());
    host.pointer_moved(pt(6.0, 5.0), NONE);
    advance(Duration::from_millis(200));
    assert_eq!(host.tip().map(|t| t.size()), Some(Size::new(40.0, 20.0)));
    host.pointer_moved(pt(50.0, 50.0), NONE);
    assert!(host.tip().is_none());
    host.pointer_moved(pt(5.0, 5.0), NONE);
    click(&host, pt(5.0, 5.0));
    advance(Duration::from_secs(3));
    assert!(host.tip().is_none());
}

#[test]
fn an_even_grid_gives_every_child_the_room_of_the_largest() {
    let cell = |w: f64, h: f64| drawing(Size::new(w, h), |_, _| {});
    let hidden = cell(300.0, 5.0);
    hidden.show(false);
    let all = uniform(2, [cell(20.0, 10.0), hidden, cell(50.0, 30.0), cell(5.0, 5.0)]).place(Place::Start, Place::Start);
    let host = Host::off_screen(layers([all.clone()]), Size::new(400.0, 300.0), 1.0);
    host.lay_out();
    assert_eq!(all.size(), Size::new(100.0, 60.0));
    let places: Vec<_> = all.children().iter().map(El::rect).collect();
    assert_eq!((places[0], places[2], places[3]), (rect(0.0, 0.0, 50.0, 30.0), rect(50.0, 0.0, 50.0, 30.0), rect(0.0, 30.0, 50.0, 30.0)));
}

#[test]
fn what_is_cut_away_is_neither_seen_nor_clicked() {
    let el = drawing(Size::new(40.0, 40.0), |el, canvas| canvas.fill_rect(Rect::at(pt(0.0, 0.0), el.size()), Color::WHITE));
    let el = el.place(Place::Start, Place::Start).on_click(|| {});
    let round = Path::ellipse(pt(20.0, 20.0), 20.0, 20.0);
    el.set_cut(Some(round.shared(&Path::rect(rect(0.0, 0.0, 40.0, 20.0)))));
    let host = Host::off_screen(layers([el.clone()]), Size::new(40.0, 40.0), 1.0);
    host.lay_out();
    let seen = host.snapshot().unwrap().to_image();
    let alpha = |x: usize, y: usize| seen.pixels()[(y * 40 + x) * 4 + 3];
    assert_eq!((alpha(20, 10), alpha(1, 1), alpha(20, 30)), (255, 0, 0));
    host.pointer_moved(pt(20.0, 10.0), Mods::default());
    assert!(el.is_hovered());
    host.pointer_moved(pt(20.0, 30.0), Mods::default());
    assert!(!el.is_hovered());
}

#[test]
fn a_box_of_one_line_slides_instead_of_wrapping() {
    let e = input(Font { family: "Segoe UI".into(), size: 14.0, weight: 400, italic: false }, Color::rgb(255, 92, 0));
    let widget = e.widget::<Input>().unwrap();
    widget.keep_to_one_line();
    let host = Host::off_screen(layers([e.clone().width(80.0).place(Place::Start, Place::Start)]), Size::new(200.0, 100.0), 1.0);
    host.lay_out();
    let one = e.size().h;
    widget.set_text(&e, "words that are much longer than the box they are in");
    host.lay_out();
    assert_eq!(e.size(), Size::new(80.0, one));
    assert!(widget.is_on_last_line());
    // The end is in view, so a click near the right edge lands near the end of the text.
    host.pointer_down(e.to_window().apply(pt(78.0, 5.0)), Button::Left, 1, Mods::default());
    host.pointer_up(e.to_window().apply(pt(78.0, 5.0)), Button::Left, Mods::default());
    host.text("!");
    assert!(widget.text().find('!').unwrap() > 45, "{}", widget.text());
}

#[test]
fn letting_go_of_a_button_is_not_a_tap_on_what_it_is_in() {
    let taps = Rc::new(Cell::new(0));
    let (to, button) = (taps.clone(), block(20.0, 20.0).on_click(|| {}).place(Place::Start, Place::Start));
    let row = card(Some(Color::WHITE.into()), None, 0.0, edges(0.0, 0.0, 0.0, 0.0), button).on(move |_, event| {
        if matches!(event, Event::Up { .. }) {
            to.set(to.get() + 1);
        }
        false
    });
    let host = Host::off_screen(row, Size::new(100.0, 100.0), 1.0);
    host.lay_out();
    for (at, expected) in [(pt(10.0, 10.0), 0), (pt(60.0, 60.0), 1)] {
        host.pointer_down(at, Button::Left, 1, Mods::default());
        host.pointer_up(at, Button::Left, Mods::default());
        assert_eq!(taps.get(), expected);
    }
}
