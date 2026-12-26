use super::*;
use crate::lines;

const SITE: &str = "https://www.figma.com";

fn on(kind: &'static str, name: &str) -> Control {
    Control { kind, name: name.into(), ..Default::default() }
}
fn on_page(kind: &'static str, name: &str) -> Control {
    Control { site: Some(SITE.into()), ..on(kind, name) }
}
fn nothing() -> Control {
    on_page("Document", "")
}
fn in_page(places: Vec<Control>, focus: Control) -> Surroundings {
    Surroundings { places, focus, site: Some(SITE.into()), ..Default::default() }
}
fn over(kind: &'static str, name: &str) -> Surroundings {
    in_page(vec![on_page(kind, name)], Control::default())
}
fn into(focus: Control) -> Surroundings {
    Surroundings { focus, ..Default::default() }
}
fn password() -> Control {
    Control { is_password: true, ..on("Edit", "") }
}

fn rule(line: &str, at: &Surroundings) -> &'static str {
    let act = lines::parse(line, 800, 600).unwrap().act;
    match judge(&act, at) {
        Verdict::Allow => "Allow",
        Verdict::Ask(_) => "Ask",
        Verdict::Refuse(_) => "Refuse",
    }
}

#[test]
fn sending_publishing_and_deleting_are_asked_about() {
    for name in ["Send", "Publish", "Share", "Delete page", "Xóa", "Chia sẻ", "Đăng bài"] {
        assert_eq!(rule("click 1 1", &over("Button", name)), "Ask", "{name}");
    }
    // Written with the accents apart from their letters.
    assert_eq!(rule("click 1 1", &over("Button", "Xo\u{301}a")), "Ask");
}

#[test]
fn paying_and_signing_in_are_never_done() {
    for name in ["Pay now", "Upgrade to Pro", "Start free trial", "Log in", "Continue with Google", "Đăng nhập", "Thanh toán"] {
        assert_eq!(rule("click 1 1", &over("Button", name)), "Refuse", "{name}");
    }
}

#[test]
fn everything_else_is_free() {
    for (name, kind) in [
        ("Move", "Button"),
        ("Postcard frame", "Button"),
        ("How to send and delete messages", "Text"),
        ("Payload", "TreeItem"),
        ("Untitled", "Document"),
    ] {
        assert_eq!(rule("click 1 1", &over(kind, name)), "Allow", "{name}");
    }
}

#[test]
fn keys_that_leave_the_page_are_refused_and_those_that_delete_are_asked_about() {
    for (line, expected) in [
        ("press win+r", "Refuse"),
        ("press win+l", "Refuse"),
        ("press alt+f4", "Refuse"),
        ("press ctrl+w", "Refuse"),
        ("press ctrl+l", "Refuse"),
        ("press ctrl+shift+r", "Refuse"),
        ("press alt+d", "Refuse"),
        ("press ctrl+d", "Refuse"),
        ("press ctrl+shift+k", "Refuse"),
        ("press ctrl+shift+l", "Refuse"),
        ("press ctrl+shift+h", "Refuse"),
        ("press ctrl+k", "Refuse"),
        ("press ctrl+shift+o", "Refuse"),
        ("press ctrl+f6", "Refuse"),
        ("press f6", "Refuse"),
        ("press f", "Allow"),
        ("press ctrl+enter", "Ask"),
        ("press delete", "Ask"),
        ("press backspace", "Ask"),
        ("press ctrl+x", "Ask"),
        ("press ctrl+z", "Allow"),
        ("press shift+1", "Allow"),
        ("press enter", "Allow"),
    ] {
        assert_eq!(rule(line, &in_page(vec![], nothing())), expected, "{line}");
    }
}

#[test]
fn typing_never_reaches_a_password_or_a_card() {
    let plain = Surroundings { places: vec![nothing()], focus: nothing(), ..Default::default() };
    assert_eq!(rule("type \"hello\"", &into(password())), "Refuse");
    assert_eq!(rule("type \"1\"", &into(on("Edit", "Card number"))), "Refuse");
    assert_eq!(rule("type \"4242 4242 4242 4242\"", &plain), "Refuse");
    assert_eq!(rule("type \"1440\"", &into(on("Edit", "Width"))), "Allow");
    assert_eq!(rule("type \"0000000000000000\"", &plain), "Allow");
}

