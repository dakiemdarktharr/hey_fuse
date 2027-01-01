use super::*;
use crate::keys::Key;
use crate::lines::MouseButton;
use fuse_contracts::{PixelRect, UserInput, UserInputKind};
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

const FIGMA: u32 = 42;
const OTHER: u32 = 7;
const SITE: &str = "https://www.figma.com";
const START: PixelPoint = PixelPoint::new(500, 500);
/// Longer than the short time in which input is taken for the hand leaving the mouse.
const PAST_GRACE: Duration = Duration::from_millis(750);

type Listener = Box<dyn FnMut(UserInput) + Send>;

/// Stands in for what the user does with the mouse and keyboard.
#[derive(Clone, Default)]
pub struct Watch(Arc<Mutex<Option<Listener>>>);

impl Watch {
    pub fn act(&self, kind: UserInputKind) {
        self.act_at(kind, 0, 0);
    }
    pub fn act_at(&self, kind: UserInputKind, x: i32, y: i32) {
        if let Some(on) = &mut *self.0.lock().unwrap() {
            on(UserInput { kind, at: PixelPoint::new(x, y) });
        }
    }
    pub fn has_listener(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }
}

impl UserInputWatch for Watch {
    fn watch(&self, on: Listener) -> Box<dyn Send> {
        struct Guard(Watch);
        impl Drop for Guard {
            fn drop(&mut self) {
                *self.0.0.lock().unwrap() = None;
            }
        }
        *self.0.lock().unwrap() = Some(on);
        Box::new(Guard(self.clone()))
    }
}

type Hook = Option<Arc<dyn Fn(&World) + Send + Sync>>;

struct Stage {
    answers: VecDeque<String>,
    turns: Vec<FreeStyleTurn>,
    did: Vec<String>,
    log: Vec<String>,
    app: DesignApp,
    process: String,
    in_front: u32,
    under: u32,
    /// The program every window belongs to; 0 for a Store app that Windows cannot tell.
    belongs_to: u32,
    /// What that program is called.
    program: Option<String>,
    clipboard: Clipboard,
    copied: Option<String>,
    let_goes: u32,
    control: Option<Control>,
    focus: Option<Control>,
    window: WindowHandle,
    title: String,
    same_screen: bool,
    /// Called after each thing the hand did.
    on_hand: Hook,
    patience: Duration,
    site_in_window: Option<String>,
    /// What happens when Fuse fetches its window; None when Windows does not allow it.
    fetched: Hook,
    fetches: u32,
    /// Whether the brain hides that a line failed.
    swallows_errors: bool,
}

/// One screen, one browser window, and a script of answers.
struct World {
    stage: Mutex<Stage>,
    watch: Watch,
}

fn on(kind: &'static str, name: &str) -> Control {
    Control { kind, name: name.into(), ..Default::default() }
}
fn on_site(kind: &'static str, name: &str, site: &str) -> Control {
    Control { site: Some(site.into()), ..on(kind, name) }
}

fn world(answers: &[&str], change: impl FnOnce(&mut Stage)) -> Arc<World> {
    let page = Some(on_site("Document", "", SITE));
    let mut stage = Stage {
        answers: answers.iter().map(|a| (*a).into()).collect(),
        turns: vec![],
        did: vec![],
        log: vec![],
        app: DesignApp::FigmaWeb,
        process: "chrome".into(),
        in_front: FIGMA,
        under: FIGMA,
        belongs_to: FIGMA,
        program: None,
        clipboard: Clipboard { number: 5, owner: OTHER },
        copied: Some(String::new()),
        let_goes: 0,
        control: page.clone(),
        focus: page,
        window: 1,
        title: "Page - Figma".into(),
        same_screen: false,
        on_hand: None,
        patience: Duration::ZERO,
        site_in_window: None,
        fetched: None,
        fetches: 0,
        swallows_errors: false,
    };
    change(&mut stage);
    Arc::new(World { stage: Mutex::new(stage), watch: Watch::default() })
}

impl World {
    fn stage(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap()
    }
    fn did(&self) -> Vec<String> {
        self.stage().did.clone()
    }
    /// What was told back at the start of a look, counted from 0.
    fn results(&self, turn: usize) -> Vec<String> {
        self.stage().turns[turn].results.clone()
    }
    fn on_hand(&self, hook: impl Fn(&World) + Send + Sync + 'static) {
        self.stage().on_hand = Some(Arc::new(hook));
    }
}

impl FreeStyleBrain for World {
    fn plan(&self, turn: &FreeStyleTurn, _: &Cancel, line: &mut dyn FnMut(String) -> Outcome<()>) -> Outcome<()> {
        let (answer, swallows) = {
            let mut stage = self.stage();
            stage.turns.push(turn.clone());
            let answer = if stage.answers.len() > 1 { stage.answers.pop_front() } else { stage.answers.front().cloned() };
            (answer.unwrap(), stage.swallows_errors)
        };
        for text in answer.split('\n') {
            let done = line(text.into());
            if !swallows {
                done?;
            }
        }
        Ok(())
    }
}

