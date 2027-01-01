//! Look, plan, act, look again: Claude sees the screen and writes one command per line, each line passes the gate and is done with the
//! real mouse and keyboard, and the next look shows what came of it. Adapted for design work from freefall (MIT,
//! walidboulanouar/freefall); see THIRD_PARTY_NOTICES.md.

use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use fuse_contracts::{
    Cancel, DesignApp, Fail, ForegroundApp, FreeStyleBrain, FreeStyleTurn, Outcome, PixelPoint, Png, ScreenCapture, ScreenReader,
    Screenshot, Sink, UiElement, UserInputWatch, WindowHandle, is_browser,
};

use crate::controls::Control;
use crate::eyes::{Clipboard, Eyes, WindowsEyes};
use crate::gate::{self, Leave, Surroundings, Typed, Verdict};
use crate::hand::{Hand, WindowsHand};
use crate::keys;
use crate::lines::{self, Act, Line, Spot};
use crate::takeover::Takeover;
use crate::{address, text};

const MAX_TURNS: u32 = 40;
const MAX_REFUSALS: u32 = 6;
const MAX_SAME_TURNS: u32 = 3;
/// Screen pixels. Less than this and Windows calls it a click.
const MIN_DRAG: i32 = 8;
/// Characters typed between two looks at where the keyboard is: about a seventh of a second.
const TYPED_AT_ONCE: usize = 16;
const READ_BUDGET: Duration = Duration::from_millis(800);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FreeStyleJob {
    /// What to reach.
    pub goal: String,
    /// A place in the window to work in. FreeStyle stays in that program.
    pub at: PixelPoint,
    /// What the result should look like.
    pub target: Option<Png>,
    /// A finished design to put on the canvas when Claude writes "paste".
    pub paste: Option<String>,
    /// For a browser: the web app to stay on. Leaving it ends the work.
    pub stays_on: Option<DesignApp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreeStyleEnd {
    Done,
    Stuck,
    /// The user moved the mouse, clicked, or pressed a key.
    TookOver,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreeStyleResult {
    pub end: FreeStyleEnd,
    /// What Claude said at the end, or why it stopped.
    pub text: String,
    pub turns: u32,
    /// How many lines acted on the app.
    pub actions: u32,
}

/// A few words about what is happening, for the user.
pub type Say<'a> = &'a mut dyn FnMut(&str);
/// Puts a question to the user before something is sent, published or deleted, and waits for the answer.
pub type Ask<'a> = &'a mut dyn FnMut(&str, &Cancel) -> Outcome<bool>;

pub struct FreeStyleRunner {
    pub brain: Arc<dyn FreeStyleBrain>,
    pub capture: Arc<dyn ScreenCapture>,
    pub reader: Arc<dyn ScreenReader>,
    pub watch: Arc<dyn UserInputWatch>,
    /// Every line and what became of it. For the log; typed text is left out.
    pub diagnostic: Sink<String>,
}

/// How long to wait for what.
#[derive(Clone, Copy)]
struct Pace {
    /// After a line, for the app to react.
    line: Duration,
    /// After the last line, for the app to redraw before the next look.
    turn: Duration,
    /// How long the app may take to put on the clipboard what it was told to copy.
    copy: Duration,
    /// How long the user has to bring the window back when Fuse cannot.
    return_patience: Duration,
}

const USUAL_PACE: Pace = Pace {
    line: Duration::from_millis(140),
    turn: Duration::from_millis(500),
    copy: Duration::from_secs(1),
    return_patience: Duration::from_secs(120),
};

impl FreeStyleRunner {
    /// Fails when it could not start or go on, and with `Cancelled` when `cancel` was. The user taking over is a result.
    pub fn run(&self, job: &FreeStyleJob, say: Say, ask: Ask, cancel: &Cancel) -> Outcome<FreeStyleResult> {
        self.run_with(&WindowsEyes, &mut WindowsHand::new(), USUAL_PACE, job, say, ask, cancel)
    }

    #[allow(clippy::too_many_arguments)] // the stand-ins of the tests, then what `run` takes
    fn run_with(
        &self,
        eyes: &dyn Eyes,
        hand: &mut dyn Hand,
        pace: Pace,
        job: &FreeStyleJob,
        say: Say,
        ask: Ask,
        cancel: &Cancel,
    ) -> Outcome<FreeStyleResult> {
        let stop = cancel.child();
        let taken_by = Arc::new(OnceLock::new());
        let takeover = {
            let (stop, taken_by) = (stop.clone(), taken_by.clone());
            Takeover::new(&*self.watch, move |what| {
                let _ = taken_by.set(what); // the first counts
                stop.cancel();
            })
        };
        let mut run = Run {
            owner: self,
            eyes,
            hand,
            pace,
            job,
            say,
            ask,
            takeover: &takeover,
            stop: &stop,
            process: 0,
            refusals: 0,
            pasted: 0,
            typed: Typed::default(),
            own_copy: 0,
            is_editor: false,
            is_design_app: false,
            pressed: None,
            site: None,
            begun_on: (0, DesignApp::Unknown),
            question: None,
            turns: 0,
            actions: 0,
        };
        let end = run.work();
        run.hand.let_go();
        let (turns, actions) = (run.turns, run.actions);
        match end {
            Ok(result) => {
                self.log(format!("FreeStyle ended after {turns} looks and {actions} actions: {:?}.", result.end));
                Ok(result)
            }
            Err(Fail::Cancelled) if cancel.is_cancelled() => {
                self.log("FreeStyle was stopped from Fuse.".into());
                Err(Fail::Cancelled)
            }
            Err(Fail::Cancelled) if let Some(what) = taken_by.get() => {
                self.log(format!("FreeStyle stopped: the user used {what}."));
                Ok(FreeStyleResult { end: FreeStyleEnd::TookOver, text: (*what).into(), turns, actions })
            }
            Err(why) => Err(why),
        }
    }

    fn log(&self, what: String) {
        (self.diagnostic)(what);
    }

    fn read(&self, at: PixelPoint, cancel: &Cancel) -> Outcome<(ForegroundApp, Vec<UiElement>)> {
        self.reader.read(at, READ_BUDGET, cancel)
    }
}

/// What became of a line. Lines after a failed one are skipped, because they were written for a screen that did not come about.
struct Step {
    is_ok: bool,
    /// Told back to Claude, unless empty.
    result: String,
}

fn did(result: &str) -> Step {
    Step { is_ok: true, result: result.into() }
}
fn did_not(why: impl Into<String>) -> Step {
    Step { is_ok: false, result: why.into() }
}

/// One turn's lines, as they come in.
#[derive(Default)]
struct Turn {
    said: Vec<String>,
    results: Vec<String>,
    has_acted: bool,
    skips: bool,
    end: Option<(FreeStyleEnd, String)>,
}

struct Run<'a> {
    owner: &'a FreeStyleRunner,
    eyes: &'a dyn Eyes,
    hand: &'a mut dyn Hand,
    pace: Pace,
    job: &'a FreeStyleJob,
    say: Say<'a>,
    ask: Ask<'a>,
    takeover: &'a Takeover,
    stop: &'a Cancel,
    process: u32,
    refusals: u32,
    /// Pastes that can still be undone. An undo beyond them could take back the user's work. A paste alone counts, because it surely
    /// makes a step to undo; a drag that caught nothing or a key that did nothing makes none, and Fuse cannot tell.
    pasted: usize,
    typed: Typed,
    /// The number the clipboard had when FreeStyle's own copy was on it; 0 when it never was. Any later number is somebody else's copy.
    own_copy: u32,
    is_editor: bool,
    is_design_app: bool,
    /// The key pressed last, until something is clicked.
    pressed: Option<&'static str>,
    /// In a browser, what the work was started, and perhaps agreed to, on: this site, and this window and app.
    site: Option<String>,
    begun_on: (WindowHandle, DesignApp),
    question: Option<String>,
    turns: u32,
    actions: u32,
}

impl Run<'_> {
    fn work(&mut self) -> Outcome<FreeStyleResult> {
        let mut results = vec![];
        let mut last_turn = None;
        let (mut same, mut away) = (0, 0);
        while self.turns < MAX_TURNS {
            self.turns += 1;
            let (screen, app, elements) = self.look()?;
            if self.turns == 1 {
                self.settle(&app)?;
            } else if self.is_away(&app) {
                // One look can catch a page while it loads. After that Fuse fetches its window, and if it cannot, the user does.
                away += 1;
                self.owner.log(format!("FreeStyle {}: {}, {:?} is in front instead ({away})", self.turns, app.process_name, app.app));
                if away == 2 {
                    self.eyes.bring_forward(self.begun_on.0, self.stop)?;
                }
                if away >= 3 {
                    self.wait_for_window(app)?
                } else {
                    self.stop.sleep(self.pace.turn)?
                }
                continue;
            }
            away = 0;

            let look = FreeStyleTurn {
                goal: self.job.goal.clone(),
                screen,
                app,
                elements,
                results: std::mem::take(&mut results),
                target: if self.turns == 1 { self.job.target.clone() } else { None },
                has_paste: self.job.paste.is_some(),
                turn: self.turns,
            };
            let mut turn = self.plan_and_act(&look)?;
            self.stop.check()?;
            if let Some((end, text)) = turn.end {
                return Ok(self.ended(end, text));
            }
            if turn.said.is_empty() {
                turn.results.push("There was no command in that answer. Write one command per line.".into());
            }

            // The same lines on the same picture lead nowhere, however often they are tried.
            let this_turn = Some((turn.said, look.screen.png));
            same = if this_turn == last_turn { same + 1 } else { 1 };
            last_turn = this_turn;
            if same >= MAX_SAME_TURNS {
                return Ok(self.ended(FreeStyleEnd::Stuck, "The same step kept having no effect.".into()));
            }
            results = turn.results;
            self.stop.sleep(self.pace.turn)?;
        }
        Ok(self.ended(FreeStyleEnd::Stuck, format!("It took more than {MAX_TURNS} looks.")))
    }

    fn ended(&self, end: FreeStyleEnd, text: String) -> FreeStyleResult {
        FreeStyleResult { end, text, turns: self.turns, actions: self.actions }
    }

    /// Does each line as soon as it is there.
    fn plan_and_act(&mut self, look: &FreeStyleTurn) -> Outcome<Turn> {
        let (brain, stop) = (self.owner.brain.clone(), self.stop);
        let mut turn = Turn::default();
        let mut failed = None;
        let planned = brain.plan(look, stop, &mut |line| {
            // Whatever the brain makes of a failure, nothing more is done after one.
            if let Some(why) = &failed {
                return Err(Fail::clone(why));
            }
            let done = self.take_line(&line, look, &mut turn);
            failed = done.clone().err();
            done
        });
        match failed {
            Some(why) => Err(why),
            None => planned.map(|()| turn),
        }
    }

    fn take_line(&mut self, line: &str, look: &FreeStyleTurn, turn: &mut Turn) -> Outcome<()> {
        let Some(line) = lines::parse(line, look.screen.width, look.screen.height) else { return Ok(()) };
        if turn.end.is_some() {
            return Ok(());
        }
        turn.said.push(line.text.clone());
        match &line.act {
            Act::Stuck(text) => turn.end = Some((FreeStyleEnd::Stuck, text.clone())),
            Act::Done(text) if !turn.has_acted && !turn.skips => turn.end = Some((FreeStyleEnd::Done, text.clone())),
            // Success is something seen, not something hoped for: the last action needs one more look.
            Act::Done(_) => {
                turn.results.push("done: not yet. Look at the new picture first, then say done if it is right".into());
            }
            _ if turn.skips => turn.results.push(format!("{}: skipped, because an earlier line did not work", shown(&line))),
            act => {
                let step = self.act(act, look)?;
                if !step.result.is_empty() {
                    let what = format!("{}: {}", shown(&line), step.result);
                    self.owner.log(format!("FreeStyle {}: {what}", self.turns));
                    turn.results.push(what);
                }
                turn.skips = !step.is_ok;
                // A question belongs to its own line, so it is not put to the user about another one later.
                if turn.skips && self.question.take().is_some() {
                    let why = "ask: the user was not asked, because the line it belongs to did not work. Ask again right before that line";
                    turn.results.push(why.into());
                }
                turn.has_acted |= !matches!(act, Act::Say(_));
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ the window

    fn look(&self) -> Outcome<(Screenshot, ForegroundApp, Vec<UiElement>)> {
        let (owner, at, stop) = (self.owner, self.job.at, self.stop);
        let (shot, read) = thread::scope(|scope| {
            let shot = scope.spawn(|| owner.capture.capture_monitor(at, stop));
            let read = owner.read(at, stop);
            (shot.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)), read)
        });
        let shot = shot?;
        let (app, elements) = read?;
        Ok((shot, app, elements))
    }

    fn is_away(&self, app: &ForegroundApp) -> bool {
        let has_window = app.window != 0;
        has_window && self.eyes.process_of(app.window) != self.process
            || self.site.is_none() && self.job.stays_on.is_some_and(|wanted| app.app != wanted)
            || self.site.is_some() && has_window && (app.window, app.app) != self.begun_on
    }

    /// The user brings the window back with the mouse or keyboard, which is no takeover then.
    fn wait_for_window(&mut self, app: ForegroundApp) -> Outcome<()> {
        self.takeover.pause();
        (self.say)("Bring your design back to the front…");
        let is_back = self.until_back(app);
        self.takeover.resume();
        is_back?;
        (self.say)("Going on…");
        Ok(())
    }

    fn until_back(&self, mut app: ForegroundApp) -> Outcome<()> {
        let started = Instant::now();
        while self.is_away(&app) {
            if started.elapsed() >= self.pace.return_patience {
                return Err(Fail::new(
                    "The window Fuse was working in is no longer in front, so it stopped. Bring it back, then ask again.",
                    format!("Now in front: {}, {:?}", app.process_name, app.app),
                ));
            }
            self.stop.sleep(self.pace.turn.max(Duration::from_millis(1)))?;
            app = self.owner.read(self.job.at, self.stop)?.0;
        }
        Ok(())
    }

    /// Decides at the first look whether Fuse may work here, and remembers where that is.
    fn settle(&mut self, app: &ForegroundApp) -> Outcome<()> {
        self.process = self.eyes.process_of(app.window);
        let is_store_app = app.process_name.eq_ignore_ascii_case(gate::FRAME_HOST);
        let store_app = if is_store_app { self.eyes.process_name(self.process) } else { None };
        // When the app in the frame cannot be told, the frame's own name stays, and that is barred.
        let process = store_app.as_deref().unwrap_or(&app.process_name);
        if self.process == 0 && !is_store_app || app.window == 0 {
            return Err(Fail::new(
                "There's no window here to work in. Open your design, then ask again.",
                "No window at the starting point",
            ));
        }
        self.begun_on = (app.window, app.app);
        if self.process == std::process::id() || gate::work_in(process, app.app) == Leave::Refuse {
            return Err(Fail::new("FreeStyle works in design apps only. Click your design, then ask again.", format!("Barred: {process}")));
        }
        // A web editor in a program of an unknown name is still a page in a browser, and so is any program that shows a page.
        let is_own_app = matches!(process.to_lowercase().as_str(), "figma" | "canva");
        let shows_page = is_browser(process) || is_web_editor(app.app) && !is_own_app;
        if shows_page || gate::work_in(process, app.app) == Leave::Ask {
            self.site = self.find_site(app, shows_page, process)?;
        }
        if shows_page && self.site.is_none() {
            return Err(Fail::new(
                "Fuse couldn't read which page this is. Click inside the page, then ask again.",
                format!("No page address at the starting point in {process}"),
            ));
        }
        // The address decides which app a page is, not its title.
        let on = self.site.as_deref().map_or(app.app, address::app_on);
        self.is_editor = is_web_editor(on);
        self.is_design_app = gate::work_in(process, on) == Leave::Allow;
        if let Some(wanted) = self.job.stays_on
            && on != wanted
        {
            let what = if wanted == DesignApp::FigmaWeb { "a Figma file".into() } else { format!("{wanted:?}") };
            return Err(Fail::new(
                format!("Open {what} first, then ask again."),
                format!("Expected {wanted:?}, found {on:?} in {process}"),
            ));
        }
        if gate::work_in(process, on) == Leave::Ask {
            let question = match &self.site {
                None => format!("Let Fuse work in \"{}\"?", text::cut(&app.window_title, 80, 80)),
                Some(site) => format!("Let Fuse work on {}?", address::host(site)),
            };
            if !self.ask_user(&question)? {
                return Err(Fail::new(
                    "Fuse didn't touch this window. Open your design app, then ask again.",
                    format!("The user said no to {process}"),
                ));
            }
        }
        Ok(())
    }

    /// A browser starts describing its pages only once somebody asks, so the first answers may lack the page.
    fn find_site(&self, app: &ForegroundApp, shows_page: bool, process: &str) -> Outcome<Option<String>> {
        for i in 0..4 {
            if i > 0 {
                self.stop.sleep(self.pace.turn)?;
            }
            if let Some(Control { site: Some(site), .. }) = self.eyes.control_at(self.job.at, self.stop)? {
                return Ok(Some(site));
            }
        }
        // What lies at the point did not lead to the page, so look for the page in the window, then at the browser's address bar.
        let has_address_bar = shows_page && is_browser(process);
        let found = self.eyes.site_in(app.window, self.job.at, has_address_bar, self.stop)?;
        let from = if found.is_none() { "nowhere" } else { "the window, not from the point" };
        self.owner.log(format!("FreeStyle: the page's address came from {from}."));
        Ok(found)
    }

    fn ask_user(&mut self, question: &str) -> Outcome<bool> {
        self.takeover.pause();
        let answer = (self.ask)(question, self.stop);
        self.takeover.resume();
        answer
    }

    // ------------------------------------------------------------ one line

    fn act(&mut self, act: &Act, look: &FreeStyleTurn) -> Outcome<Step> {
        self.stop.check()?;
        let spots = match act {
            Act::Rejected { reason, .. } => return Ok(did_not(format!("not understood: {reason}"))),
            Act::Say(words) => {
                (self.say)(words);
                return Ok(did(""));
            }
            Act::AskFirst(question) => {
                self.question = Some(question.clone()); // asked together with the line it is about
                return Ok(did(""));
            }
            // Other programs listen for Esc wherever it is pressed, and may stop something or come forward.
            Act::Press(keys) if keys.last().is_some_and(|key| key.name == "esc") => {
                return Ok(did_not("Fuse has no esc key. Click an empty part of the canvas instead."));
            }
            Act::Wait(time) => {
                self.stop.sleep(*time)?;
                return Ok(did("ok"));
            }
            Act::Move(at) | Act::Click { at, .. } | Act::Scroll { at, .. } => vec![*at],
            Act::Drag { from, to, .. } => vec![*from, *to],
            _ => vec![],
        };

        // Where it acts, checked now rather than when the picture was taken.
        let mut places = vec![];
        for spot in spots {
            places.push(match spot {
                Spot::Pixel(at) => look.screen.to_screen(at),
                Spot::Element(id) => match look.elements.iter().find(|element| element.id == id) {
                    Some(element) => element.bounds.center(),
                    None => return Ok(did_not(format!("there is no control #{id} in the list"))),
                },
            });
        }
        if let (Act::Drag { .. }, [from, to]) = (act, places.as_slice())
            && (from.x - to.x).abs() + (from.y - to.y).abs() < MIN_DRAG
        {
            return Ok(did_not("that is a click, not a drag"));
        }
        let title = &look.app.window_title;
        let step = match act {
            Act::Type(text) => self.type_text(text, title)?,
            _ => self.step(act, &places, title)?,
        };
        self.actions += u32::from(step.is_ok);
        Ok(step)
    }

    /// Enter and Tab move to another field or send, so each part of the text is judged where it lands.
    fn type_text(&mut self, text: &str, title: &str) -> Outcome<Step> {
        let text = text.replace("\r\n", "\n");
        for part in text.split_inclusive(['\n', '\t']) {
            let words = part.trim_end_matches(['\n', '\t']);
            let key = match &part[words.len()..] {
                "\n" => Some(keys::ENTER),
                "\t" => Some(keys::TAB),
                _ => None,
            };
            let typed = Some(words).filter(|words| !words.is_empty()).map(|words| Act::Type(words.into()));
            for act in typed.into_iter().chain(key.map(|key| Act::Press(vec![key]))) {
                let step = self.step(&act, &[], title)?;
                if !step.is_ok {
                    return Ok(step);
                }
            }
        }
        Ok(did("ok"))
    }

    /// Checks where one thing would land, asks if it has to, and does it.
    fn step(&mut self, act: &Act, places: &[PixelPoint], title: &str) -> Outcome<Step> {
        let around = match self.around(act, places, title)? {
            Ok(around) => around,
            Err(problem) => return Ok(problem),
        };
        let undoes = gate::undoes(act, &around);
        if undoes > self.pasted {
            return Ok(did_not(
                "only a paste of yours can be undone; what came before may be the user's. Put it right another way, such as dragging it back.",
            ));
        }
        let to_ask = match gate::judge(act, &around) {
            Verdict::Refuse(reason) => return self.refuse(&reason),
            Verdict::Ask(question) => {
                self.question = None;
                Some(question)
            }
            Verdict::Allow => self.question.take(),
        };
        if let Some(question) = to_ask {
            if !self.ask_user(&question)? {
                return Ok(did_not("the user said no. Reach the goal without it, or write stuck."));
            }
            // The user agreed to what was there then; the screen had time to change.
            let now = match self.around(act, places, title)? {
                Ok(now) => now,
                Err(problem) => return Ok(problem),
            };
            if now.places != around.places
                || now.focus != around.focus
                || now.has_own_copy != around.has_own_copy
                || now.pasted != around.pasted
            {
                return Ok(did_not("the screen changed while the user was asked. Look again."));
            }
        }

        let stop = self.stop;
        let clipboard = self.eyes.clipboard();
        // Before it is done: when it stops halfway, some of them may have been pressed.
        self.pasted -= undoes;
        match (act, places) {
            (Act::Move(_), [at]) => self.hand.move_to(*at, stop)?,
            (Act::Click { button, count, shift, .. }, [at]) => self.hand.click(*at, *button, *count, *shift, stop)?,
            (Act::Drag { shift, .. }, [from, to]) => self.hand.drag(*from, *to, *shift, stop)?,
            (Act::Scroll { right, down, .. }, [at]) => self.hand.scroll(*at, *right, *down, stop)?,
            (Act::Type(text), _) => {
                if let Some(problem) = self.write(text, &around.focus, title)? {
                    return Ok(problem);
                }
            }
            (Act::Press(keys), _) => self.hand.press(keys, stop)?,
            (Act::Paste, _) => match &self.job.paste {
                Some(design) => self.hand.paste(design, stop)?,
                None => return Ok(did_not("there is nothing to paste")),
            },
            _ => unreachable!("lines that touch nothing were handled before, and the places fit the line"),
        }
        match act {
            Act::Press(keys) => self.pressed = if let [key] = keys.as_slice() { Some(key.name) } else { None },
            Act::Move(_) | Act::Scroll { .. } => {}
            _ => self.pressed = None,
        }
        if !matches!(act, Act::Type(_)) {
            self.typed.note(act, &around.focus, &around.places);
        }
        self.typed.note_pasted(&around.pasted, act, &around.focus);
        self.pasted += usize::from(*act == Act::Paste);
        if gate::copies(act, &around) {
            self.wait_for_copy(clipboard)?;
        }
        stop.sleep(self.pace.line)?;
        self.note_copy(act, &around, clipboard);
        Ok(did("ok"))
    }

    /// Types a little at a time and looks in between, because a window that comes up meanwhile gets the rest of the keys. What was typed
    /// is noted as it goes, so it counts also when the rest is not.
    fn write(&mut self, text: &str, focus: &Control, title: &str) -> Outcome<Option<Step>> {
        let window = self.eyes.window_in_front();
        let letters: Vec<char> = text.chars().collect();
        for (i, some) in letters.chunks(TYPED_AT_ONCE).enumerate() {
            if i > 0 && !self.is_still_in(window, focus, title)? {
                let typed = text::length(&String::from_iter(&letters[..i * TYPED_AT_ONCE]));
                return Ok(Some(did_not(format!(
                    "the keyboard left this place after {typed} characters, so the rest was not typed. Look again, then type what is missing."
                ))));
            }
            let some = String::from_iter(some);
            self.hand.write(&some, self.stop)?;
            self.typed.note(&Act::Type(some), focus, &[]);
        }
        Ok(None)
    }

    /// Whether the keyboard is where it was when the text was judged. Never fetches the window: what came up may need the user.
    fn is_still_in(&self, window: WindowHandle, focus: &Control, title: &str) -> Outcome<bool> {
        Ok(self.eyes.window_in_front() == window
            && self.eyes.process_in_front() == self.process
            && (self.site.is_none() || self.eyes.title_in_front() == title)
            && self.eyes.focus(self.stop)?.as_ref() == Some(focus))
    }

    fn wait_for_copy(&self, before: Clipboard) -> Outcome<()> {
        let started = Instant::now();
        while self.eyes.clipboard().number == before.number && started.elapsed() < self.pace.copy {
            self.stop.sleep(Duration::from_millis(40))?;
        }
        Ok(())
    }

    /// Remembers the clipboard as FreeStyle's own when it made this app put something there.
    fn note_copy(&mut self, act: &Act, around: &Surroundings, before: Clipboard) {
        let now = self.eyes.clipboard();
        if now.number == before.number {
            return;
        }
        let is_by_app = now.owner == self.process;
        // Some apps do not say that it was them. That will do right after a copy, when nobody else is expected.
        let is_copied = gate::copies(act, around) && (is_by_app || now.owner == 0);
        // Some apps put the real thing there only when it is first pasted, which counts as a change too.
        let is_delivered = around.has_own_copy && gate::pastes(act, around) > 0 && is_by_app && before.owner == now.owner;
        if is_copied || is_delivered {
            self.own_copy = now.number;
        }
    }

    /// What is there right now, or why the line cannot be done.
    fn around(&mut self, act: &Act, places: &[PixelPoint], title: &str) -> Outcome<Result<Surroundings, Step>> {
        for place in places {
            let there = self.eyes.process_at(*place);
            if there != self.process {
                let is_fuse = there == std::process::id();
                return self
                    .refuse(if is_fuse {
                        "Fuse's own panel lies over this place. Use another place."
                    } else {
                        "another program's window is there. Stay in this one."
                    })
                    .map(Err);
            }
        }
        let mut around = Surroundings {
            site: self.site.clone(),
            has_own_copy: self.own_copy != 0 && self.own_copy == self.eyes.clipboard().number,
            is_editor: self.is_editor,
            is_design_app: self.is_design_app,
            x_deletes: self.site.is_none()
                && self.begun_on.1 == DesignApp::Blender
                && !matches!(self.pressed, Some("g" | "r" | "s" | "e")),
            pasted_somewhere: self.typed.loose().to_owned(),
            here_with_pastes: self.typed.if_pasted_here(None),
            ..Default::default()
        };
        if matches!(act, Act::Click { .. } | Act::Drag { .. }) {
            for place in places {
                match self.eyes.control_at(*place, self.stop)? {
                    Some(control) => around.places.push(control),
                    None => return Ok(Err(did_not("Windows did not say what is there, so nothing was done. Look again."))),
                }
            }
        }
        if !matches!(act, Act::Type(_) | Act::Press(_) | Act::Paste) {
            around.typed_before = self.typed.so_far();
            return Ok(self.with_pasted(act, around));
        }
        if self.eyes.process_in_front() != self.process && !self.eyes.bring_forward(self.begun_on.0, self.stop)? {
            return Ok(Err(did_not("the keyboard is not in this window. Click an empty part of it first.")));
        }
        // A browser's title names its page. Another page may be another site, so the keys wait for the next look.
        if self.site.is_some() && self.eyes.title_in_front() != title {
            return Ok(Err(did_not("the page changed. Look again.")));
        }
        match self.eyes.focus(self.stop)? {
            Some(focus) => {
                around.just_typed = self.typed.is_taken_back_in(&focus);
                around.typed_before = self.typed.before(&focus);
                around.here_with_pastes = self.typed.if_pasted_here(Some(&focus));
                Ok(self.with_pasted(act, Surroundings { focus, ..around }))
            }
            None => Ok(Err(did_not("Windows did not say where the keyboard is, so nothing was typed. Click the place first."))),
        }
    }

    /// Reads what the line would paste, if it pastes FreeStyle's own copy: the rules look at that as at what is typed.
    fn with_pasted(&self, act: &Act, around: Surroundings) -> Result<Surroundings, Step> {
        // More of it would tell the rules nothing new: every digit of the longest number is there by then.
        let times = gate::pastes(act, &around).min(20);
        if !around.has_own_copy || times == 0 {
            return Ok(around);
        }
        match self.eyes.copied_text() {
            // A field of one line joins the lines.
            Some(text) => Ok(Surroundings { pasted: text.replace(['\r', '\n', '\t'], " ").repeat(times), ..around }),
            None => Err(did_not("the clipboard could not be read, so nothing was pasted. Try again.")),
        }
    }

    fn refuse(&mut self, reason: &str) -> Outcome<Step> {
        self.refusals += 1;
        if self.refusals >= MAX_REFUSALS {
            return Err(Fail::new(
                "Fuse kept reaching for things it isn't allowed to do, so it stopped. Say more exactly what to change, then try again.",
                format!("Last refusal: {reason}"),
            ));
        }
        Ok(did_not(format!("refused: {reason}")))
    }
}

fn is_web_editor(app: DesignApp) -> bool {
    matches!(app, DesignApp::FigmaWeb | DesignApp::Canva)
}

/// What was to be typed stays out of the log and the answers, also when the line could not be read.
fn shown(line: &Line) -> String {
    match &line.act {
        Act::Type(text) => format!("type ({} characters)", text::length(text)),
        Act::Rejected { verb: "type", .. } => "type".into(),
        _ => text::cut(&line.text, 120, 120),
    }
}

#[cfg(test)]
pub(crate) mod tests;