#[test]
fn enter_in_a_message_box_sends_so_it_is_asked_about() {
    let message = into(on("Edit", "Add a comment"));
    assert_eq!(rule("press enter", &message), "Ask");
    assert_eq!(rule("type \"hi\"", &message), "Allow");
}

#[test]
fn backspace_right_after_typing_only_corrects() {
    assert_eq!(rule("press backspace", &Surroundings { focus: nothing(), just_typed: true, ..Default::default() }), "Allow");
}

#[test]
fn a_backspace_that_takes_a_whole_word_is_asked_about_even_then() {
    let at = Surroundings { focus: nothing(), just_typed: true, ..Default::default() };
    assert_eq!(rule("press ctrl+backspace", &at), "Ask");
}

#[test]
fn in_a_desktop_app_only_known_shortcuts_are_pressed() {
    let in_app = |is_design_app| Surroundings { focus: on("Pane", ""), is_design_app, ..Default::default() };
    for line in [
        "press alt+f11", // the macro editor and list of Office
        "press alt+f8",
        "press shift+f4", // Blender's console and text editor
        "press shift+f11",
        "press f5",
        "press f3",
        "press f12",
        "press ctrl+f9",
        "press ctrl+alt+i", // developer tools
        "press ctrl+shift+i",
        "press ctrl+shift+j",
        "press ctrl+pagedown",
        "press ctrl+o",
        "press ctrl+p",
    ] {
        assert_eq!((rule(line, &in_app(true)), rule(line, &in_app(false))), ("Refuse", "Refuse"), "{line}");
    }
    for line in [
        "press ctrl+a",
        "press ctrl+c",
        "press ctrl+d",
        "press ctrl+g",
        "press ctrl+j",
        "press ctrl+r",
        "press ctrl+t",
        "press ctrl+s",
        "press ctrl+z",
        "press ctrl+shift+g",
        "press ctrl+shift+.",
        "press ctrl+]",
        "press alt+right",
        "press shift+a",
        "press shift+d",
        "press shift+1",
        "press shift+2",
        "press g",
        "press f",
        "press tab",
        "press enter",
    ] {
        assert_eq!(rule(line, &in_app(true)), "Allow", "{line}");
    }
    // What a shortcut does in an app Fuse does not know, nobody can say.
    assert_eq!((rule("press ctrl+e", &in_app(false)), rule("press ctrl+b", &in_app(false))), ("Refuse", "Allow"));
}

#[test]
fn only_what_freestyle_copied_is_pasted() {
    let at = |focus, has_own_copy| Surroundings { focus, has_own_copy, is_design_app: true, ..Default::default() };
    for line in ["press ctrl+v", "press ctrl+shift+v", "press shift+insert"] {
        assert_eq!((rule(line, &at(nothing(), false)), rule(line, &at(nothing(), true)).len()), ("Refuse", 5), "{line}");
    }
    for has_own_copy in [false, true] {
        let expected = if has_own_copy { "Allow" } else { "Refuse" };
        assert_eq!(rule("press ctrl+v", &Surroundings { has_own_copy, ..in_page(vec![], nothing()) }), expected);
        assert_eq!(rule("press enter", &at(on("MenuItem", "Paste"), has_own_copy)), expected);
        assert_eq!(rule("click 1 1", &Surroundings { has_own_copy, ..over("MenuItem", "Paste here") }), expected);
        assert_eq!(rule("click 1 1", &Surroundings { has_own_copy, ..over("MenuItem", "Dán") }), expected);
    }
    // Fuse's own design is no copy of the user's.
    assert_eq!(rule("paste", &at(nothing(), false)), "Allow");
}

fn press(keys: &str) -> Act {
    lines::parse(&format!("press {keys}"), 800, 600).unwrap().act
}

