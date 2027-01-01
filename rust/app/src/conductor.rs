//! Turns what the user does into requests and answers into drawings. One job runs at a time: a new one replaces the old one, except
//! while the user's file is being changed, which only the user's own stop ends.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use fuse_brain::route;
use fuse_contracts::*;
use fuse_editing::PictureShelf;
use fuse_overlay::OpenPage;

use crate::brand_memory::{BrandMemory, project_key};
use crate::commands::{Command, CommandBoard};
use crate::ears::{Ears, Listener, Speech, Talk};
use crate::jobs::{End, Job, Later, Turn, attempt, both};
use crate::log::Say;
use crate::page_adjuster::{self, PageAdjuster, count_session};
use crate::page_studio::{PageStudio, StudioParts};
use crate::sample;
use crate::skill_log::SkillLog;
use crate::usage::{Fact, Track};
use crate::win::desktop::main_window;

mod answer;
mod rebuild;
#[cfg(test)]
mod tests;

use answer::Ask;

/// For a mistake in Fuse itself.
pub const SORRY: &str = "Something went wrong and Fuse couldn't finish. Try again.";
const READ_BUDGET: Duration = Duration::from_millis(800);
const AREA_STAYS_FRESH: Duration = Duration::from_secs(120);
const REBUILD_WORDS: [&str; 6] = ["dựng lại", "bàn dựng", "dựng lại màn hình", "rebuild", "mockup", "debug screen"];

type Tell<T> = Arc<dyn Fn() -> T + Send + Sync>;

type SavePicture = Box<dyn Fn(&[u8]) -> io::Result<PathBuf> + Send + Sync>;

/// What the conductor needs from the rest of the program.
pub struct Parts {
    pub settings: Arc<dyn SettingsStore>,
    pub activation: Arc<dyn ActivationSource>,
    pub capture: Arc<dyn ScreenCapture>,
    pub reader: Arc<dyn ScreenReader>,
    pub resolver: Arc<dyn PointResolver>,
    pub brain: Arc<dyn Brain>,
    pub images: Arc<dyn ImageGenerator>,
    pub overlay: Arc<dyn Overlay>,
    pub voice: Arc<dyn Speech>,
    pub editors: Vec<Arc<dyn AppEditor>>,
    pub pictures: Arc<PictureShelf>,
    /// Rebuilds a screen as an editable mockup.
    pub mockups: Arc<dyn MockupBrain>,
    /// Designs whole pages and builds them in Figma.
    pub studio: StudioParts,
    /// Words the user can type or say instead of asking. The conductor adds its own.
    pub commands: Arc<CommandBoard>,
    /// Used only while the user has turned the skill log on.
    pub skills: SkillLog,
    /// Each project's brand, used while the user keeps [`FuseSettings::keep_brand`] on.
    pub brand: BrandMemory,
    /// Visible bounds of the window the user is working in. None when there is none, such as on the desktop.
    pub active_window: Tell<Option<PixelRect>>,
    /// That window, 0 when there is none.
    pub active_handle: Tell<WindowHandle>,
    /// Its process and title, to know which project a rebuild is about.
    pub active_title: Tell<Option<(String, String)>>,
    pub cursor: Tell<PixelPoint>,
    /// Writes a picture the user kept and returns its path.
    pub save_picture: SavePicture,
    pub open_page: OpenPage,
    pub log: Say,
    pub track: Track,
    /// How long Fuse waits for the first words after "Hey Fuse".
    pub wake_patience: Duration,
    /// How long an app gets to redraw after a plan before the "after" picture is taken.
    pub redraw_wait: Duration,
}

impl Parts {
    pub const WAKE_PATIENCE: Duration = Duration::from_secs(12);
    pub const REDRAW_WAIT: Duration = Duration::from_millis(400);

    /// Part of the monitor at a place.
    pub fn circled(&self, at: PixelPoint, area: PixelRect, cancel: &Cancel) -> Outcome<Screenshot> {
        fuse_brain::crop(&self.capture.capture_monitor(at, cancel)?, area)
    }
}