impl ScreenCapture for World {
    /// Half the size of the screen area, which does not start at 0.
    fn capture_monitor(&self, _: PixelPoint, _: &Cancel) -> Outcome<Screenshot> {
        let stage = self.stage();
        let picture = if stage.same_screen { 0 } else { stage.turns.len() as u8 };
        Ok(Screenshot::new([picture], 800, 600, PixelRect::new(100, 200, 1600, 1200)))
    }
    fn capture_region(&self, _: PixelRect, _: &Cancel) -> Outcome<Screenshot> {
        unreachable!()
    }
    fn capture_window(&self, _: WindowHandle, _: &Cancel) -> Outcome<Screenshot> {
        unreachable!()
    }
}

impl ScreenReader for World {
    fn read(&self, _: PixelPoint, _: Duration, _: &Cancel) -> Outcome<(ForegroundApp, Vec<UiElement>)> {
        let stage = self.stage();
        let app = ForegroundApp {
            window: stage.window,
            process_name: stage.process.clone(),
            window_title: "Page - Figma".into(),
            app: stage.app,
            ..Default::default()
        };
        let frame = UiElement { id: 3, kind: "Button".into(), name: "Frame".into(), bounds: PixelRect::new(1000, 1000, 40, 20) };
        Ok((app, vec![frame]))
    }
}

impl Eyes for World {
    fn process_at(&self, _: PixelPoint) -> u32 {
        self.stage().under
    }
    fn process_in_front(&self) -> u32 {
        self.stage().in_front
    }
    fn process_of(&self, _: WindowHandle) -> u32 {
        self.stage().belongs_to
    }
    fn process_name(&self, _: u32) -> Option<String> {
        self.stage().program.clone()
    }
    fn window_in_front(&self) -> WindowHandle {
        self.stage().window
    }
    fn clipboard(&self) -> Clipboard {
        self.stage().clipboard
    }
    fn copied_text(&self) -> Option<String> {
        self.stage().copied.clone()
    }
    fn title_in_front(&self) -> String {
        self.stage().title.clone()
    }
    fn control_at(&self, _: PixelPoint, _: &Cancel) -> Outcome<Option<Control>> {
        Ok(self.stage().control.clone())
    }
    fn focus(&self, _: &Cancel) -> Outcome<Option<Control>> {
        Ok(self.stage().focus.clone())
    }
    fn site_in(&self, _: WindowHandle, _: PixelPoint, _: bool, _: &Cancel) -> Outcome<Option<String>> {
        Ok(self.stage().site_in_window.clone())
    }
    fn bring_forward(&self, _: WindowHandle, _: &Cancel) -> Outcome<bool> {
        let fetched = {
            let mut stage = self.stage();
            stage.fetches += 1;
            stage.fetched.clone()
        };
        Ok(fetched.map(|hook| hook(self)).is_some())
    }
}

/// Writes down what the mouse and keyboard would do.
struct Notes(Arc<World>);

impl Notes {
    fn note(&self, what: String) -> Outcome<()> {
        let hook = {
            let mut stage = self.0.stage();
            stage.did.push(what);
            stage.on_hand.clone()
        };
        if let Some(hook) = hook {
            hook(&self.0);
        }
        Ok(())
    }
}

impl Hand for Notes {
    fn move_to(&mut self, to: PixelPoint, _: &Cancel) -> Outcome<()> {
        self.note(format!("move {},{}", to.x, to.y))
    }
    fn click(&mut self, at: PixelPoint, _: MouseButton, _: usize, _: bool, _: &Cancel) -> Outcome<()> {
        self.note(format!("click {},{}", at.x, at.y))
    }
    fn drag(&mut self, _: PixelPoint, _: PixelPoint, _: bool, _: &Cancel) -> Outcome<()> {
        self.note("drag".into())
    }
    fn scroll(&mut self, _: PixelPoint, _: i32, _: i32, _: &Cancel) -> Outcome<()> {
        self.note("scroll".into())
    }
    fn write(&mut self, text: &str, _: &Cancel) -> Outcome<()> {
        self.note(format!("type {text}"))
    }
    fn press(&mut self, keys: &[Key], _: &Cancel) -> Outcome<()> {
        let names: Vec<_> = keys.iter().map(|key| key.name).collect();
        self.note(format!("press {}", names.join("+")))
    }
    fn paste(&mut self, text: &str, _: &Cancel) -> Outcome<()> {
        self.note(format!("paste {text}"))
    }
    fn let_go(&mut self) {
        self.0.stage().let_goes += 1;
    }
}