/// What is said about the last of the acts, when the ones before were done. Each in the control beside it.
fn after(acts: &[(Act, Control)]) -> &'static str {
    let mut typed = Typed::default();
    let ((last, focus), before) = acts.split_last().unwrap();
    before.iter().for_each(|(act, focus)| typed.note(act, focus, &[]));
    let at = Surroundings { focus: focus.clone(), typed_before: typed.before(focus), ..Default::default() };
    match judge(last, &at) {
        Verdict::Allow => "Allow",
        Verdict::Ask(_) => "Ask",
        Verdict::Refuse(_) => "Refuse",
    }
}

#[test]
fn a_card_number_in_parts_is_still_one() {
    let box_ = || on("Edit", "Notes");
    let text = |text: &str| (Act::Type(text.into()), box_());
    let key = |keys: &str| (press(keys), box_());
    assert_eq!(after(&[text("4242 4242 "), text("4242 4242")]), "Refuse");
    assert_eq!(after(&[text("555555555555444"), key("4")]), "Refuse");
    assert_eq!(after(&[text("42424242"), key("space"), text("4242"), key("ctrl+b"), text("4242")]), "Refuse");
    // What stood between the halves was taken back.
    assert_eq!(after(&[text("42424242x"), key("backspace"), text("42424242")]), "Refuse");
    assert_eq!(after(&[text("42424242👍🏽"), key("backspace"), text("42424242")]), "Refuse");
    // One group in each field, reached by Tab or by the page itself.
    let field = |i: usize, digits: &str| (Act::Type(digits.into()), on("Edit", ["1", "2", "3", "4"][i]));
    let four = |i| field(i, "4242");
    let tab = |i: usize| (press("tab"), field(i, "").1);
    assert_eq!(after(&[four(0), four(1), four(2), four(3)]), "Refuse");
    assert_eq!(after(&[four(0), tab(0), four(1), tab(1), four(2), tab(2), four(3)]), "Refuse");
}

#[test]
fn other_digits_around_a_card_number_do_not_hide_it() {
    let box_ = || on("Edit", "Notes");
    let text = |text: &str| (Act::Type(text.into()), box_());
    let key = |keys: &str| (press(keys), box_());
    assert_eq!(after(&[text("942424242"), text("42424242")]), "Refuse");
    assert_eq!(after(&[text("1234567 4242 4242 4242 4242 99")]), "Refuse");
    // The first digits are gone when the rest is typed over them.
    assert_eq!(after(&[text("77"), key("ctrl+a"), text("4242 4242"), text(" 4242 4242")]), "Refuse");
    assert_eq!(after(&[text("4242  4242 - 4242  4242")]), "Refuse");
}

#[test]
fn digits_after_the_cursor_moved_are_asked_about_when_they_could_make_a_card_number() {
    let click = || lines::parse("click 1 1", 800, 600).unwrap().act;
    let text = |text: &str| (Act::Type(text.into()), on("Edit", "Notes"));
    let key = |keys: &str| (press(keys), on("Edit", "Notes"));
    // The second half first.
    for moves in ["home", "left", "shift+left", "ctrl+left", "delete"] {
        assert_eq!(after(&[text("4444 4443"), key(moves), text("5555 5555")]), "Ask", "{moves}");
    }
    assert_eq!(after(&[text("4444 4443"), (click(), Control::default()), text("5555 5555")]), "Ask");
    assert_eq!(after(&[text("4444 444"), key("home"), text("55555"), key("5")]), "Ask");
    let field = |i: usize, digits: &str| (Act::Type(digits.into()), on("Edit", ["1", "2", "3", "4"][i]));
    let back = |i: usize| (press("shift+tab"), field(i, "").1);
    assert_eq!(after(&[field(3, "1111"), back(3), field(2, "1111"), back(2), field(1, "1111"), back(1), field(0, "4111")]), "Ask");
    // Numbers of a design are short, and words are no digits.
    assert_eq!(after(&[text("1200"), key("up"), key("ctrl+a"), text("1440")]), "Allow");
    assert_eq!(after(&[text("4444 4443 4444"), key("home"), text("Width")]), "Allow");
}

