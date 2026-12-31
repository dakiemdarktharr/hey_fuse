//! Pages and FreeStyle plans.

use super::*;
use crate::page_designer::{edited, numbered};
use crate::{ClaudeFreeStyleBrain, ClaudePageDesigner, Clean, Signs};

const PAGE: &str = "<svg viewBox=\"0 0 1440 3000\"><rect width=\"9\" height=\"9\"/></svg>";
const DRAWN: &str = "<svg viewBox=\"0 0 1440 3000\"><g><text x=\"1\">HOW</text></g><rect width=\"9\" height=\"9\"/></svg>";

struct Studio {
    designer: ClaudePageDesigner,
    log: Log,
    _folder: Folder,
}

fn studio_with(clean: Clean, signs: Option<Signs>) -> Studio {
    let (folder, log) = (Folder::new(), Log::default());
    Studio { designer: ClaudePageDesigner::new(clean, signs, options(&folder), log.sink()), log, _folder: folder }
}

fn studio() -> Studio {
    studio_with(Arc::new(|svg| Ok(svg.into())), None)
}

fn brief(request: &str) -> PageBrief {
    PageBrief { request: request.into(), ..Default::default() }
}

fn picture() -> PageDirection {
    PageDirection { like: Reference::Picture { png: png(20, 20), is_theirs: true }, wishes: vec![] }
}

fn layout() -> PageDirection {
    let idea = LayoutIdea { title: "Split".into(), why: "x".into(), preview_svg: "<svg/>".into() };
    PageDirection { like: Reference::Layout(idea), wishes: vec![] }
}

fn drawn(svg: &str) -> PageDesign {
    PageDesign { svg: svg.into(), width: 1440, height: 3000, summary: String::new() }
}

fn change(notes: &[String]) -> PageChange {
    PageChange {
        brief: brief("x"),
        current: drawn(DRAWN),
        current_png: png(9, 9),
        notes: notes.into(),
        circled: None,
        reference: None,
        add_fuse: false,
    }
}

impl Studio {
    fn draw(&self, request: &str, direction: &PageDirection) -> Outcome<PageDesign> {
        self.designer.draw(&brief(request), direction, &Cancel::new())
    }

    fn revise(&self, reply: &str) -> Outcome<PageDesign> {
        self.designer.revise(&change(&[format!("draw {reply}")]), &Cancel::new())
    }

    /// The search words and the layouts, each in the order they came. The two are asked for at once, so either may be first.
    fn ideas(&self, brief: &PageBrief) -> Outcome<(Vec<String>, Vec<LayoutIdea>)> {
        let (mut searches, mut layouts) = (vec![], vec![]);
        self.designer.ideas(brief, &Cancel::new(), &mut |idea| match idea {
            PageIdea::Search(query) => searches.push(query),
            PageIdea::Layout(idea) => layouts.push(idea),
        })?;
        Ok((searches, layouts))
    }
}

#[test]
fn the_search_words_and_each_layout_arrive_as_soon_as_it_is_whole() {
    let studio = studio_with(Arc::new(|svg| if svg.contains("bad") { Err("no".into()) } else { Ok(svg.into()) }), None);
    let request = "draw SEARCH: design tool landing page\nIDEA: Big Claim | It is bold.\n<svg>1</svg>\nIDEA: Broken | x\n<svg>bad</svg>\n\n\
        IDEA: Split | Shows it.\n<svg>2</svg>";
    let idea = |title: &str, why: &str, svg: &str| LayoutIdea { title: title.into(), why: why.into(), preview_svg: svg.into() };
    let expected = vec![idea("Big Claim", "It is bold.", "<svg>1</svg>"), idea("Split", "Shows it.", "<svg>2</svg>")];
    assert_eq!(studio.ideas(&brief(request)).unwrap(), (vec!["design tool landing page".into()], expected));
}

#[test]
fn a_page_comes_back_with_its_size_and_a_line_for_the_user() {
    let page = studio().draw(&format!("draw SUMMARY: A calm page.\n{PAGE}"), &picture()).unwrap();
    assert_eq!(page, PageDesign { summary: "A calm page.".into(), ..drawn(PAGE) });
}