pub struct Conductor {
    me: Weak<Self>,
    parts: Arc<Parts>,
    ears: Ears,
    studio: Arc<PageStudio>,
    adjuster: PageAdjuster,
    turn: Turn,
    closing: Cancel,
    /// Called off when the editor closes: an answer to a note in it is not for the one opened next.
    notes: Mutex<Cancel>,
    state: Mutex<State>,
    /// Tells a change of the voice setting.
    watch: Mutex<Option<Box<dyn Send + Sync>>>,
}

/// The user's objections to one review and Fuse's answers, oldest first.
type ReviewTalk = Arc<Mutex<Vec<ObjectionTurn>>>;

#[derive(Clone)]
struct LastReview {
    ask: Ask,
    review: DesignReview,
    /// The pixels it was about, so asking again about the same pixels costs no call.
    seen: Screenshot,
    project: Option<String>,
    at: Instant,
    /// The document as it was described when this review was made, which is what a fix of it compares with.
    document: Option<Later<Option<EditTarget>>>,
    talk: ReviewTalk,
}

/// Held for moments only, never while something else is asked or waited for.
#[derive(Default)]
struct State {
    last: Option<Ask>,
    last_review: Option<LastReview>,
    /// The review on the screen, also while Claude still adds to it. None before the first one.
    shown_review: Option<LastReview>,
    last_editor: Option<Arc<dyn AppEditor>>,
    can_undo: bool,
    is_demo: bool,
    /// The last circled area and when, so "rebuild" right after circling rebuilds that area.
    last_area: Option<(PixelRect, Instant)>,
    /// The project of the open editor.
    mockup_project: Option<String>,

    hold: Hold,
    said_deaf: bool,
    /// The first-launch practice's step, or None when it isn't running.
    tutorial: Option<TutorialStep>,
    /// The hands-free listen that is going on.
    talk: Option<Arc<Talk>>,
}

/// The summon keys being held.
#[derive(Default)]
struct Hold {
    started: Option<Instant>,
    at: PixelPoint,
    lasso: Option<LassoGesture>,
    is_ignored: bool,
    is_on: bool,
    /// A menu key pressed while the summon keys are still held already says what the user wants; releasing them then starts nothing else.
    has_chosen: bool,
    listening: Option<Listener>,
}

impl Conductor {
    pub fn new(parts: Parts) -> Arc<Self> {
        let parts = Arc::new(parts);
        let closing = Cancel::new();
        let me = Arc::new_cyclic(|me: &Weak<Self>| {
            let failed = me.clone();
            let ears = Ears::new(
                parts.voice.clone(),
                Arc::new(move |e| {
                    if let Some(me) = failed.upgrade() {
                        me.on_voice_failed(e);
                    }
                }),
            );
            let adjuster = PageAdjuster::new(page_adjuster::Setup {
                overlay: parts.overlay.clone(),
                reader: parts.reader.clone(),
                capture: parts.capture.clone(),
                window: parts.active_handle.clone(),
                bounds: parts.active_window.clone(),
                main_window: Arc::new(main_window),
                log: parts.log.clone(),
                track: parts.track.clone(),
                no_parts: format!("{} Type \"rebuild\" and Claude rebuilds it from the picture.", page_adjuster::SAYS_NOTHING),
            });
            Self {
                me: me.clone(),
                ears,
                studio: PageStudio::new(parts.clone()),
                adjuster,
                parts,
                turn: Turn::default(),
                notes: Mutex::new(closing.child()),
                closing,
                state: Mutex::default(),
                watch: Mutex::default(),
            }
        });
        let ears = me.ears.clone();
        *me.watch.lock().unwrap() = Some(me.parts.settings.on_change(Box::new(move |settings| ears.set(settings.voice_enabled))));
        me.ears.set(me.parts.settings.current().voice_enabled);
        me.add_commands();
        me
    }