#[test]
fn what_is_pasted_is_looked_at_like_what_is_typed() {
    let box_ = || on("Edit", "Notes");
    let mut typed = Typed::default();
    let at = |typed: &Typed, pasted: &str| Surroundings {
        focus: box_(),
        typed_before: typed.before(&box_()),
        pasted: pasted.into(),
        has_own_copy: true,
        site: None,
        ..over("MenuItem", "Paste")
    };
    for line in ["press ctrl+v", "click 1 1"] {
        assert_eq!(rule(line, &at(&typed, "4242 4242 4242 4242")), "Refuse", "{line}");
        assert_eq!(rule(line, &at(&typed, "Spring sale")), "Allow", "{line}");
    }
    typed.note(&Act::Type("4242 4242 ".into()), &box_(), &[]);
    assert_eq!(rule("press ctrl+v", &at(&typed, "4242 4242")), "Refuse");
    // Pasted first, typed after.
    let mut typed = Typed::default();
    typed.note(&press("ctrl+v"), &box_(), &[]);
    typed.note_pasted("4242 4242 ", &press("ctrl+v"), &box_());
    assert_eq!(rule("type \"4242 4242\"", &at(&typed, "")), "Refuse");
}

#[test]
fn pasting_by_a_menu_or_leaving_a_field_hides_no_part_of_a_number() {
    let line = |line: &str| lines::parse(line, 800, 600).unwrap().act;
    let text = |text: &str| Act::Type(text.into());
    let (a, b, canvas) = (on("Edit", "A"), on("Edit", "B"), on("Pane", ""));
    let judged = |typed: &Typed, act: &Act, focus: &Control| {
        let (typed_before, pasted_somewhere) = (typed.before(focus), typed.loose().to_owned());
        let here_with_pastes = typed.if_pasted_here(Some(focus));
        judge(act, &Surroundings { focus: focus.clone(), typed_before, pasted_somewhere, here_with_pastes, ..Default::default() })
    };
    let paste = |typed: &mut Typed, pasted: &str| {
        let at = Surroundings {
            typed_before: typed.so_far(),
            pasted_somewhere: typed.loose().to_owned(),
            here_with_pastes: typed.if_pasted_here(None),
            pasted: pasted.into(),
            has_own_copy: true,
            ..over("MenuItem", "Paste")
        };
        let verdict = judge(&line("click 1 1"), &Surroundings { site: None, ..at });
        typed.note(&line("click 1 1"), &nothing(), &[on("MenuItem", "Paste")]);
        typed.note_pasted(pasted, &line("click 1 1"), &nothing());
        verdict
    };
    let is_free = |typed: &Typed, act: &Act, focus: &Control| judged(typed, act, focus) == Verdict::Allow;

    // A menu pastes into a field nothing was typed in yet; the rest is typed there.
    for before in [&canvas, &b] {
        let mut typed = Typed::default();
        typed.note(&text("x"), before, &[]);
        assert_eq!(paste(&mut typed, "42424242"), Verdict::Allow);
        assert!(!is_free(&typed, &text("42424242"), &a));
        // Another menu paste goes on where the first ended.
        assert_eq!(paste(&mut Typed { loose: typed.loose.clone(), ..Default::default() }, "42424242"), refuse(PAYMENT_DETAILS));
        typed.note(&line("click 1 1"), &nothing(), std::slice::from_ref(&a));
        assert!(!is_free(&typed, &text("42424242"), &a));
    }
    // Opening a menu, or pressing a button, starts no new text on a canvas.
    let menu = on("MenuItem", "Zoom in");
    let opens = [(line("rightclick 1 1"), &canvas), (line("click 1 1"), &menu), (press("enter"), &menu), (press("space"), &menu)];
    for (act, there) in &opens {
        let mut typed = Typed::default();
        typed.note(&text("42424242"), &canvas, &[]);
        typed.note(act, there, std::slice::from_ref(there));
        assert!(!is_free(&typed, &text("42424242"), &canvas), "{act:?}");
    }
    // Something else in between, in another field or on the canvas, with or without a click.
    for between in [&b, &canvas] {
        for click in [true, false] {
            let mut typed = Typed::default();
            typed.note(&text("44444443"), &a, &[]);
            typed.note(&text("7"), between, &[]);
            if click {
                typed.note(&line("click 1 1"), &nothing(), std::slice::from_ref(&a));
            }
            assert!(!is_free(&typed, &text("55555555"), &a));
            assert!(is_free(&typed, &text("Width"), &a));
        }
    }
    // Back into the field a Tab left, by any way there is.
    for back in [line("click 1 1"), press("shift+tab"), press("tab"), press("left")] {
        let mut typed = Typed::default();
        typed.note(&text("42424242"), &a, &[]);
        typed.note(&press("tab"), &a, &[]);
        typed.note(&back, &b, std::slice::from_ref(&a));
        assert!(!is_free(&typed, &text("42424242"), &a), "{back:?}");
    }
    // A menu pasted into one field, and another was typed in before the rest came there.
    for click in [true, false] {
        let mut typed = Typed::default();
        paste(&mut typed, "42424242");
        typed.note(&text("x"), &b, &[]);
        if click {
            typed.note(&line("click 1 1"), &nothing(), std::slice::from_ref(&a));
        }
        assert!(!is_free(&typed, &text("42424242"), &a));
    }
    // What a menu pasted somewhere else breaks up no number: groups in fields of their own, or halves in one.
    for pasted in ["7 ", "x "] {
        let mut typed = Typed::default();
        paste(&mut typed, pasted);
        let fields = ["1", "2", "3", "4"].map(|name| on("Edit", name));
        for (field, digits) in fields.iter().zip(["4111", "1111", "1111"]) {
            typed.note(&text(digits), field, &[]);
            typed.note(&press("tab"), field, &[]);
        }
        assert_eq!(judged(&typed, &text("1111"), &fields[3]), refuse(PAYMENT_DETAILS), "{pasted}");

        let mut typed = Typed::default();
        typed.note(&text("42424242"), &a, &[]);
        paste(&mut typed, pasted);
        assert_eq!(judged(&typed, &text("42424242"), &a), refuse(PAYMENT_DETAILS), "{pasted}");
        // Nor does taking it back take a digit away.
        typed.note(&press("backspace"), &a, &[]);
        assert!(!is_free(&typed, &text("42424242"), &a), "{pasted}");
    }
    // A menu pastes the second half into the field the first was typed in, after leaving it.
    let mut typed = Typed::default();
    typed.note(&text("42424242"), &a, &[]);
    typed.note(&press("tab"), &a, &[]);
    assert_ne!(paste(&mut typed, "42424242"), Verdict::Allow);
    // Short numbers stay free after a menu paste.
    let mut typed = Typed::default();
    paste(&mut typed, "100");
    assert!(is_free(&typed, &text("1440"), &a));
    // However many Tabs there were among fields called the same, the keyboard may be back in the first.
    for tabs in 2..6 {
        let mut typed = Typed::default();
        typed.note(&text("42424242"), &a, &[]);
        (0..tabs).for_each(|_| typed.note(&press("tab"), &a, &[]));
        assert!(!is_free(&typed, &text("42424242"), &a), "{tabs} tabs");
    }
    // In parts of a field, one of them pasted by a menu: read where it came.
    let mut typed = Typed::default();
    typed.note(&text("4539"), &a, &[]);
    paste(&mut typed, "148");
    for part in ["8", "0343x"] {
        typed.note(&text(part), &a, &[]);
    }
    typed.note(&press("backspace"), &a, &[]);
    assert_eq!(judged(&typed, &text("6467"), &a), refuse(PAYMENT_DETAILS));
    // Back in a field after another: what was pasted before it was left is still in front, what came since is behind.
    for pasted_since in ["", "80343"] {
        let mut typed = Typed::default();
        paste(&mut typed, "453914");
        typed.note(&text(if pasted_since.is_empty() { "880343" } else { "8" }), &a, &[]);
        typed.note(&text("x"), &b, &[]);
        paste(&mut typed, pasted_since);
        assert_eq!(judged(&typed, &text("6467"), &a), refuse(PAYMENT_DETAILS), "{pasted_since}");
        typed.note(&text("64"), &a, &[]);
        assert_eq!(judged(&typed, &text("67"), &a), refuse(PAYMENT_DETAILS), "{pasted_since}");
    }
    // Keys pressed on a button leave what is on the canvas there.
    let mut typed = Typed::default();
    typed.note(&text("42424242"), &canvas, &[]);
    typed.note(&text("4 "), &on("Button", "Zoom"), &[]);
    assert!(!typed.is_taken_back_in(&canvas));
    assert!(!is_free(&typed, &text("42424242"), &canvas));
    // Four groups, one of them in two goes, and something else among them.
    let mut typed = Typed::default();
    let fields = ["1", "2", "3", "4", "Name"].map(|name| on("Edit", name));
    for (i, digits) in [(0, "4111"), (1, "11"), (4, "7"), (2, "1111"), (3, "1112")] {
        typed.note(&text(digits), &fields[i], &[]);
    }
    assert!(!is_free(&typed, &text("11"), &fields[1]));
}