fn run_with(w: &Arc<World>, job: &FreeStyleJob, say: Say, ask: Ask, cancel: &Cancel) -> Outcome<FreeStyleResult> {
    let log = w.clone();
    let runner = FreeStyleRunner {
        brain: w.clone(),
        capture: w.clone(),
        reader: w.clone(),
        watch: Arc::new(w.watch.clone()),
        diagnostic: Arc::new(move |what| log.stage().log.push(what)),
    };
    let pace = Pace { line: Duration::ZERO, turn: Duration::ZERO, copy: Duration::ZERO, return_patience: w.stage().patience };
    runner.run_with(&**w, &mut Notes(w.clone()), pace, job, say, ask, cancel)
}

/// Answers every question the same way and gives the questions back.
fn run(w: &Arc<World>, job: &FreeStyleJob, agrees: bool) -> (Outcome<FreeStyleResult>, Vec<String>) {
    let mut asked = vec![];
    let mut ask = |question: &str, _: &Cancel| {
        asked.push(question.to_string());
        Ok(agrees)
    };
    let end = run_with(w, job, &mut |_| {}, &mut ask, &Cancel::new());
    (end, asked)
}

fn job() -> FreeStyleJob {
    FreeStyleJob { goal: "Do it".into(), at: START, ..Default::default() }
}
fn job_with_paste() -> FreeStyleJob {
    FreeStyleJob { paste: Some("<svg/>".into()), ..job() }
}
fn job_on_figma() -> FreeStyleJob {
    FreeStyleJob { stays_on: Some(DesignApp::FigmaWeb), ..job() }
}

/// The message of a run that failed.
fn why(end: Outcome<FreeStyleResult>) -> String {
    match end {
        Err(Fail::Because { message, .. }) => message.to_string(),
        other => panic!("{other:?}"),
    }
}

/// An app that is no browser, where the pointer and the keyboard are on the same control.
fn in_photoshop(kind: &'static str, name: &str) -> impl FnOnce(&mut Stage) {
    let control = Some(on(kind, name));
    move |s| {
        s.process = "photoshop".into();
        s.app = DesignApp::Unknown;
        s.control = control.clone();
        s.focus = control;
    }
}

#[test]
fn it_acts_where_the_picture_says_looks_again_and_finishes() {
    let w = world(&["say \"Placing it\"\nclick 400 300\npaste\nclick #3", "done \"It is there.\""], |_| {});
    let job = FreeStyleJob { target: Some(Png::from([1])), stays_on: Some(DesignApp::FigmaWeb), ..job_with_paste() };
    let mut said = vec![];
    let end = run_with(&w, &job, &mut |t| said.push(t.to_string()), &mut |_, _| Ok(false), &Cancel::new());
    assert_eq!(end, Ok(FreeStyleResult { end: FreeStyleEnd::Done, text: "It is there.".into(), turns: 2, actions: 3 }));
    assert_eq!(w.did(), ["click 900,800", "paste <svg/>", "click 1020,1010"]);
    assert_eq!(said, ["Placing it"]);
    let targets: Vec<_> = w.stage().turns.iter().map(|turn| turn.target.clone()).collect();
    assert_eq!(targets, [Some(Png::from([1])), None]);
    assert_eq!(w.results(1), ["click 400 300: ok", "paste: ok", "click #3: ok"]);
    assert!(!w.watch.has_listener());
    assert_eq!(w.stage().let_goes, 1);
}

#[test]
fn done_right_after_an_action_waits_for_another_look() {
    let w = world(&["click 1 1\ndone \"yes\"", "done \"yes\""], |_| {});
    assert_eq!(run(&w, &job(), false).0.unwrap().turns, 2);
    assert!(w.results(1).last().unwrap().contains("not yet"));
}

#[test]
fn after_a_line_that_failed_the_rest_is_not_done() {
    let w = world(&["click #99\npress ctrl+a\ntype \"x\"", "stuck \"No.\""], |_| {});
    assert_eq!(run(&w, &job(), false).0.unwrap().end, FreeStyleEnd::Stuck);
    assert!(w.did().is_empty());
    assert!(w.results(1)[0].contains("no control #99"));
    assert!(w.results(1)[1].contains("skipped"));
}

#[test]
fn a_send_button_is_pressed_only_after_a_yes() {
    for (agrees, clicks) in [(false, 0), (true, 1)] {
        let w = world(&["click 1 1", "done \"ok\""], |s| s.control = Some(on_site("Button", "Publish", SITE)));
        assert_eq!(run(&w, &job(), agrees).1, ["Press \"Publish\"?"]);
        assert_eq!(w.did().len(), clicks);
    }
}

#[test]
fn what_claude_wants_asked_is_asked_before_the_next_line() {
    let w = world(&["ask \"Send it to Mai?\"\npress enter", "done \"ok\""], |_| {});
    assert_eq!(run(&w, &job(), false).1, ["Send it to Mai?"]);
    assert!(w.did().is_empty());
}