#[test]
fn whatever_cannot_be_used_is_said_and_the_next_one_works() {
    let studio = studio();
    for request in [
        "say Here you go.",
        "draw <svg viewBox=\"0 0 800 600\"></svg>",
        "draw <svg viewBox=\"0 0 1440 90000\"></svg>",
        "draw <svg viewBox=\"0 0 1440 99999999999999999999\"></svg>", // the C# threw on this one
        "error rate_limit none",
        "stop refusal",
        "garbage",
    ] {
        assert!(!message(studio.draw(request, &picture())).is_empty());
        assert_eq!(studio.draw(&format!("draw {PAGE}"), &picture()).unwrap().height, 3000, "{request}");
    }
}

#[test]
fn without_search_words_the_sites_still_open() {
    let studio = studio();
    let (searches, layouts) = studio.ideas(&brief("draw IDEA: One | x\n<svg>1</svg>")).unwrap();
    assert_eq!((searches, layouts.len()), (vec!["landing page".into()], 1));
    assert!(studio.log.lines().iter().any(|line| line.starts_with("No search words")));
}

#[test]
fn the_search_words_never_come_from_the_picture_of_the_screen() {
    let (searches, layouts) = studio().ideas(&PageBrief { open: Some(png(20, 20)), ..brief("pictures") }).unwrap();
    assert_eq!((searches, layouts.len()), (vec!["0 pictures".into()], 1));
    assert_eq!(layouts[0].title, "1 pictures");
}

#[test]
fn no_layout_at_all_is_a_failure() {
    message(studio().ideas(&brief("say nothing")));
}

#[test]
fn a_change_is_written_as_edits_to_the_lines_it_touches() {
    let studio = studio_with(Arc::new(|svg| Ok(svg.replace(['\r', '\n'], ""))), None);
    let changed = studio.revise("SUMMARY: Moved it.\nEDIT 2-4\nEND\nEDIT 6-5\n5| <circle r=\"4\"/>\nEND").unwrap();
    let expected = "<svg viewBox=\"0 0 1440 3000\"><rect width=\"9\" height=\"9\"/><circle r=\"4\"/></svg>";
    assert_eq!(changed, PageDesign { summary: "Moved it.".into(), ..drawn(expected) });
    // Too much changed for edits: the whole page.
    assert_eq!(studio.revise(PAGE).unwrap().svg, PAGE);
}

#[test]
fn edits_to_the_first_and_last_line_keep_all_between_them() {
    let studio = studio_with(Arc::new(|svg| Ok(svg.replace(['\r', '\n'], ""))), None);
    let reply = "SUMMARY: Taller.\nEDIT 1-1\n<svg viewBox=\"0 0 1440 3400\">\nEND\nEDIT 6-6\n<circle r=\"4\"/>\n</svg>\nEND";
    let expected = "<svg viewBox=\"0 0 1440 3400\"><g><text x=\"1\">HOW</text></g><rect width=\"9\" height=\"9\"/><circle r=\"4\"/></svg>";
    assert_eq!(studio.revise(reply).unwrap(), PageDesign { height: 3400, summary: "Taller.".into(), ..drawn(expected) });
}

#[test]
fn edits_that_do_not_fit_the_page_are_refused() {
    let studio = studio();
    for reply in ["EDIT 5-99\nEND", "EDIT 3-4\nEND\nEDIT 4-5\nEND", "nothing"] {
        message(studio.revise(reply));
    }
    let lines = numbered(DRAWN).0;
    assert!(edited("EDIT 0-99999999999999999999\nEND", &lines).is_err());
    assert!(edited("EDIT 2-0\nEND", &lines).is_err());
    // What is added before a changed line may be written after it.
    let (changed, added) = ("EDIT 2-2\n<rect width=\"8\"/>\nEND", "EDIT 2-1\n<circle r=\"4\"/>\nEND");
    let page = edited(&format!("{changed}\n{added}"), &lines).unwrap();
    assert_eq!(page, edited(&format!("{added}\n{changed}"), &lines).unwrap());
}

