//! Every panel on one picture, to check by eye: `FUSE_SHEET=<file> cargo test -p fuse-overlay panels::sheet -- --ignored`.

use std::rc::Rc;

use fuse_contracts::*;
use fuse_ui::*;

use super::ask::{self, Draft, ask};
use super::commands::tests::some;
use super::cord::Cord;
use super::factory::*;
use super::pasting::Pasting;
use super::review::{Asks, ReviewPanel};
use super::setup;
use super::view::{Act, PanelView};
use crate::drawing::ink;

fn nothing() -> Act {
    Rc::new(|| {})
}
fn png(w: u32, h: u32, color: [u8; 4]) -> Screenshot {
    let png = Image::new(w, h, color.repeat((w * h) as usize)).encode_png().unwrap();
    Screenshot { png: png.into(), width: w as i32, height: h as i32, screen_bounds: PixelRect::new(0, 0, w as i32, h as i32) }
}
fn an_ask(edge: ScreenEdge, text: &str, notice: Option<&str>) -> PanelView {
    let draft = Rc::new(Draft::default());
    *draft.text.borrow_mut() = text.into();
    ask(ask::Asks {
        draft,
        send: Box::new(|_| {}),
        close: nothing(),
        commands: Box::new(some),
        run: Box::new(|_| {}),
        hint: "Ask, or type a command".into(),
        pasting: Pasting::new(|| None, "x".into()),
        notice: notice.map(Into::into),
        struck: nothing(),
        edge,
    })
}
fn a_review(tab: &str) -> Rc<ReviewPanel> {
    let flaw = |title: &str, severity| DesignFlaw {
        title: title.into(),
        fix: "Use one left edge for the title, the text and the button".into(),
        severity,
        why: "People read down one line; three edges make them search.".into(),
        ..Default::default()
    };
    let idea = |title: &str, color: &str| LayoutIdea {
        title: title.into(),
        why: "The picture leads and the words follow.".into(),
        preview_svg: format!(
            r##"<svg viewBox="0 0 160 90"><rect width="70" height="90" fill="{color}"/><rect x="84" y="20" width="60" height="8" fill="#333"/><rect x="84" y="36" width="50" height="5" fill="#999"/></svg>"##
        ),
    };
    let color = |hex: &str, role: &str| PaletteColor { hex: hex.into(), role: role.into() };
    let colors = vec![
        color("#1F3A5F", "Ground"),
        color("#F2C94C", "Button"),
        color("#EB5757", "Alert"),
        color("#F4F0E6", "Paper"),
        color("#27AE60", "Done"),
        color("#111111", "Text"),
    ];
    let review = DesignReview {
        flaws: vec![
            flaw("The text has three left edges", FlawSeverity::Critical),
            flaw("The button is hard to read", FlawSeverity::Major),
            flaw("The caption is small", FlawSeverity::Minor),
        ],
        palettes: vec![Palette { name: "Harbour".into(), colors, why: "Calm".into() }],
        ideas: vec![
            idea("Picture on the left", "#1F3A5F"),
            idea("One big number with a long name", "#EB5757"),
            idea("Two columns", "#27AE60"),
        ],
    };
    let asks = Asks {
        fix: Box::new(|_| {}),
        use_layout: Box::new(|_| {}),
        copy: Rc::new(|_| "Copied".into()),
        flaws_shown: Box::new(|_| {}),
        look: Box::new(|_| None),
        rebuild: Some(nothing()),
        objected: Some(Rc::new(|_| {})),
    };
    let made = ReviewPanel::new(review, asks, nothing());
    if let Some(tab) = made.panel.el.find(tab) {
        tab.press();
    }
    if tab.is_empty() {
        made.panel.el.find("Flaw1Include").unwrap().press();
        made.answer(&ObjectionReply { text: "Fine, the second stays.".into(), kept: vec![2], confirm: Some(3) });
    }
    made
}