#[test]
fn a_question_is_not_asked_about_another_line_when_its_own_failed() {
    let w = world(&["ask \"Share it?\"\nclick #99", "click 1 1", "done \"ok\""], |_| {});
    assert!(run(&w, &job(), false).1.is_empty());
    assert_eq!(w.did().len(), 1);
    assert!(w.results(1).last().unwrap().contains("the user was not asked"));
}

#[test]
fn the_user_reaching_for_the_mouse_or_keyboard_ends_it() {
    for (kind, what) in [(UserInputKind::Escape, "Esc"), (UserInputKind::Button, "a click"), (UserInputKind::Key, "a key")] {
        let w = world(&["click 1 1\nclick 2 2\nclick 3 3"], |_| {});
        w.on_hand(move |w| {
            if w.did().len() == 2 {
                thread::sleep(PAST_GRACE);
                w.watch.act(kind);
            }
        });
        let end = run(&w, &job(), false).0.unwrap();
        assert_eq!((end.end, end.text.as_str(), w.did().len()), (FreeStyleEnd::TookOver, what, 2));
        assert_eq!(w.stage().let_goes, 1);
    }
}

#[test]
fn clicking_the_answer_to_a_question_is_not_a_takeover() {
    let w = world(&["click 1 1", "done \"ok\""], |s| s.control = Some(on_site("Button", "Delete", SITE)));
    let mut ask = |_: &str, _: &Cancel| {
        thread::sleep(PAST_GRACE);
        w.watch.act(UserInputKind::Button);
        Ok(true)
    };
    let end = run_with(&w, &job(), &mut |_| {}, &mut ask, &Cancel::new());
    assert_eq!(end.unwrap().end, FreeStyleEnd::Done);
}

#[test]
fn it_stays_in_the_window_it_was_called_for() {
    let w = world(&["click 1 1", "done \"ok\""], |s| s.under = OTHER);
    run(&w, &job(), false).0.unwrap();
    assert!(w.did().is_empty());
    assert!(w.results(1)[0].contains("another program's window"));
    let w = world(&["type \"secret\"", "done \"ok\""], |s| s.in_front = OTHER);
    run(&w, &job(), false).0.unwrap();
    assert!(w.did().is_empty());
}

#[test]
fn a_window_that_came_in_front_by_itself_is_put_back_and_the_work_goes_on() {
    let answers = ["click 1 1", "paste", "done \"ok\""];
    let w = world(&answers, |s| {
        s.on_hand = Some(Arc::new(|w| w.stage().in_front = OTHER));
        s.fetched = Some(Arc::new(|w| {
            w.stage().in_front = FIGMA;
            w.stage().on_hand = None;
        }));
    });
    assert_eq!(run(&w, &job_with_paste(), false).0.unwrap().end, FreeStyleEnd::Done);
    assert_eq!(w.stage().fetches, 1);
    assert_eq!(w.did().last().unwrap(), "paste <svg/>");

    let w = world(&answers, |s| {
        s.on_hand = Some(Arc::new(|w| w.stage().window = 2));
        s.fetched = Some(Arc::new(|w| {
            w.stage().window = 1;
            w.stage().on_hand = None;
        }));
    });
    assert_eq!(run(&w, &job_with_paste(), false).0.unwrap().end, FreeStyleEnd::Done);
    assert_eq!(w.did().len(), 2);
}

#[test]
fn when_fuse_cannot_fetch_its_window_the_user_can_and_that_is_no_takeover() {
    let w = world(&["click 1 1", "done \"ok\""], |s| s.patience = Duration::from_secs(20));
    w.on_hand(|w| w.stage().window = 2);
    let mut said = vec![];
    let mut say = |text: &str| {
        said.push(text.to_string());
        if text.starts_with("Bring") {
            thread::sleep(PAST_GRACE);
            w.watch.act(UserInputKind::Button);
            w.stage().window = 1;
        }
    };
    let end = run_with(&w, &job(), &mut say, &mut |_, _| Ok(true), &Cancel::new()).unwrap();
    assert_eq!((end.end, w.stage().fetches), (FreeStyleEnd::Done, 1));
    assert_eq!(said, ["Bring your design back to the front…", "Going on…"]);
}

#[test]
fn a_page_that_is_not_found_at_the_point_is_found_in_its_window() {
    let found = |site: &str| {
        let site = Some(site.into());
        world(&["press v", "done \"ok\""], |s| {
            s.control = Some(on("Window", "Fuse"));
            s.site_in_window = site;
        })
    };
    let w = found("https://figma.com");
    assert_eq!(run(&w, &job_on_figma(), false).0.unwrap().end, FreeStyleEnd::Done);
    assert_eq!(w.did(), ["press v"]);
    why(run(&found("https://evil.example"), &job_on_figma(), false).0);
}

