use std::cell::RefCell;
use std::collections::BTreeMap;

use fuse_contracts::PixelRect;

use super::*;
use crate::panels::controls::said;

type Log = Rc<RefCell<Vec<String>>>;

fn act(log: &Log, word: &'static str) -> Act {
    let log = log.clone();
    Rc::new(move || log.borrow_mut().push(word.into()))
}
fn shown(panel: &PanelView) -> Rc<Host> {
    stop_the_clock();
    let host = Host::off_screen(layers([panel.el.clone().place(Place::Start, Place::Start)]), Size::new(560.0, 800.0), 1.0);
    host.lay_out();
    host
}
fn words_of(panel: &PanelView) -> String {
    panel.el.descendants().iter().filter(|e| e.is_shown()).filter_map(said).collect::<Vec<_>>().join("|")
}
fn click(host: &Host, at: Point) {
    host.pointer_down(at, Button::Left, 1, Mods::default());
    host.pointer_up(at, Button::Left, Mods::default());
}
fn shot(png: Vec<u8>) -> Screenshot {
    Screenshot { png: png.into(), width: 80, height: 40, screen_bounds: PixelRect { x: 0, y: 0, width: 80, height: 40 } }
}
fn png() -> Vec<u8> {
    Image::new(80, 40, vec![255; 80 * 40 * 4]).encode_png().unwrap()
}

#[test]
fn a_plan_shows_what_will_run_and_not_only_how_it_is_described() {
    let log = Log::default();
    let step = |action: &str, arguments: &[(&str, &str)]| EditStep {
        description: "Tidy up".into(),
        action: action.into(),
        arguments: arguments.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<BTreeMap<_, _>>(),
    };
    let steps = vec![step("delete_shape", &[("shape", "Title\u{202E}x")]), step("made_up", &[("a", "1"), ("shape", "Box")])];
    let edit = EditPlan { summary: String::new(), app: fuse_contracts::DesignApp::PowerPoint, steps };
    let panel = plan(&edit, None, act(&log, "run"), act(&log, "close"), None);
    let _host = shown(&panel);
    let said = words_of(&panel);
    assert!(said.contains("Title\u{FFFD}x") && said.contains("made_up Box  a 1"), "{said}");
    assert_eq!(PaperButton::of(&panel.el.find("RunPlan").unwrap()).unwrap().text(), "Run 2 steps");
    panel.el.find("RunPlan").unwrap().press();
    // While it runs, the cord stands at the steps done and the only button stops it.
    let cord = Cord::new(false, None);
    let running = plan(&edit, Some(1), act(&log, "stop"), act(&log, "close"), Some(cord.clone()));
    let _host = shown(&running);
    assert!(cord.is_measured() && cord.burnt() >= 0.5);
    running.el.find("StopPlan").unwrap().press();
    assert!(running.el.find("Close").is_none() && !words_of(&running).contains("made_up"));
    assert_eq!(*log.borrow(), ["run", "stop"]);
}

#[test]
fn a_picture_that_cannot_be_shown_cannot_be_sent() {
    let answers: Rc<RefCell<Vec<bool>>> = Rc::default();
    let to = answers.clone();
    let good = send_picture(&shot(png()), "Make it **blue**\u{200B}", move |yes| to.borrow_mut().push(yes));
    let _host = shown(&good);
    assert!(good.el.find("PictureToSend").unwrap().is_shown());
    assert_eq!(said(&good.el.find("PromptToSend").unwrap()).unwrap(), "Make it **blue**\u{FFFD}");
    good.el.find("SendPicture").unwrap().press();
    good.el.find("No").unwrap().press();
    let to = answers.clone();
    let broken = send_picture(&shot(png()[..40].to_vec()), "x", move |yes| to.borrow_mut().push(yes));
    let _host = shown(&broken);
    assert!(broken.el.find("SendPicture").is_none());
    broken.close();
    assert_eq!(*answers.borrow(), [true, false, false]);
}

#[test]
fn help_and_errors_go_with_a_click_and_undo_takes_its_own_first() {
    let log = Log::default();
    let help = welcome(&["  ".into(), "No microphone.".into()], act(&log, "close"));
    let host = shown(&help);
    assert_eq!(help.el.size().w, 360.0);
    assert!(words_of(&help).contains("No microphone."));
    click(&host, pt(200.0, 60.0));
    let failed = error("It broke.", Some(act(&log, "undo")), act(&log, "dismiss"));
    let host = shown(&failed);
    let undo = failed.el.find("Undo").unwrap();
    click(&host, undo.to_window().apply(pt(10.0, 10.0)));
    click(&host, failed.el.to_window().apply(pt(100.0, 20.0)));
    assert_eq!(*log.borrow(), ["close", "undo", "dismiss"]);
}