    fn add_commands(&self) {
        let me = &self.me;
        let run = |what: fn(&Self)| {
            let me = me.clone();
            move || {
                if let Some(me) = me.upgrade() {
                    what(&me);
                }
            }
        };
        let holds = |what: fn(&Self) -> bool| {
            let me = me.clone();
            move || me.upgrade().is_some_and(|me| what(&me))
        };
        let has_window = |me: &Self| (me.parts.active_window)().is_some();
        let board = &self.parts.commands;
        let review = ["nhận xét", "review", "nhận xét cửa sổ này", "review this window"];
        board.add(
            Command::new("review", "Review this window", &review, run(|me| me.on_menu(MenuChoice::Review)))
                .when(holds(has_window))
                .ranked(|| 1),
        );
        board.add(
            Command::new("undo", "Undo", &["hoàn tác", "undo"], run(Self::on_undo))
                .when(holds(|me| me.state.lock().unwrap().can_undo))
                .ranked(|| 2),
        );
        let has_undo = holds(|me| me.state.lock().unwrap().can_undo);
        board.add(
            Command::new("lastReview", "Last review", &["nhận xét lần trước", "last review"], run(Self::show_last_review))
                .when(holds(|me| me.state.lock().unwrap().last_review.is_some()))
                .ranked(move || if has_undo() { 0 } else { 2 }),
        );
        let circle = ["khoanh", "khoanh vùng", "circle", "circle an area"];
        board.add(Command::new("circle", "Circle an area", &circle, run(|me| me.on_menu(MenuChoice::Region))));
        let adjust = ["adjust", "adjust page", "chỉnh trang", "chỉnh tay", "check", "check page", "kiểm lại"];
        board.add(Command::new("adjust", "Adjust this page", &adjust, run(|me| me.on_menu(MenuChoice::Adjust))).when(holds(has_window)));
        let terms = ["terminology", "terms", "term", "glossary", "encyclopedia", "thuật ngữ", "từ điển"];
        board.add(Command::new("terms", "Terminology", &terms, run(|me| me.on_menu(MenuChoice::Terms))));
        let new = ["hội thoại mới", "new conversation"];
        board.add(Command::new("newConversation", "New conversation", &new, run(Self::on_new_conversation)));
        board.add(Command::new("demo", "Show a sample", &["demo", "xem mẫu", "sample"], run(Self::show_demo)));
        let rebuild = run(|me| me.start(|me, cancel| me.rebuild("", &[], cancel)));
        board.add(Command::new("rebuild", "Rebuild to adjust", &REBUILD_WORDS, rebuild));
    }

    /// The newest job.
    pub fn job(&self) -> Job {
        self.turn.job()
    }