#[test]
fn it_undoes_its_own_changes_and_never_the_users() {
    let answers = ["drag 1 1 90 90\npress ctrl+z", "paste\npress shift+2\npress ctrl+z", "press ctrl+z", "done \"ok\""];
    let w = world(&answers, |_| {});
    run(&w, &job_with_paste(), false).0.unwrap();
    assert_eq!(w.did(), ["drag", "paste <svg/>", "press shift+2", "press ctrl+z"]);
    assert!(w.results(1)[1].contains("the user's"));
    assert!(w.results(3)[0].contains("the user's"));
}

#[test]
fn every_way_to_undo_counts() {
    for (line, kind, name) in [
        ("click 1 1", "Button", "Undo"),
        ("click 1 1", "MenuItem", "Hoàn tác"),
        ("press enter", "MenuItem", "Step backward"),
        ("press space", "Button", "Undo"),
        ("press alt+backspace", "Pane", ""),
        ("press ctrl+alt+z", "Pane", ""),
    ] {
        let w = world(&[line, "done \"ok\""], in_photoshop(kind, name));
        run(&w, &job(), true).0.unwrap();
        assert!(w.did().is_empty(), "{line}");
        assert!(w.results(1)[0].contains("the user's"), "{line}");
    }
}

#[test]
fn one_paste_is_no_leave_to_undo_twice() {
    for line in ["double 1 1", "click 1 1 x3", "type \"  \""] {
        let w = world(&["paste", line, "done \"ok\""], in_photoshop("Document", ""));
        w.on_hand(|w| {
            let undo = Some(on("Button", "Undo"));
            w.stage().control = undo.clone();
            w.stage().focus = undo;
        });
        run(&w, &job_with_paste(), true).0.unwrap();
        assert_eq!(w.did(), ["paste <svg/>"], "{line}");
    }
}

#[test]
fn menus_are_not_worked_by_letter() {
    for (line, focus) in [
        ("press alt+e", "Document"),
        ("press alt+1", "Document"),
        ("press f10", "Document"),
        ("press u", "MenuItem"),
        ("press shift+u", "Menu"),
        ("type \"u\"", "MenuItem"),
    ] {
        let w = world(&[line, "done \"ok\""], in_photoshop(focus, ""));
        run(&w, &job(), true).0.unwrap();
        assert!(w.did().is_empty(), "{line}");
        assert!(w.results(1)[0].contains("refused"), "{line}");
    }
}

#[test]
fn esc_is_never_pressed_because_other_programs_listen_for_it() {
    for line in ["press esc", "press Escape", "press ctrl+shift+esc"] {
        let w = world(&[line, "done \"ok\""], |_| {});
        run(&w, &job(), true).0.unwrap();
        assert!(w.did().is_empty());
        assert!(w.results(1)[0].contains("Click an empty part"));
    }
}

#[test]
fn what_windows_cannot_name_is_left_alone() {
    let w = world(&["move 1 1", "click 1 1", "press v", "type \"x\"", "done \"ok\""], |_| {});
    w.on_hand(|w| {
        let mut stage = w.stage();
        (stage.control, stage.focus, stage.on_hand) = (None, None, None);
    });
    run(&w, &job(), false).0.unwrap();
    assert_eq!(w.did().len(), 1);

    let w = world(&["click 1 1"], |s| s.control = None);
    why(run(&w, &job(), false).0);
    assert!(w.did().is_empty());

    let w = world(&["press v", "done \"ok\""], |s| s.title = "Another page".into());
    run(&w, &job(), false).0.unwrap();
    assert!(w.did().is_empty());
    assert!(w.results(1)[0].contains("page changed"));
}

#[test]
fn text_is_judged_again_after_each_enter_and_tab() {
    let w = world(&["type \"Ann\\tsecret\"", "done \"ok\""], |s| s.focus = Some(on_site("Edit", "Name", SITE)));
    w.on_hand(|w| {
        if w.did().last().unwrap() == "press tab" {
            w.stage().focus = Some(Control { is_password: true, ..on_site("Edit", "Password", SITE) });
        }
    });
    run(&w, &job(), false).0.unwrap();
    assert_eq!(w.did(), ["type Ann", "press tab"]);
    assert!(w.results(1)[0].contains("password"));
    // What was to be typed is neither told back nor logged.
    assert!(!w.results(1).join(" ").contains("secret"));
    assert!(!w.stage().log.join(" ").contains("secret"));
}

/// Changes the clipboard, as the program with that number does.
fn copied_by(w: &World, owner: u32) {
    let clipboard = &mut w.stage().clipboard;
    *clipboard = Clipboard { number: clipboard.number + 1, owner };
}