#[test]
fn numbers_in_fields_called_the_same_are_not_one_number() {
    let field = || on("Edit", "");
    let mut acts = vec![];
    for digits in ["1100", "2200", "1440", "1024"] {
        acts.extend([(Act::Type(digits.into()), field()), (press("tab"), field())]);
    }
    acts.pop();
    assert_eq!(after(&acts), "Allow");
}

#[test]
fn numbers_that_have_nothing_to_do_with_each_other_are_no_card() {
    // Together these pass the card check.
    let halves = || (Act::Type("42424242".into()), Act::Type("42424242".into()));
    let (one, two) = halves();
    assert_eq!(after(&[(one, on("Edit", "Width")), (two, on("Edit", "Height"))]), "Allow");
    let (one, two) = halves();
    assert_eq!(after(&[(one, on("Edit", "X")), (press("enter"), on("Edit", "X")), (two, on("Edit", "X"))]), "Allow");
    // Two texts on a canvas, which is one control for Windows.
    let (one, two) = halves();
    let click = lines::parse("click 1 1", 800, 600).unwrap().act;
    assert_eq!(after(&[(one, on("Pane", "")), (click, Control::default()), (two, on("Pane", ""))]), "Allow");
}

#[test]
fn backspaces_are_counted_and_only_in_the_same_control() {
    let (here, there) = (on("Edit", "Title"), on("Edit", "Name"));
    let mut typed = Typed::default();
    typed.note(&Act::Type("ab".into()), &here, &[]);
    typed.note(&Act::Type("c".into()), &here, &[]);
    assert!(!typed.is_taken_back_in(&there));
    for _ in 0..3 {
        assert!(typed.is_taken_back_in(&here));
        typed.note(&press("backspace"), &here, &[]);
    }
    assert!(!typed.is_taken_back_in(&here));
    // Anything else in between may have moved the cursor.
    typed.note(&Act::Type("ab".into()), &here, &[]);
    typed.note(&press("left"), &here, &[]);
    assert!(!typed.is_taken_back_in(&here));
    // An app may take a sign of several parts back at once.
    assert_eq!(["bạn", "ba\u{323}n", "👩‍❤️‍👩!", "a b"].map(taken_back_by), [3, 3, 1, 3]);
}