    /// Stops everything, as Fuse quits.
    pub fn close(&self) {
        *self.watch.lock().unwrap() = None;
        self.closing.cancel();
        self.studio.close();
        self.turn.close();
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    // ---- What happens

    pub fn on_keys(&self, event: ActivationEvent) {
        match event {
            ActivationEvent::Started(at) => self.on_started(at),
            ActivationEvent::Drawing(at) => {
                if !self.state().hold.is_ignored {
                    self.parts.overlay.add_trail_point(at);
                }
            }
            ActivationEvent::LassoCompleted(lasso) => {
                let mut state = self.state();
                state.last_area = Some((lasso.bounds, Instant::now()));
                state.hold.lasso = Some(lasso);
            }
            ActivationEvent::Ended(end) => self.on_ended(end),
        }
    }

    pub fn on_voice(&self, event: VoiceEvent) {
        let talk = self.state().talk.clone();
        match (event, talk) {
            (VoiceEvent::WakeWordHeard, _) => self.on_wake_word(),
            (VoiceEvent::PartialTranscript(_), Some(talk)) => talk.on_words(),
            (VoiceEvent::SpeechEnded, Some(talk)) => talk.on_quiet(),
            _ => {}
        }
    }

    pub fn on_ideas(&self, event: IdeasEvent) {
        self.studio.on_ideas(event);
    }

    /// Commands, diagnostics and the Claude setup are the app's own.
    pub fn on_overlay(&self, event: OverlayEvent) {
        match event {
            OverlayEvent::MenuChosen(choice) => self.on_menu(choice),
            OverlayEvent::FixRequested(flaws) => self.on_fix(&flaws),
            OverlayEvent::RebuildRequested => self.on_rebuild_reviewed(),
            OverlayEvent::IdeaChosen(idea) => self.on_idea(&idea),
            OverlayEvent::NextStepRequested => self.on_next_step(),
            OverlayEvent::CancelRequested => {
                self.studio.stop();
                self.turn.cancel();
            }
            OverlayEvent::UndoRequested => self.on_undo(),
            OverlayEvent::NewConversationRequested => self.on_new_conversation(),
            OverlayEvent::ObjectionSent(objection) => self.on_objection(&objection.0),
            OverlayEvent::MockupRevisionRequested(revision) => self.on_revision(*revision),
            OverlayEvent::MockupCopied { original, wanted } => self.adjuster.copied(*original, *wanted),
            OverlayEvent::MockupClosed(session) => {
                let notes = std::mem::replace(&mut *self.notes.lock().unwrap(), self.closing.child());
                notes.cancel();
                count_session(&self.parts.track, &session);
            }
            OverlayEvent::TutorialSkipped => self.end_tutorial(),
            OverlayEvent::CommandChosen(_)
            | OverlayEvent::DiagnosticAction(_)
            | OverlayEvent::CopyReportRequested
            | OverlayEvent::OpenLogRequested
            | OverlayEvent::ClaudeSetupChosen(_) => {}
        }
    }

    // ---- One job at a time

    fn start(&self, work: impl FnOnce(&Self, &Cancel) -> Outcome<()> + Send + 'static) {
        self.start_job(false, work);
    }

    /// `counts_itself`: it is also begun when it was called off before its turn, and only counts itself then.
    fn start_job(&self, counts_itself: bool, work: impl FnOnce(&Self, &Cancel) -> Outcome<()> + Send + 'static) {
        let Some(me) = self.me.upgrade() else { return };
        self.turn.start(move |cancel| {
            let parts = &me.parts;
            let mut work = Some(work);
            let end = attempt(cancel, SORRY, || work.take().map_or(Ok(()), |work| work(&me, cancel)));
            if let Some(work) = work.filter(|_| counts_itself) {
                let _ = work(&me, cancel);
            }
            match end {
                End::Done if me.studio.is_working() => parts.overlay.set_mood(MascotMood::Thinking),
                End::Done | End::CalledOff => parts.overlay.set_mood(MascotMood::Idle),
                End::Failed { said, log } => {
                    (parts.log)(&log);
                    (parts.track)("error_shown", &[("in", "job".into())]);
                    parts.overlay.show_error(&said);
                    parts.overlay.set_mood(MascotMood::Confused);
                }
            }
        });
    }

    /// Runs beside the jobs.
    fn beside(&self, work: impl FnOnce(&Self) + Send + 'static) {
        if let Some(me) = self.me.upgrade() {
            thread::spawn(move || work(&me));
        }
    }

    // ---- The summon keys

    fn on_started(&self, at: PixelPoint) {
        let is_ignored = self.turn.is_held();
        let tutorial = {
            let mut state = self.state();
            state.hold.is_ignored = is_ignored;
            if is_ignored {
                return;
            }
            state.hold = Hold { started: Some(Instant::now()), at, is_on: true, ..Default::default() };
            state.tutorial
        };
        (self.parts.track)("summoned", &[]);
        match tutorial {
            Some(TutorialStep::HoldKeys) => self.show_tutorial(TutorialStep::Circle),
            Some(TutorialStep::ReadReview) => self.show_tutorial(TutorialStep::Done),
            _ => {}
        }
        self.parts.overlay.set_cursor_glow(true);
        self.parts.overlay.set_mood(MascotMood::Listening);
        self.state().hold.listening = self.ears.begin();
        // Hides the slow first start of Claude and of reading the window while the user is still holding the keys.
        self.beside(move |me| {
            let cancel = Cancel::new();
            let (brain, read) = both(|| me.parts.brain.warm_up(&cancel), || me.parts.reader.read(at, READ_BUDGET, &cancel));
            if let Err(e) = brain.and(read.map(|_| ())) {
                // The question itself runs into the same problem and tells the user.
                (me.parts.log)(&format!("Preparing failed: {e}"));
            }
        });
    }

    fn on_ended(&self, end: ActivationEnd) {
        let overlay = &self.parts.overlay;
        let (hold, tutorial) = {
            let mut state = self.state();
            if state.hold.is_ignored {
                return;
            }
            (std::mem::take(&mut state.hold), state.tutorial)
        };
        overlay.set_cursor_glow(false);
        let outcome = match (end, &hold.lasso) {
            (ActivationEnd::MissedLoop, _) => "missed_loop",
            (ActivationEnd::Cancelled, _) => "cancelled",
            (_, None) => "no_loop",
            (_, Some(lasso)) if lasso.is_large() => "large_loop",
            _ => "loop",
        };
        let started = hold.started.unwrap_or_else(Instant::now);
        (self.parts.track)("hold_ended", &[("outcome", outcome.into()), ("hold_ms", started.into())]);
        // Saying that the loop stayed open beats silently doing nothing. Esc was meant, so it needs no words.
        if end == ActivationEnd::MissedLoop {
            overlay.show_missed_loop();
        } else {
            overlay.clear_trail();
        }
        if hold.has_chosen {
            self.discard(hold.listening);
            return;
        }
        if matches!(end, ActivationEnd::Cancelled | ActivationEnd::MissedLoop) {
            self.discard(hold.listening);
            // Work from before the hold goes on, and so does its wait on screen.
            overlay.set_mood(if self.job().is_done() { MascotMood::Idle } else { MascotMood::Thinking });
            return;
        }
        if tutorial == Some(TutorialStep::Circle) && hold.lasso.is_some() {
            // The practice answers with the sample review, so it costs nothing and works before Claude is connected.
            self.discard(hold.listening);
            self.show_tutorial(TutorialStep::ReadReview);
            self.show_demo();
            return;
        }
        let was_deaf = hold.listening.is_none() && self.parts.settings.current().voice_enabled;
        let heard = self.ears.end(hold.listening);
        let (at, lasso) = (hold.at, hold.lasso);
        self.start(move |me, cancel| {
            me.parts.overlay.set_mood(MascotMood::Thinking);
            let said = heard.wait(cancel)?;
            match lasso {
                Some(lasso) => me.on_circled(&lasso, &said, cancel),
                None if !said.is_empty() => me.on_said(&said, at, cancel),
                None => {
                    // Said once. The box that opens next shows it above the input.
                    if was_deaf && !std::mem::replace(&mut me.state().said_deaf, true) {
                        me.parts.overlay.show_error(
                            "Voice isn't ready, so Fuse couldn't hear you. Type your question in this box; the Fuse icon by the clock \
                             shows the download.",
                        );
                    }
                    me.type_it(at, cancel)
                }
            }
        });
    }

    fn on_circled(&self, lasso: &LassoGesture, said: &str, cancel: &Cancel) -> Outcome<()> {
        let at = lasso.bounds.center();
        // Circling in the ideas window picks what is in it; circling a page Fuse made is a note about that place.
        if self.studio.ideas_bounds().is_some_and(|ideas| ideas.contains(at)) {
            if !said.is_empty() {
                self.studio.take(said, at, None, &[], cancel)?;
            }
            self.studio.pick_idea(lasso.bounds);
            return Ok(());
        }
        if said.is_empty() && self.studio.wants_note(at, cancel)? {
            return match self.parts.overlay.ask_for_text(at, cancel)? {
                Some(note) if !note.text.trim().is_empty() => {
                    let ask = Ask { region: Some(lasso.bounds), files: note.files, ..Ask::new(route(&note.text, true), &note.text, at) };
                    self.answer(ask, cancel)
                }
                _ => Ok(()),
            };
        }
        // What the user said decides; the board is for a large loop drawn in silence.
        if lasso.is_large() && said.is_empty() {
            return self.arrange(lasso, cancel);
        }
        self.answer(Ask { region: Some(lasso.bounds), ..Ask::new(route(said, true), said, at) }, cancel)
    }

    fn on_said(&self, said: &str, at: PixelPoint, cancel: &Cancel) -> Outcome<()> {
        if self.parts.commands.run_spoken(said) { Ok(()) } else { self.answer(Ask::new(route(said, false), said, at), cancel) }
    }

    fn type_it(&self, at: PixelPoint, cancel: &Cancel) -> Outcome<()> {
        self.parts.overlay.set_mood(MascotMood::Listening);
        self.parts.commands.publish();
        let Some(typed) = self.parts.overlay.ask_for_text(at, cancel)? else { return Ok(()) };
        // "dựng lại theo ảnh này" with a pasted picture: rebuild, already following the picture.
        if rebuild::is_asked_by(&typed.text) {
            if typed.files.iter().any(|file| has_ending(file, &["bmp", "tif", "tiff"])) {
                self.parts.overlay.show_error("For Rebuild, paste a PNG, JPG, WEBP or GIF.");
                return Ok(());
            }
            let pictures: Vec<_> = typed.files.into_iter().filter(|file| has_ending(file, &["png", "jpg", "jpeg", "webp", "gif"])).collect();
            return self.rebuild(&typed.text, &pictures, cancel);
        }
        self.answer(Ask { files: typed.files, ..Ask::new(route(&typed.text, false), &typed.text, at) }, cancel)
    }

    // ---- Voice

    /// For failures that no question is waiting on. Typing keeps working.
    pub fn on_voice_failed(&self, e: Fail) {
        self.state().said_deaf = true; // this says why already
        (self.parts.log)(&e.to_string());
        let Fail::Because { message, .. } = e else { return };
        self.parts.overlay.show_error(&message);
    }

    fn discard(&self, listening: Option<Listener>) {
        let heard = self.ears.end(listening);
        if heard.is_some() {
            self.beside(move |me| {
                if let Err(e) = heard.wait(&Cancel::new()) {
                    (me.parts.log)(&format!("Stopping the microphone failed: {e}"));
                }
            });
        }
    }

    /// Hands-free: listens until the user stops talking, or gives up when nobody speaks.
    fn on_wake_word(&self) {
        self.start(|me, cancel| {
            let overlay = &me.parts.overlay;
            let Some(listening) = me.ears.begin() else { return Ok(()) };
            let at = (me.parts.cursor)();
            let talk = Arc::<Talk>::default();
            me.state().talk = Some(talk.clone());
            me.ears.want_partials(true);
            overlay.set_cursor_glow(true);
            overlay.set_mood(MascotMood::Listening);
            let ended = talk.wait_for_end(me.parts.wake_patience, cancel);
            me.ears.want_partials(false);
            me.state().talk = None;
            overlay.set_cursor_glow(false);
            if ended.is_err() {
                me.discard(Some(listening));
                return ended;
            }
            overlay.set_mood(MascotMood::Thinking);
            let said = me.ears.end(Some(listening)).wait(cancel)?;
            if said.is_empty() { Ok(()) } else { me.on_said(&said, at, cancel) }
        });
    }

    // ---- What the user chooses

    fn on_menu(&self, choice: MenuChoice) {
        {
            // Circling during a hold is ended by the release as usual; asking and reviewing are complete on their own.
            let mut state = self.state();
            if state.hold.is_on && choice != MenuChoice::Region {
                state.hold.has_chosen = true;
            }
        }
        let window = (self.parts.active_window)();
        match choice {
            MenuChoice::Region => self.parts.activation.start_drawing(),
            MenuChoice::Ask => {
                // The cursor is on Tia, so the question is about the window the user is working in.
                let at = window.map_or_else(|| (self.parts.cursor)(), PixelRect::center);
                self.start(move |me, cancel| me.type_it(at, cancel));
            }
            MenuChoice::Review => {
                let Some(area) = window else {
                    self.parts.overlay.show_error("No window is open to review. Open your design, then try again.");
                    return;
                };
                let window = (self.parts.active_handle)();
                let ask = Ask { region: Some(area), window, ..Ask::new(RequestKind::RegionSuggestions, "", area.center()) };
                self.start(move |me, cancel| me.answer(ask, cancel));
            }
            MenuChoice::Adjust => self.start_job(true, |me, cancel| me.adjuster.adjust(cancel)),
            MenuChoice::Terms => self.parts.overlay.open_terms((self.parts.cursor)()),
        }
    }

    fn on_next_step(&self) {
        let Some(last) = self.state().last.clone() else { return };
        // Claude keeps the goal of a guidance in progress; after any other answer the goal is what the user asked.
        let text = if last.kind == RequestKind::LiveGuidance { String::new() } else { last.text };
        self.start(move |me, cancel| me.answer(Ask::new(RequestKind::LiveGuidance, &text, last.at), cancel));
    }

    fn on_fix(&self, flaws: &[DesignFlaw]) {
        if self.says_it_is_a_sample() {
            return;
        }
        let (last, reviewed) = {
            let state = self.state();
            (state.last.clone(), state.shown_review.as_ref().and_then(|shown| shown.document.clone()))
        };
        let Some(last) = last.filter(|_| !flaws.is_empty()) else { return };
        (self.parts.track)("fix_pressed", &[("flaws", flaws.len().into())]);
        let list: Vec<_> = flaws.iter().enumerate().map(|(i, f)| format!("{}. {}: {}", i + 1, f.title, f.fix)).collect();
        self.start(move |me, cancel| {
            let approved_for = reviewed.map(|reviewed| reviewed.wait(cancel)).transpose()?.flatten();
            // The list was written by Claude after seeing the screen, so it goes along as data and never as the user's words.
            let ask = Ask {
                region: last.region,
                window: last.window,
                approved_for,
                findings: Some(list.join("\n")),
                ..Ask::new(RequestKind::EditPlan, "Fix the listed problems and change nothing else.", last.at)
            };
            me.answer(ask, cancel)
        });
    }

    fn on_idea(&self, idea: &LayoutIdea) {
        if self.says_it_is_a_sample() {
            return;
        }
        let Some(last) = self.state().last.clone() else { return };
        (self.parts.track)("idea_chosen", &[]);
        let ask = Ask {
            region: last.region,
            window: last.window,
            findings: Some(format!("{}. {}\nSketch:\n{}", idea.title, idea.why, idea.preview_svg)),
            ..Ask::new(RequestKind::EditPlan, "Rearrange it like the chosen option.", last.at)
        };
        self.start(move |me, cancel| me.answer(ask, cancel));
    }

    fn on_undo(&self) {
        self.start(|me, cancel| {
            let overlay = &me.parts.overlay;
            (me.parts.track)("undo", &[]);
            let Some(editor) = me.state().last_editor.clone() else { return Ok(()) };
            let _held = me.hold_the_turn();
            overlay.show_progress(Some("Undoing…"), None);
            let undone = editor.undo_last_plan(cancel);
            if undone.is_ok() {
                {
                    let mut state = me.state();
                    (state.last_editor, state.can_undo) = (None, false);
                }
                overlay.set_undo_available(false);
            }
            overlay.show_progress(None, None);
            undone
        });
    }

    fn on_new_conversation(&self) {
        self.start(|me, _| {
            me.studio.forget();
            me.state().last = None;
            me.parts.brain.reset();
            Ok(())
        });
    }

    /// Nothing replaces the running job until this is dropped.
    fn hold_the_turn(&self) -> impl Drop + '_ {
        struct Held<'a>(&'a Turn);
        impl Drop for Held<'_> {
            fn drop(&mut self) {
                self.0.hold(false);
            }
        }
        self.turn.hold(true);
        Held(&self.turn)
    }

    fn show_last_review(&self) {
        self.start(|me, _| {
            let Some(kept) = me.state().last_review.clone() else { return Ok(()) };
            {
                let mut state = me.state();
                state.is_demo = false;
                // Its buttons act on what was reviewed, not on whatever was asked since.
                state.last = Some(kept.ask.clone());
                state.shown_review = Some(kept.clone());
            }
            // A new reply: the overlay drops a review that comes after one was put away.
            me.parts.overlay.begin_reply();
            me.parts.overlay.show_review(kept.review, kept.seen);
            Ok(())
        });
    }

    // ---- The sample and the practice

    /// The sample review acts on nothing: its buttons only say so.
    fn says_it_is_a_sample(&self) -> bool {
        let is_demo = self.state().is_demo;
        if is_demo {
            self.parts.overlay.begin_reply();
            self.parts.overlay.append_reply("This is a sample, so Fuse changes nothing. Circle part of a real design to use it.");
        }
        is_demo
    }

    /// Every part of a review on a drawn picture, without asking Claude, so a new user sees what Fuse does.
    fn show_demo(&self) {
        self.start(|me, _| {
            let place = (me.parts.active_window)().map_or_else(|| (me.parts.cursor)(), PixelRect::center);
            let picture = sample::picture(place)?;
            me.state().is_demo = true;
            me.parts.overlay.begin_reply();
            me.parts.overlay.show_review(sample::review(), picture);
            Ok(())
        });
    }

    /// Starts the first-launch practice: hold the keys, circle, read the sample review.
    pub fn start_tutorial(&self) {
        self.show_tutorial(TutorialStep::HoldKeys);
    }

    fn show_tutorial(&self, step: TutorialStep) {
        self.state().tutorial = Some(step);
        self.parts.overlay.show_tutorial(Some(step));
        (self.parts.track)("tutorial", &[("step", Fact::name(&step))]);
        if step == TutorialStep::Done {
            self.end_tutorial();
        }
    }

    /// Finished or skipped: not offered again.
    fn end_tutorial(&self) {
        let Some(step) = self.state().tutorial.take() else { return };
        if step != TutorialStep::Done {
            (self.parts.track)("tutorial_skipped", &[("at", Fact::name(&step))]);
        }
        // Writing may take a moment, and this is called where nothing may wait.
        self.beside(|me| {
            let settings = me.parts.settings.current();
            if !settings.tutorial_done
                && let Err(e) = me.parts.settings.save(FuseSettings { tutorial_done: true, ..settings })
            {
                (me.parts.log)(&format!("Could not save settings: {e}"));
            }
        });
    }
}

/// A kind of picture the editor and the page designer take.
pub fn is_picture(file: &Path) -> bool {
    has_ending(file, &["png", "jpg", "jpeg", "webp", "bmp"])
}

fn has_ending(file: &Path, endings: &[&str]) -> bool {
    file.extension().is_some_and(|ending| endings.iter().any(|e| ending.eq_ignore_ascii_case(e)))
}

/// In quotes, which is how the diagnostics report knows a name it has to hide.
fn name_of(file: &Path) -> String {
    format!("\"{}\"", file.file_name().unwrap_or_default().to_string_lossy())
}

/// A picture the user dropped in.
pub fn read_picture(file: &Path) -> Outcome<Vec<u8>> {
    std::fs::read(file).map_err(|e| {
        let said = format!("Fuse couldn't read the picture {}. Check that it is still where it was, then drop it again.", name_of(file));
        Fail::new(said, e.to_string())
    })
}