#[test]
fn what_the_user_copied_is_never_pasted() {
    let w = world(&["press ctrl+v", "press ctrl+c\npress ctrl+v", "done \"ok\""], |_| {});
    run(&w, &job(), false).0.unwrap();
    // Nothing was selected, so the copying changed nothing.
    assert_eq!(w.did(), ["press ctrl+c"]);
    assert!(w.results(1)[0].contains("refused") && w.results(2)[1].contains("refused"));

    // Another program put something there instead of this one.
    let w = world(&["press ctrl+c\npress ctrl+v", "done \"ok\""], |_| {});
    w.on_hand(|w| copied_by(w, OTHER));
    run(&w, &job(), false).0.unwrap();
    assert_eq!(w.did(), ["press ctrl+c"]);
}

#[test]
fn what_freestyle_copied_can_be_pasted_until_somebody_else_copies() {
    for (copy, owner) in [("press ctrl+c", FIGMA), ("press ctrl+c", 0), ("press ctrl+x", FIGMA), ("click 1 1", FIGMA)] {
        let w = world(&[copy, "press ctrl+v\npress ctrl+v", "press ctrl+v", "done \"ok\""], |s| {
            s.control = Some(on_site("MenuItem", "Copy", SITE));
        });
        w.on_hand(move |w| match w.did().len() {
            1 => copied_by(w, owner),
            // Some apps deliver what they copied only when it is pasted.
            2 if owner == FIGMA => copied_by(w, owner),
            3 => copied_by(w, OTHER),
            _ => {}
        });
        run(&w, &job(), true).0.unwrap();
        assert_eq!(w.did()[1..], ["press ctrl+v", "press ctrl+v"], "{copy} {owner}");
        assert!(w.results(3)[0].contains("refused"));
    }
}

#[test]
fn a_card_number_is_not_pasted_either_nor_what_cannot_be_read() {
    let copied = |text: Option<&str>, lines: &str| {
        let text = text.map(Into::into);
        let w = world(&["press ctrl+c", lines, "done \"ok\""], |s| {
            s.focus = Some(on_site("Edit", "Notes", SITE));
            s.copied = text;
        });
        w.on_hand(|w| {
            if w.did().len() == 1 {
                copied_by(w, FIGMA);
            }
        });
        run(&w, &job(), true).0.unwrap();
        w
    };
    let w = copied(Some("4242 4242\r\n4242 4242"), "press ctrl+v");
    assert!(w.did().len() == 1 && w.results(2)[0].contains("payment"));
    let w = copied(Some("4242 4242"), "press ctrl+v\npress ctrl+v");
    assert!(w.did().len() == 2 && w.results(2)[1].contains("payment"));
    // A double click on Paste may paste twice.
    let w = world(&["press ctrl+c", "doubleclick 1 1", "done \"ok\""], |s| {
        s.control = Some(on_site("Button", "Paste", SITE));
        s.copied = Some("42424242".into());
    });
    w.on_hand(|w| {
        if w.did().len() == 1 {
            copied_by(w, FIGMA);
        }
    });
    run(&w, &job(), true).0.unwrap();
    assert!(w.did().len() == 1 && w.results(2)[0].contains("payment"));
    let w = copied(None, "press ctrl+v");
    assert!(w.did().len() == 1 && w.results(2)[0].contains("could not be read"));
}

#[test]
fn undoing_by_spaces_counts_also_when_the_keyboard_leaves() {
    let spaces = " ".repeat(20);
    let w = world(&[&format!("{}type \"{spaces}\"", "paste\n".repeat(20)), "press ctrl+z", "done \"ok\""], |_| {});
    w.on_hand(|w| match w.did().len() {
        20 => w.stage().focus = Some(on_site("Button", "Undo", SITE)),
        21 => w.stage().focus = Some(on_site("Document", "", SITE)),
        _ => {}
    });
    let job = FreeStyleJob { paste: Some("<svg/>".into()), ..job() };
    run(&w, &job, true).0.unwrap();
    assert_eq!(w.did().len(), 21);
    assert!(w.results(2)[0].contains("only a paste of yours"));
}

#[test]
fn a_copy_the_user_makes_while_asked_is_not_pasted() {
    let w = world(&["press ctrl+c\nask \"Paste it?\"\npress ctrl+v", "done \"ok\""], |_| {});
    w.on_hand(|w| copied_by(w, FIGMA));
    let mut ask = |_: &str, _: &Cancel| {
        copied_by(&w, FIGMA);
        Ok(true)
    };
    run_with(&w, &job(), &mut |_| {}, &mut ask, &Cancel::new()).unwrap();
    assert_eq!(w.did(), ["press ctrl+c"]);
}

