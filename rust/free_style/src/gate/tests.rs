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
        ("press ctrl+v", "Allow"),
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