#[test]
#[ignore = "draws a picture to look at"]
fn every_panel() {
    stop_the_clock();
    let step = |action: &str, arguments: &[(&str, &str)]| EditStep {
        description: "Line the title up with the text".into(),
        action: action.into(),
        arguments: arguments.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
    };
    let steps = vec![step("move_shape", &[("shape", "Title 1"), ("left", "72")]), step("delete_shape", &[("shape", "Old box")])];
    let edit = EditPlan { summary: "Tidy".into(), app: DesignApp::PowerPoint, steps };
    let row = |id: &str, text: &str, action: Option<&str>| DiagnosticRow {
        id: id.into(),
        text: text.into(),
        is_problem: action.is_some(),
        action_id: action.map(Into::into),
    };
    let rows = [row("version", "Fuse 0.8.0", None), row("claude", "Claude Code is not signed in", Some("x"))];
    let reply = Reply::new(nothing(), nothing(), nothing());
    reply.set_text("The **title** is lighter than its ground. Try `#1F3A5F`, which reads from the back of a room.");
    let guide = Reply::new(nothing(), nothing(), nothing());
    guide.set_text("Open the Design tab.");
    guide.set_step(Some(2));
    guide.next.el.show(true);
    let act = |text, id| Action { text, id, act: nothing() };
    let board = BoardPanel::new(|_| {}, nothing(), nothing(), nothing(), nothing(), Some(&super::eyes::EyesButton::new()));
    board.undo.el.set_visibility(Visibility::Visible);
    let made = GeneratedImage { png: png(300, 200, [90, 140, 220, 255]).png, cost_usd: Some(0.04) };
    let ready = ClaudeSetup { stage: ClaudeSetupStage::NotSignedIn, done: None, problem: None, version: None };
    let checking = ClaudeSetup { stage: ClaudeSetupStage::Installing, ..ready.clone() };
    let (one, two, three) = (a_review(""), a_review("TabColors"), a_review("TabLayouts"));
    let (first, second) = (Cord::new(false, None), Cord::new(false, None));
    let columns: [Vec<El>; 4] = [
        vec![one.panel.el.clone(), two.panel.el.clone(), three.panel.el.clone()],
        vec![
            an_ask(ScreenEdge::Top, "", None).el,
            an_ask(ScreenEdge::Bottom, "", None).el,
            an_ask(ScreenEdge::Top, "undo", Some("Voice isn't ready, so Fuse couldn't hear you. Type here.")).el,
            reply.panel.el.clone(),
            guide.panel.el.clone(),
            welcome(&["No microphone was found.".into()], nothing()).el,
        ],
        vec![
            plan(&edit, None, nothing(), nothing(), None).el,
            plan(&edit, Some(1), nothing(), nothing(), Some(first)).el,
            search("contrast rules for slides", |_| {}).el,
            send_picture(&png(400, 200, [60, 90, 235, 255]), "Make the background blue", |_| {}).el,
            diagnostics(&rows, |_| {}, nothing(), nothing(), nothing()).el,
            error("PowerPoint closed.", Some(nothing()), nothing()).el,
        ],
        vec![
            compare(&png(500, 200, [60, 90, 235, 255]), &png(500, 200, [90, 200, 90, 255]), nothing(), nothing()).el,
            generated(&made, |_| {}).el,
            board.panel.el.clone(),
            bubble("Looking at the page", Some(second), act("Stop", "Stop"), nothing(), false, None).el,
            bubble("2 steps done", None, act("Undo", "Undo"), nothing(), true, Some(act("Compare", "Compare"))).el,
            setup::build(&ready, None, |_| {}, nothing(), None).el,
            setup::build(&checking, Some(Cord::new(false, None)), |_| {}, nothing(), None).el,
        ],
    ];
    let island = |el: El| card(Some(ink::IRON.into()), None, 24.0, Edges::default(), el).across(Place::Start);
    let all = row_of(columns.into_iter().map(|c| column(22.0, c.into_iter().map(island)).down(Place::Start)));
    let host = Host::off_screen(padded(edges(20.0, 20.0, 20.0, 20.0), all), Size::new(2180.0, 1420.0), 1.0);
    host.lay_out();
    advance(std::time::Duration::from_secs(2));
    host.lay_out();
    std::fs::write(std::env::var("FUSE_SHEET").unwrap(), host.snapshot().unwrap().pixels()).unwrap();
}

fn row_of(children: impl Iterator<Item = El>) -> El {
    row(26.0, children)
}