#[test]
fn a_store_app_is_judged_by_its_own_name_and_not_worked_in_without_one() {
    let framed = |program: Option<&str>, belongs_to| {
        let program = program.map(Into::into);
        world(&["click 1 1", "done \"ok\""], |s| {
            in_photoshop("Pane", "")(s);
            s.process = "ApplicationFrameHost".into();
            (s.program, s.belongs_to) = (program, belongs_to);
        })
    };
    for w in [framed(Some("SystemSettings"), FIGMA), framed(None, FIGMA), framed(None, 0)] {
        let (end, asked) = run(&w, &job(), true);
        assert!(why(end).contains("design apps"));
        assert!(asked.is_empty() && w.did().is_empty());
    }
    let w = framed(Some("SomeSketchApp"), FIGMA);
    let (end, asked) = run(&w, &job(), true);
    assert_eq!((end.unwrap().end, asked.len(), w.did().len()), (FreeStyleEnd::Done, 1, 1));
}

#[test]
fn a_card_number_in_several_lines_is_not_finished() {
    let answers = ["type \"5555 5555\"\ntype \" 5555 444\"\npress 4", "done \"ok\""];
    let w = world(&answers, |s| s.focus = Some(on_site("Edit", "Notes", SITE)));
    run(&w, &job(), true).0.unwrap();
    assert_eq!(w.did(), ["type 5555 5555", "type  5555 444"]);
    assert!(w.results(1)[2].contains("payment"));
    assert!(!w.stage().log.join(" ").contains("5555"));
}

#[test]
fn more_backspaces_than_letters_are_asked_about() {
    let w = world(&["type \"abc\"\npress backspace\npress backspace\npress backspace\npress backspace", "done \"ok\""], |_| {});
    let asked = run(&w, &job(), false).1;
    assert_eq!((asked.len(), w.did().len()), (1, 4));

    // Not even the first one when the keyboard has moved on by itself.
    let w = world(&["type \"abc\"\npress backspace", "done \"ok\""], |_| {});
    w.on_hand(|w| w.stage().focus = Some(on_site("Edit", "Name", SITE)));
    assert_eq!((run(&w, &job(), false).1.len(), w.did().len()), (1, 1));
}

#[test]
fn long_text_stops_when_the_keyboard_is_somewhere_else() {
    type Change = fn(&mut Stage);
    let changes: [Change; 5] = [
        |s| s.focus = Some(on_site("Edit", "Search", SITE)),
        |s| s.focus = None,
        |s| s.in_front = OTHER,
        |s| s.window = 2,
        |s| s.title = "Another page".into(),
    ];
    let text = "a".repeat(100);
    for (i, change) in changes.into_iter().enumerate() {
        let w = world(&[&format!("type \"{text}\""), "done \"ok\""], |_| {});
        w.on_hand(move |w| {
            if w.did().len() == 2 {
                change(&mut w.stage());
            }
        });
        // The window that came up is not fetched away from the user before they are told.
        let _ = run(&w, &job(), false);
        assert_eq!(w.did().len(), 2, "{i}");
        assert!(w.stage().log.iter().any(|line| line.contains("after 32 characters")), "{i}");
    }
    let w = world(&[&format!("type \"{text}\""), "done \"ok\""], |_| {});
    run(&w, &job(), false).0.unwrap();
    assert_eq!(w.did().iter().map(|what| what.strip_prefix("type ").unwrap()).collect::<String>(), text);
}

#[test]
fn a_yes_is_only_for_what_was_there_when_it_was_asked() {
    let w = world(&["click 1 1", "done \"ok\""], |s| s.control = Some(on_site("Button", "Delete layer", SITE)));
    let mut ask = |_: &str, _: &Cancel| {
        w.stage().control = Some(on_site("Button", "Delete file", SITE));
        Ok(true)
    };
    run_with(&w, &job(), &mut |_| {}, &mut ask, &Cancel::new()).unwrap();
    assert!(w.did().is_empty());
    assert!(w.results(1)[0].contains("changed"));
}

#[test]
fn in_blender_x_deletes_and_is_asked_about() {
    let blender = |answer: &str| {
        world(&[answer, "done \"ok\""], |s| {
            in_photoshop("Window", "")(s);
            s.process = "blender".into();
            s.app = DesignApp::Blender;
        })
    };
    let w = blender("click 1 1\npress x\npress enter");
    assert_eq!(run(&w, &job(), false).1, ["Delete what is selected?"]);
    assert!(!w.did().contains(&"press x".to_owned()));

    // After g, r, s or e it says along which axis.
    let w = blender("press g\npress x\npress enter");
    assert!(run(&w, &job(), false).1.is_empty());
    assert_eq!(w.did(), ["press g", "press x", "press enter"]);
    // Elsewhere it is a letter.
    let w = world(&["press x", "done \"ok\""], |_| {});
    assert!(run(&w, &job(), false).1.is_empty());
}