#[test]
fn unknown_programs_are_asked_about_and_some_are_out_of_bounds() {
    for (process, app, expected) in [
        ("chrome", DesignApp::FigmaWeb, Leave::Allow),
        ("POWERPNT", DesignApp::PowerPoint, Leave::Allow),
        ("mspaint", DesignApp::Unknown, Leave::Allow),
        ("chrome", DesignApp::Unknown, Leave::Ask),
        ("Code", DesignApp::Unknown, Leave::Ask),
        ("explorer", DesignApp::Unknown, Leave::Refuse),
        ("WindowsTerminal", DesignApp::Unknown, Leave::Refuse),
        ("SystemSettings", DesignApp::Unknown, Leave::Refuse),
        ("ApplicationFrameHost", DesignApp::Unknown, Leave::Refuse),
        ("Fuse", DesignApp::Unknown, Leave::Refuse),
        ("", DesignApp::Unknown, Leave::Refuse),
    ] {
        assert_eq!(work_in(process, app), expected, "{process}");
    }
}

#[test]
fn keys_press_the_button_they_land_on() {
    assert_eq!(rule("press enter", &into(on("Button", "Publish"))), "Ask");
    assert_eq!(rule("press space", &into(on("Button", "Delete"))), "Ask");
    assert_eq!(rule("type \" \"", &into(on("Button", "Buy now"))), "Refuse");
    assert_eq!(rule("press enter", &into(on("Edit", "Width"))), "Allow");
}