#[test]
fn a_guide_step_is_one_line_with_its_number_and_a_long_one_takes_a_second() {
    let log = Log::default();
    let reply = Reply::new(act(&log, "next"), act(&log, "new"), act(&log, "close"));
    let host = shown(&reply.panel);
    reply.set_step(Some(2));
    reply.next.el.show(true);
    let height = |said: &str| {
        reply.set_text(said);
        host.lay_out();
        reply.text.size().h
    };
    assert!((10.0..25.0).contains(&height("Open the Design tab.")));
    assert!(
        (30.0..90.0)
            .contains(&height("Open the Design tab at the very top, then press the small arrow beside the box for the size of the slide."))
    );
    assert!(reply.panel.el.find("GuideStep").is_some() && !reply.panel.el.find("NewConversation").unwrap().is_shown());
    reply.set_step(None);
    host.lay_out();
    assert!(reply.panel.el.find("GuideStep").is_none() && reply.panel.el.find("NewConversation").unwrap().is_shown());
}

#[test]
fn a_wait_stops_with_escape_and_a_price_is_as_long_as_it_needs() {
    let log = Log::default();
    let stop = Action { text: "Stop", id: "Stop", act: act(&log, "stop") };
    let wait = bubble("Thinking", Some(Cord::new(false, None)), stop, act(&log, "stop"), false, None);
    let _host = shown(&wait);
    assert!(wait.stops_on_escape && wait.cord.is_some() && words_of(&wait).contains("Esc") && wait.el.size().w >= 330.0);
    for (cost, price) in [(0.04, "$0.04"), (0.042, "$0.042"), (1.5, "$1.50")] {
        let panel = generated(&GeneratedImage { png: png().into(), cost_usd: Some(cost) }, |_| {});
        let _host = shown(&panel);
        assert!(words_of(&panel).ends_with(price), "{}", words_of(&panel));
    }
    let broken = generated(&GeneratedImage { png: vec![1, 2, 3].into(), cost_usd: None }, |_| {});
    let _host = shown(&broken);
    assert!(!broken.el.find("UseImage").unwrap().is_shown() && broken.el.find("TryAgain").unwrap().is_shown());
}

#[test]
fn a_check_that_acts_is_a_button_and_one_that_informs_is_only_text() {
    let log = Log::default();
    let to = log.clone();
    let row = |id: &str, action: Option<&str>| DiagnosticRow {
        id: id.into(),
        text: format!("About {id}"),
        is_problem: action.is_some(),
        action_id: action.map(Into::into),
    };
    let rows = [row("version", None), row("claude", Some("openClaude"))];
    let copy = act(&log, "copy");
    let panel = diagnostics(&rows, move |id| to.borrow_mut().push(id.into()), copy, act(&log, "log"), act(&log, "close"));
    let _host = shown(&panel);
    let (informs, acts) = (panel.el.find("DiagnosticVersion").unwrap(), panel.el.find("DiagnosticClaude").unwrap());
    assert!(!informs.is_focusable() && informs.get_role() == Role::None && words_of(&panel).contains("About version"));
    assert_eq!((acts.get_role(), &*acts.get_name()), (Role::Button, "About claude"));
    acts.press();
    assert_eq!(*log.borrow(), ["openClaude"]);
}

#[test]
fn a_comparison_is_as_wide_as_its_picture_and_the_board_keeps_its_undo_in_place() {
    let log = Log::default();
    let wide = Image::new(900, 300, vec![200; 900 * 300 * 4]).encode_png().unwrap();
    let panel = compare(&shot(wide.clone()), &shot(wide), act(&log, "undo"), act(&log, "close"));
    let _host = shown(&panel);
    let picture = panel.el.find("ComparePicture").unwrap();
    assert!(picture.size().w == 440.0 && panel.el.size().w <= ISLAND_MOST);
    let tools: Log = Rc::default();
    let to = tools.clone();
    let choose = move |tool: BoardTool| to.borrow_mut().push(format!("{tool:?}"));
    let board = BoardPanel::new(choose, act(&log, "use"), act(&log, "undo"), act(&log, "esc"), act(&log, "close"), None);
    let host = shown(&board.panel);
    board.panel.el.find("ToolArrow").unwrap().press();
    let place = board.use_it.el.to_window();
    board.undo.el.set_visibility(Visibility::Visible);
    host.lay_out();
    assert_eq!(board.use_it.el.to_window(), place);
    board.tell(Some("Saved **as is**"));
    host.lay_out();
    assert!(words_of(&board.panel).contains("Saved **as is**"));
    assert_eq!(*tools.borrow(), ["Arrow"]);
}