#[test]
fn a_program_fuse_does_not_know_is_agreed_to_first() {
    for (process, control, question) in [
        ("chrome", on_site("Document", "", "https://www.example.com"), "Let Fuse work on www.example.com?"),
        ("notes", on("Document", ""), "Let Fuse work in \"Page - Figma\"?"),
    ] {
        let w = world(&["click 1 1"], |s| {
            s.process = process.into();
            s.app = DesignApp::Unknown;
            s.control = Some(control);
        });
        let (end, asked) = run(&w, &job(), false);
        why(end);
        assert_eq!(asked, [question]);
        assert!(w.did().is_empty());
    }
}

#[test]
fn a_title_that_says_figma_does_not_make_a_page_figma() {
    let w = world(&["click 1 1"], |s| s.control = Some(on_site("Document", "", "https://evil.example")));
    let (end, asked) = run(&w, &job_on_figma(), true);
    why(end);
    assert!(asked.is_empty());
    let (end, asked) = run(&w, &job(), false);
    why(end);
    assert_eq!(asked, ["Let Fuse work on evil.example?"]);
    assert!(w.did().is_empty());
}

#[test]
fn the_work_ends_when_the_browser_shows_another_window_or_app() {
    for process in ["chrome", "browser", "some-new-browser"] {
        let w = world(&["click 1 1"], |s| s.process = process.into());
        w.on_hand(|w| w.stage().window = 2);
        why(run(&w, &job(), false).0);
        assert_eq!(w.did().len(), 1);

        let w = world(&["click 1 1"], |s| {
            s.process = process.into();
            s.app = if process == "some-new-browser" { DesignApp::Canva } else { DesignApp::Unknown };
        });
        w.on_hand(|w| w.stage().app = DesignApp::FigmaWeb);
        why(run(&w, &job(), true).0);
        assert_eq!(w.did().len(), 1);
    }
}

#[test]
fn another_site_in_the_same_tab_is_not_touched() {
    let w = world(&["click 1 1", "click 2 2\npress v", "done \"ok\""], |_| {});
    w.on_hand(|w| {
        let evil = Some(on_site("Document", "", "https://evil.example"));
        w.stage().control = evil.clone();
        w.stage().focus = evil;
    });
    run(&w, &job(), false).0.unwrap();
    assert_eq!(w.did().len(), 1);
    assert!(w.results(2)[0].contains("refused"));
}

#[test]
fn it_does_not_start_in_a_terminal_or_on_another_site() {
    let w = world(&["done"], |s| {
        s.process = "WindowsTerminal".into();
        s.app = DesignApp::Unknown;
    });
    assert!(why(run(&w, &job(), false).0).contains("design apps"));
    let w = world(&["done"], |s| {
        s.app = DesignApp::Unknown;
        s.control = Some(on_site("Document", "", "https://www.example.com"));
    });
    assert!(why(run(&w, &job_on_figma(), false).0).contains("Figma"));
}

#[test]
fn leaving_the_site_ends_it() {
    let w = world(&["click 1 1"], |_| {});
    w.on_hand(|w| w.stage().app = DesignApp::Unknown);
    why(run(&w, &job_on_figma(), false).0);
    assert_eq!(w.did().len(), 1);
}

#[test]
fn the_same_step_without_effect_and_endless_refusals_come_to_an_end() {
    let w = world(&["click 1 1"], |s| s.same_screen = true);
    assert_eq!((run(&w, &job(), false).0.unwrap().end, w.did().len()), (FreeStyleEnd::Stuck, 3));
    let w = world(&["press win+r"], |_| {});
    why(run(&w, &job(), false).0);
    assert!(w.did().is_empty());
}

#[test]
fn a_brain_that_hides_a_failure_changes_nothing() {
    let w = world(&["press win+r\npress win+r\n".repeat(4).as_str()], |s| s.swallows_errors = true);
    // The rest of a turn is skipped after a refusal, so six looks bring the six refusals that end it.
    assert!(why(run(&w, &job(), false).0).contains("isn't allowed"));

    let w = world(&["click 1 1\nclick 2 2\nclick 3 3"], |s| s.swallows_errors = true);
    w.on_hand(|w| w.watch.act(UserInputKind::Escape));
    assert_eq!(run(&w, &job(), false).0.unwrap().end, FreeStyleEnd::TookOver);
    assert_eq!(w.did().len(), 1);
}

#[test]
fn it_never_goes_on_for_ever() {
    let end = run(&world(&["click 1 1"], |_| {}), &job(), false).0.unwrap();
    assert_eq!((end.end, end.turns), (FreeStyleEnd::Stuck, MAX_TURNS));
}

#[test]
fn cancelling_from_outside_is_a_cancellation_not_a_takeover() {
    let stop = Cancel::new();
    let w = world(&["click 1 1"], |_| {});
    let other = stop.clone();
    w.on_hand(move |_| other.cancel());
    assert_eq!(run_with(&w, &job(), &mut |_| {}, &mut |_, _| Ok(true), &stop), Err(Fail::Cancelled));
    assert_eq!((w.did().len(), w.stage().let_goes), (1, 1));
}