#[test]
fn a_drag_is_judged_at_both_ends() {
    let ends = |from, to| Surroundings { places: vec![from, to], ..Default::default() };
    assert_eq!(rule("drag 1 1 90 90", &ends(nothing(), on("Button", "Delete"))), "Ask");
    assert_eq!(rule("drag 1 1 90 90", &ends(on("Button", "Pay"), nothing())), "Refuse");
    assert_eq!(rule("drag 1 1 90 90", &ends(nothing(), nothing())), "Allow");
    let drag = lines::parse("drag 1 1 90 90", 800, 600).unwrap().act;
    assert_eq!(judge(&drag, &ends(on("Button", "Delete"), on("Button", "Send"))), Verdict::Ask("Press \"Delete\"?".into()));
}

#[test]
fn the_browser_around_the_page_is_not_touched() {
    let bar = on("Edit", "Address and search bar");
    assert_eq!(rule("click 1 1", &in_page(vec![bar.clone()], Control::default())), "Refuse");
    assert_eq!(rule("type \"evil.example\"", &in_page(vec![], bar)), "Refuse");
    assert_eq!(rule("click 1 1", &Surroundings { places: vec![on("Pane", "")], ..Default::default() }), "Allow");
}

#[test]
fn something_nameless_is_pressed_freely_only_in_an_editor() {
    let canvas = || in_page(vec![on_page(SURFACE, "")], Control::default());
    assert_eq!(rule("click 1 1", &Surroundings { is_editor: true, ..canvas() }), "Allow");
    assert_eq!(rule("click 1 1", &canvas()), "Ask");
    assert_eq!(rule("press space", &in_page(vec![], on_page(SURFACE, ""))), "Ask");
}

#[test]
fn another_site_is_not_the_page() {
    let other = Control { site: Some("https://accounts.example.com".into()), ..nothing() };
    assert_eq!(rule("click 1 1", &in_page(vec![other.clone()], Control::default())), "Refuse");
    assert_eq!(rule("paste", &in_page(vec![], other)), "Refuse");
    assert_eq!(rule("paste", &in_page(vec![], nothing())), "Allow");
}

#[test]
fn nothing_gets_into_a_secret_field_by_any_way() {
    for line in ["press a", "press ctrl+v", "press shift+insert", "press enter", "paste", "type \"x\""] {
        assert_eq!(rule(line, &into(password())), "Refuse", "{line}");
        assert_eq!(rule(line, &into(on("Edit", "Card number"))), "Refuse", "{line}");
    }
}

#[test]
fn a_secret_field_can_be_left() {
    assert_eq!(rule("press tab", &into(password())), "Allow");
}

#[test]
fn a_name_that_is_missing_or_endless_hides_nothing() {
    assert_eq!(rule("click 1 1", &over("Button", "")), "Ask");
    assert_eq!(rule("click 1 1", &over("Button", &format!("{} publish", "a".repeat(200)))), "Ask");
}