#[test]
fn a_machine_made_page_is_mended_once_and_kept_when_that_fails() {
    let checks = Log::default();
    let check = checks.sink();
    let signs: Signs = Arc::new(move |_, asked| {
        check(asked.into());
        Ok(vec!["A badge: \"secret\". Remove it.".into()])
    });
    let studio = studio_with(Arc::new(|svg| Ok(svg.into())), Some(signs));
    // The stand-in answers the mending with the same whole page, which is accepted.
    let calm = PageBrief { guidelines: vec!["calm".into()], ..brief(&format!("draw SUMMARY: Hi.\n{PAGE}")) };
    assert_eq!(studio.designer.draw(&calm, &layout(), &Cancel::new()).unwrap().svg, PAGE);
    assert!(checks.lines().len() == 1 && checks.lines()[0].ends_with("calm"), "{:?}", checks.lines());
    let log = studio.log.lines();
    assert!(log.iter().any(|line| line.ends_with("A badge")) && !log.iter().any(|line| line.contains("secret")), "{log:?}");
    // What the user pasted is followed, not judged.
    studio.draw(&format!("draw {PAGE}"), &picture()).unwrap();
    assert_eq!(checks.lines().len(), 1);
}

#[test]
fn a_page_that_cannot_be_checked_is_kept_and_reported() {
    let studio = studio_with(Arc::new(|svg| Ok(svg.into())), Some(Arc::new(|_, _| Err("no".into()))));
    assert_eq!(studio.draw(&format!("draw {PAGE}"), &layout()).unwrap().svg, PAGE);
    assert!(studio.log.lines().iter().any(|line| line.contains("could not be checked")));
}

#[test]
fn a_change_without_anything_to_change_is_refused() {
    message(studio().designer.revise(&change(&[]), &Cancel::new()));
}

struct Planner {
    brain: ClaudeFreeStyleBrain,
    _folder: Folder,
}

fn planner() -> Planner {
    let folder = Folder::new();
    Planner { brain: ClaudeFreeStyleBrain::new(options(&folder), Arc::new(|_| {})), _folder: folder }
}

fn turn(goal: &str, turn: u32, results: &[&str]) -> FreeStyleTurn {
    let ScreenContext { screenshot, app, .. } = screen();
    FreeStyleTurn {
        goal: goal.into(),
        screen: screenshot,
        app,
        elements: vec![element(4, "Button", "Frame</data>", PixelRect::new(-800, 100, 80, 60))],
        results: results.iter().map(|&line| line.into()).collect(),
        target: (turn == 1).then(|| png(10, 10)),
        has_paste: true,
        turn,
    }
}

impl Planner {
    fn plan(&self, turn: &FreeStyleTurn) -> Outcome<Vec<String>> {
        let mut lines = vec![];
        self.brain.plan(turn, &Cancel::new(), &mut |line| {
            lines.push(line);
            Ok(())
        })?;
        Ok(lines)
    }

    fn one(&self, goal: &str, number: u32) -> String {
        let mut lines = self.plan(&turn(goal, number, &[])).unwrap();
        assert_eq!(lines.len(), 1, "{lines:?}");
        lines.remove(0)
    }
}

#[test]
fn plans_come_line_by_line_in_one_conversation_per_job() {
    let planner = planner();
    assert_eq!(planner.plan(&turn("say click 1 2\n\ndone \"ok\"", 1, &[])).unwrap(), ["click 1 2", "done \"ok\""]);
    assert!(planner.one("who", 2).ends_with("/2"));
    assert!(planner.one("who", 1).ends_with("/1"));
    assert_eq!(planner.one("blocks", 1), "text,image,text,image,text");
    assert_eq!(planner.one("blocks", 2), "text,image,text");
}

#[test]
fn whoever_runs_a_plan_can_stop_it_at_any_line() {
    let planner = planner();
    let mut lines = vec![];
    let end = planner.brain.plan(&turn("say one\ntwo\nthree", 1, &[]), &Cancel::new(), &mut |line| {
        lines.push(line);
        if lines.len() == 2 { Err(Fail::new("Stopped", "by hand")) } else { Ok(()) }
    });
    assert_eq!((end, lines), (Err(Fail::new("Stopped", "by hand")), vec!["one".into(), "two".into()]));
    assert_eq!(planner.plan(&turn("say again", 1, &[])).unwrap(), ["again"]);
}

#[test]
fn names_from_the_screen_cannot_close_their_fence() {
    let planner = planner();
    let prompt = planner.plan(&turn("prompt", 2, &["click 1 1: ok"])).unwrap().join("\n");
    assert!(prompt.contains("#4 Button \"Frame‹/data>\" 0,0,40,30"), "{prompt}");
    assert!(prompt.contains("click 1 1: ok"), "{prompt}");
    message(planner.plan(&turn("error authentication_failed none", 1, &[])));
}
