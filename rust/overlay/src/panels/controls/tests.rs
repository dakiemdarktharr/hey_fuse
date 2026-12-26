use super::*;

const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };

fn shown(el: El) -> Rc<Host> {
    stop_the_clock();
    let host = Host::off_screen(layers([el.ink(Some(ink::PAPER)).place(Place::Start, Place::Start)]), Size::new(400.0, 300.0), 1.0);
    host.lay_out();
    host
}
fn click(host: &Host, at: Point) {
    host.pointer_down(at, Button::Left, 1, NONE);
    host.pointer_up(at, Button::Left, NONE);
}

#[test]
fn a_paused_button_is_deaf_and_keeps_the_keyboard() {
    let count = Rc::new(Cell::new(0));
    let c = count.clone();
    let button = PaperButton::new(Look::Main, "Fix 2 issues", move || c.set(c.get() + 1));
    let host = shown(button.el.clone());
    button.el.focus();
    let at = pt(20.0, 18.0);
    // Pressed for the old, let go long after the new came.
    host.pointer_down(at, Button::Left, 1, NONE);
    button.pause();
    advance(PAUSE + Duration::from_millis(100));
    host.pointer_up(at, Button::Left, NONE);
    assert_eq!(count.get(), 0);

    button.pause();
    click(&host, at);
    host.key_down(Key::ENTER, NONE, false);
    button.el.press();
    assert_eq!((count.get(), button.el.get_opacity(), button.el.is_focused()), (0, 0.4, true));
    advance(PAUSE + Duration::from_millis(100));
    click(&host, at);
    assert_eq!((count.get(), button.el.get_opacity()), (1, 1.0));
}

#[test]
fn a_button_says_something_for_a_moment_and_goes_back_to_its_own_words() {
    let button = PaperButton::with_self(Look::Swatch, "#FF5C00", |b| b.say("Copied"));
    let _host = shown(button.el.clone());
    button.el.press();
    assert_eq!(button.text(), "Copied");
    advance(SAY - Duration::from_millis(200));
    // Said again, it lasts from then, and its own words are still the first ones.
    button.el.press();
    advance(SAY - Duration::from_millis(200));
    assert_eq!(button.text(), "Copied");
    advance(Duration::from_millis(400));
    assert_eq!((button.text(), &*button.el.get_name()), ("#FF5C00".to_owned(), "#FF5C00"));
}

#[test]
fn only_marks_that_are_closed_change_the_letters() {
    let runs = |said: &str| {
        let (plain, runs) = read_marks(said);
        let units: Vec<u16> = plain.encode_utf16().collect();
        let marked: Vec<_> = runs
            .iter()
            .map(|r| (String::from_utf16_lossy(&units[r.range.start as usize..r.range.end as usize]), r.weight.is_some()))
            .collect();
        (plain, marked)
    };
    assert_eq!(runs("Đặt **lề 🎨** là `8px`."), ("Đặt lề 🎨 là 8px.".into(), vec![("lề 🎨".into(), true), ("8px".into(), false)]));
    for open in ["a **b", "a `b", "****", "2 * 3 ** 4", ""] {
        assert_eq!(runs(open), (open.to_owned(), vec![]));
    }
}

#[test]
fn a_check_turns_with_a_click_and_with_space_and_wraps_its_words() {
    let told = Rc::new(RefCell::new(vec![]));
    let t = told.clone();
    let check = PaperCheck::new("Share anonymous usage stats so the beta gets better sooner", true, move |on| t.borrow_mut().push(on));
    let one = check.el.measure(Size::new(1000.0, 1000.0));
    let two = check.el.measure(Size::new(200.0, 1000.0));
    assert!(two.h > one.h && two.w <= 200.0, "{one:?} {two:?}");
    let host = shown(check.el.clone());
    click(&host, pt(8.0, 12.0));
    host.key_down(Key::SPACE, NONE, false);
    host.key_up(Key::SPACE, NONE);
    advance(Duration::from_millis(20));
    check.set_on(true);
    assert_eq!(*told.borrow(), [false, true]);
}

#[test]
fn a_box_shows_its_hint_only_while_empty_and_takes_the_keyboard_from_a_click_on_its_edge() {
    let field = iron_input("Ask or type a command", 13.0).most(60.0);
    let host = shown(field.el.clone().width(200.0));
    let hint = field.el.descendants().into_iter().find(|e| said(e).is_some()).unwrap();
    click(&host, pt(3.0, 3.0));
    assert!(field.input.is_focused());
    host.text("một");
    assert_eq!((field.text().as_str(), hint.get_visibility()), ("một", Visibility::Hidden));
    field.set_text("");
    assert_eq!(hint.get_visibility(), Visibility::Visible);
    field.set_text(&"nhiều chữ hơn một dòng ".repeat(20));
    host.lay_out();
    assert_eq!(field.el.size().h, 63.0);
}

#[test]
fn every_look_draws() {
    for look in [Look::Main, Look::Quiet, Look::Tab, Look::Close, Look::Chip, Look::Send, Look::Swatch, Look::Minimize] {
        let button = PaperButton::new(look, "Undo", || ());
        let host = shown(button.el.clone());
        for step in 0..4 {
            match step {
                0 => host.pointer_moved(pt(12.0, 14.0), NONE),
                1 => button.set_selected(true),
                2 => host.pointer_down(pt(12.0, 14.0), Button::Left, 1, NONE),
                _ => button.el.set_enabled(false),
            }
            let picture = host.snapshot().unwrap();
            assert!(picture.pixels().iter().any(|p| *p != 0), "{look:?} {step}");
        }
    }
}
