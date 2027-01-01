//! Tia, her panels and everything drawn on the screen, on the UI thread. [`crate::FuseOverlay`] is this from any thread.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use fuse_contracts::*;
use fuse_ui::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

use crate::away::away;
use crate::board::model::State as BoardState;
use crate::board::window::BoardWindow;
use crate::drawing::fresh_eyes::FreshView;
use crate::drawing::marks::CanvasMark;
use crate::island::view::{IslandState, hover_for};
use crate::layer::{LayerEvent, ScreenLayer};
use crate::mockups::window::{self, MockupWindow};
use crate::panels::ask::{self, Draft};
use crate::panels::controls::{bold, spec};
use crate::panels::cord::{Cord, CordEnd};
use crate::panels::factory::{self, Action, Reply};
use crate::panels::host::PanelHost;
use crate::panels::pasting::Pasting;
use crate::panels::review::{self, ReviewPanel, ShownFlaw};
use crate::panels::setup;
use crate::panels::view::{Act, PanelView};
use crate::panels::words::{fill, get};
use crate::placement::{self, monitor_at, overlap, to_screen};
use crate::sounds::{SoundPlayer, SoundSettings, Sounds, UiMoment};
use crate::stage::{KeyWatch, Layer, Stage, StageEvent, Surface, Watch};
use crate::tutorial::TutorialCard;

/// The command the app publishes for rebuilding the area just reviewed.
const REBUILD_COMMAND: &str = "rebuild";
/// How long "connected" stays before its panel closes itself: long enough to read the line and the usage notice under it.
pub const SETUP_READY_STAYS: Duration = Duration::from_secs(5);
/// How long Tia's one line stays, when the app does not say.
pub const HELLO_STAYS: Duration = Duration::from_secs(6);
/// A different one each time, so the words and the dropping of files are found without a button for them.
const HINTS: [&str; 4] = ["AskHint", "AskHintWords", "AskHintFiles", "AskHintKeys"];

type Copied = Result<(), String>;
pub type CopyForAi = Rc<dyn Fn(&Image, &str) -> Copied>;
type Practice = (Rc<TutorialCard>, Rc<dyn Surface>);

/// What reaches beyond Fuse's own windows. Tests give their own, so they never touch the user's clipboard, folders or browser.
pub struct Outside {
    pub events: Sink<OverlayEvent>,
    /// A line for the app's log, in English.
    pub noted: Sink<String>,
    pub copy: Box<dyn Fn(&str) -> Copied>,
    /// Puts a picture and its brief on the clipboard as one copy, so a chat takes the picture and a terminal takes the words.
    pub copy_for_ai: CopyForAi,
    pub pasting: Rc<Pasting>,
    /// Where copied pages are saved as files.
    pub export_folder: PathBuf,
}

type Panel = Rc<PanelView>;
type Slot = RefCell<Option<Panel>>;
pub type Done<T> = Box<dyn FnOnce(Outcome<T>)>;

struct Question {
    id: u64,
    panel: Panel,
    /// Runs as it goes, before its answer is given.
    closed: Box<dyn FnOnce()>,
    /// Gives its answer: what dismissing means, or that it was called off.
    give_up: Box<dyn FnOnce(bool)>,
}

/// The answer being given.
enum Answering {
    /// Nothing but the wait is there yet.
    Waiting(Panel),
    Said(Reply),
}

impl Answering {
    fn panel(&self) -> &Panel {
        match self {
            Self::Waiting(panel) => panel,
            Self::Said(reply) => &reply.panel,
        }
    }
}

#[derive(Clone)]
struct Running {
    plan: EditPlan,
    finished: usize,
    is_stopped: bool,
}

/// A board closed without being used, until the next one opens.
struct KeptBoard {
    screen: PixelRect,
    size: (i32, i32),
    region: PixelRect,
    state: BoardState,
}

impl KeptBoard {
    /// The same picture size on the same screen, and mostly the same area.
    fn fits(&self, shot: &Screenshot, region: PixelRect) -> bool {
        if (shot.screen_bounds, (shot.width, shot.height)) != (self.screen, self.size) {
            return false;
        }
        let (a, b) = (region, self.region);
        let wide = (a.right().min(b.right()) - a.x.max(b.x)).max(0) as f64;
        let high = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0) as f64;
        let area = |r: PixelRect| r.width as f64 * r.height as f64;
        wide * high >= 0.7 * (area(a) + area(b) - wide * high)
    }
}

pub struct Front {
    me: Weak<Self>,
    settings: Arc<dyn SettingsStore>,
    images: Option<Arc<dyn ImageGenerator>>,
    stage: Rc<dyn Stage>,
    outside: Outside,
    /// Adjust page is all Fuse does: the island has no menu, and a click on it adjusts the page.
    adjust_only: bool,
    pub layer: Rc<ScreenLayer>,
    pub host: Rc<PanelHost>,
    sounds: Sounds,

    // What is open, front to back. The front one is shown; closing it brings back the one behind.
    question: RefCell<Option<Question>>,
    setup: Slot,
    progress: Slot,
    /// Laid over the result: help asked for while a review is open gives the review back.
    welcome: Slot,
    /// A review, an error, a bubble.
    result: Slot,
    /// The diagnostics last shown, open or not.
    diagnostics: Slot,
    reply: RefCell<Option<Answering>>,
    hello: Slot,

    next_question: Cell<u64>,
    reply_text: RefCell<String>,
    /// The guide step being shown, counted from 1 while the user keeps pressing Next; None outside a guide.
    guide_step: Cell<Option<usize>>,
    guide_steps: Cell<usize>,
    is_next_asked: Cell<bool>,
    ignores_reply: Cell<bool>,
    plan: RefCell<Option<Running>>,
    /// The bubble that offers to undo the last plan, with its sentence, so it can be made again when a comparison arrives for it.
    undo_bubble: RefCell<Option<(Panel, String)>>,
    comparison: RefCell<Option<(Screenshot, Screenshot)>>,
    /// An error that only tells, with no Undo on it.
    plain_error: RefCell<Option<(Panel, String)>>,
    draft: Rc<Draft>,
    commands: RefCell<Vec<CommandEntry>>,
    asked: Cell<usize>,
    kept_board: RefCell<Option<KeptBoard>>,

    /// The review of the current reply. It is shown as soon as its flaws are known and updated when the rest arrives.
    review: RefCell<Option<Rc<ReviewPanel>>>,
    is_review_done: Cell<bool>,
    reviewed: RefCell<Option<Screenshot>>,

    /// What the setup panel shows.
    setup_now: RefCell<Option<ClaudeSetup>>,
    setup_closing: RefCell<Option<Timer>>,
    hello_closing: RefCell<Option<Timer>>,
    tutorial: RefCell<Option<Practice>>,
    mockup: RefCell<Option<Rc<MockupWindow>>>,
    /// The page editor is open, for whoever asks from another thread.
    is_editing: Arc<AtomicBool>,
    /// A queued answer belongs only to the editor that was open when it was posted.
    pub(crate) editor_generation: Arc<AtomicUsize>,

    menu: RefCell<Vec<Watch>>,
    is_menu_held: Cell<bool>,
    /// Menu keys the user was told about in this run.
    said_taken: RefCell<HashSet<String>>,
    escape: RefCell<Option<Watch>>,
    is_closed: Cell<bool>,
    _display: RefCell<Option<Watch>>,
}

impl Front {
    /// `images` lets the board fill holes with a generated picture. Without it that button is not offered.
    pub fn new(
        settings: Arc<dyn SettingsStore>,
        images: Option<Arc<dyn ImageGenerator>>,
        stage: Rc<dyn Stage>,
        player: impl SoundPlayer + 'static,
        adjust_only: bool,
        outside: Outside,
    ) -> Outcome<Rc<Self>> {
        let layer = ScreenLayer::new(stage.clone())?;
        if adjust_only {
            layer.island().set_offer("IslandAdjust");
        }
        let host = PanelHost::new(stage.clone(), layer.clone())?;
        let heard = settings.clone();
        let sounds = Sounds::new(player, move || {
            let now = heard.current();
            SoundSettings { is_on: now.sound_enabled, volume: now.sound_volume }
        });
        let now = settings.current();
        layer.settle(now.island_edge, now.island_at);
        let front = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            settings,
            images,
            stage,
            outside,
            adjust_only,
            layer,
            host,
            sounds,
            question: RefCell::default(),
            setup: RefCell::default(),
            progress: RefCell::default(),
            welcome: RefCell::default(),
            result: RefCell::default(),
            diagnostics: RefCell::default(),
            reply: RefCell::default(),
            hello: RefCell::default(),
            next_question: Cell::default(),
            reply_text: RefCell::default(),
            guide_step: Cell::default(),
            guide_steps: Cell::default(),
            is_next_asked: Cell::default(),
            ignores_reply: Cell::default(),
            plan: RefCell::default(),
            undo_bubble: RefCell::default(),
            comparison: RefCell::default(),
            plain_error: RefCell::default(),
            draft: Rc::default(),
            commands: RefCell::default(),
            asked: Cell::default(),
            kept_board: RefCell::default(),
            review: RefCell::default(),
            is_review_done: Cell::default(),
            reviewed: RefCell::default(),
            setup_now: RefCell::default(),
            setup_closing: RefCell::default(),
            hello_closing: RefCell::default(),
            tutorial: RefCell::default(),
            mockup: RefCell::default(),
            is_editing: Arc::default(),
            editor_generation: Arc::default(),
            menu: RefCell::default(),
            is_menu_held: Cell::default(),
            said_taken: RefCell::default(),
            escape: RefCell::default(),
            is_closed: Cell::default(),
            _display: RefCell::default(),
        });
        front.listen();
        Ok(front)
    }

    fn listen(&self) {
        let me = self.me.clone();
        self.layer.listen(move |event| {
            if let Some(front) = me.upgrade() {
                front.heard(event);
            }
        });
        let me = self.me.clone();
        self.host.on_showing(move || {
            if let Some(front) = me.upgrade() {
                front.menu_makes_way();
            }
        });
        let noted = self.outside.noted.clone();
        self.host.on_noted(move |line| noted(line));
        // Any button or keycap clicks as it is pressed, by the pointer or by Space and Enter.
        for root in [self.host.root(), self.layer.island().root()] {
            let me = self.me.clone();
            let _ = root.clone().on_first(move |root, event| {
                if let (Some(front), Some(host)) = (me.upgrade(), root.host()) {
                    front.pressed(&host, event);
                }
                false
            });
        }
        let me = self.me.clone();
        let display = self.stage.on_event(Rc::new(move |event| {
            if let (StageEvent::DisplayChanged, Some(front)) = (event, me.upgrade()) {
                front.place_tutorial();
            }
        }));
        *self._display.borrow_mut() = Some(display);
    }
    fn heard(&self, event: LayerEvent) {
        match event {
            LayerEvent::TiaClicked => self.tia_clicked(),
            LayerEvent::TiaMoved => self.host.follow(),
            LayerEvent::Chosen(choice) => self.choose(choice),
            LayerEvent::Moment(moment) => self.sounds.play(moment),
            LayerEvent::IslandDropped(edge, at) => self.keep_island_place(edge, at),
            LayerEvent::Noted(line) => self.note(line),
        }
    }
    fn pressed(&self, host: &Rc<Host>, event: &Event) {
        let on = match event {
            Event::Down { button: Button::Left, .. } => host.under_pointer().into_iter().next(),
            Event::KeyDown { key: Key::SPACE | Key::ENTER, is_repeat: false, .. } => host.focused(),
            _ => None,
        };
        let is_button = |el: &El| matches!(el.get_role(), Role::Button | Role::CheckBox | Role::Radio | Role::Tab) && el.is_enabled();
        if on.is_some_and(|el| el.ancestors().any(|el| is_button(&el))) {
            self.sounds.play(UiMoment::ButtonPressed);
        }
    }

    pub fn is_editing(&self) -> &Arc<AtomicBool> {
        &self.is_editing
    }
    pub fn note(&self, line: impl Into<String>) {
        (self.outside.noted)(line.into());
    }
    fn tell(&self, event: OverlayEvent) {
        (self.outside.events)(event);
    }
    /// The app gets control with the user's own window in front, so what it captures or edits is theirs.
    fn raise(&self, event: OverlayEvent) {
        self.host.release_focus();
        self.tell(event);
    }
    fn act(&self, act: impl Fn(&Self) + 'static) -> Act {
        let me = self.me.clone();
        Rc::new(move || {
            if let Some(front) = me.upgrade() {
                act(&front);
            }
        })
    }
    /// The same for what is called with something.
    fn with<T>(&self, act: impl Fn(&Self, T) + 'static) -> impl Fn(T) + 'static {
        let me = self.me.clone();
        move |given| {
            if let Some(front) = me.upgrade() {
                act(&front, given);
            }
        }
    }
    fn cord(&self, after: Option<&Cord>) -> Rc<Cord> {
        Cord::new(self.stage.is_motion_on(), after)
    }

    pub fn settings_changed(&self, now: &FuseSettings) {
        self.layer.settle(now.island_edge, now.island_at);
        if let Some(mockup) = self.mockup() {
            mockup.view.keep_clear_of(now.island_edge, now.island_at);
        }
    }

    /// The user dragged the island there: it is there the next time too.
    fn keep_island_place(&self, edge: ScreenEdge, at: f64) {
        let (settings, me) = (self.settings.clone(), self.me.clone());
        away(
            move || settings.save(FuseSettings { island_edge: edge, island_at: at, ..settings.current() }),
            move |saved| {
                if let (Err(why), Some(front)) = (saved, me.upgrade()) {
                    front.note(format!("The island's place could not be saved: {why}"));
                    front.show_error(get("IslandPlaceNotSaved"));
                }
            },
        );
    }

    // ---- Screen

    pub fn set_cursor_glow(&self, is_on: bool) {
        // The keys are held: the welcome has done its job.
        if is_on {
            self.close_welcome();
            // Called again: what was marked for the last answer may be long gone, and a new question gets new marks.
            if self.result.borrow().is_none() {
                self.layer.show_marks(vec![]);
            }
            self.layer.set_last_loop(None);
        }
        self.layer.set_glow(is_on);
        // The menu that opens while the keys are held answers 1, 2 and 3 with them still down. Letting go puts it away.
        if is_on && self.layer.island().state() == IslandState::Menu {
            self.watch_menu_keys(summoned(self.settings.current().summon_key));
        } else if !is_on && self.is_menu_held.get() {
            self.close_menu();
        }
    }
    pub fn show_missed_loop(&self) {
        self.layer.miss_trail(get("MissedLoop"));
    }
    pub fn set_mood(&self, mood: MascotMood) {
        self.layer.set_mood(mood);
        // Every job ends at rest or confused, also one that was cancelled and says nothing else.
        let is_over = matches!(mood, MascotMood::Idle | MascotMood::Confused);
        if is_over || mood == MascotMood::Thinking {
            let review = self.review.borrow().clone();
            if let Some(review) = review {
                review.working(mood == MascotMood::Thinking);
            }
        }
        // A wait whose job ended without a word, such as one another command took the place of, would stay for good.
        if is_over && self.is_waiting() {
            self.reply.take();
            self.refresh();
        }
    }
    fn is_waiting(&self) -> bool {
        matches!(&*self.reply.borrow(), Some(Answering::Waiting(_)))
    }
    fn with_reply(&self, act: impl FnOnce(&Reply)) {
        if let Some(Answering::Said(reply)) = &*self.reply.borrow() {
            act(reply);
        }
    }

    /// `done` runs once the brush has painted the target, or when something else took its place. The answer is for
    /// [`ScreenLayer::cancel_pointing`].
    pub fn point_at(&self, target: PixelRect, done: Done<()>) -> u64 {
        self.with_reply(|reply| reply.next.el.show(false));
        self.guide_steps.set(self.guide_steps.get() + 1);
        self.guide_step.set(Some(self.guide_steps.get()));
        self.with_reply(|reply| reply.set_step(self.guide_step.get()));
        let me = self.me.clone();
        self.layer.point_at(target, move || {
            if let Some(front) = me.upgrade().filter(|front| front.layer.is_pointing()) {
                front.with_reply(|reply| reply.next.el.show(true));
            }
            done(Ok(()));
        })
    }
    pub fn show_marks(&self, source: &Screenshot, marks: Vec<ScreenMark>) {
        let drawn = marks.into_iter().map(|mark| {
            let color = mark.color_hex.as_deref().filter(|hex| !hex.trim().is_empty()).and_then(|hex| {
                let color = read_color(hex);
                if color.is_none() {
                    self.note(format!("\"{hex}\" is not a color like #FF5C00; the mark has Fuse's own."));
                }
                color
            });
            CanvasMark { kind: mark.kind, target: to_screen(source, mark.bounds), text: mark.text, color }
        });
        let drawn = drawn.collect();
        self.layer.show_marks(drawn);
    }
    pub fn clear_marks(&self) {
        self.layer.show_marks(vec![]);
    }
    fn clear_view(&self) {
        self.layer.show_view(PixelRect::default(), None);
    }

    // ---- Reply

    pub fn begin_reply(&self) {
        self.ignores_reply.set(false);
        self.welcome.take();
        self.review.take();
        self.is_review_done.set(false);
        self.clear_view();
        self.reply_text.borrow_mut().clear();
        self.guide_step.set(None);
        // Next keeps counting; any other question starts a guide from 1.
        if !self.is_next_asked.take() {
            self.guide_steps.set(0);
        }
        self.layer.end_pointing();
        // A plan that is still running keeps its panel and its stop button.
        if !self.is_plan_running() {
            self.set_result(None);
        }
        let stop = self.act(Self::close_reply);
        let wait = factory::bubble(get("Thinking"), Some(self.cord(None)), self.stop_button(&stop), stop, false, None);
        self.reply.replace(Some(Answering::Waiting(Rc::new(wait))));
        self.layer.set_last_loop(None);
        self.refresh();
    }
    fn stop_button(&self, act: &Act) -> Action {
        Action { text: get("Stop"), id: "Stop", act: act.clone() }
    }

    pub fn append_reply(&self, text: &str) {
        if self.ignores_reply.get() || text.is_empty() {
            return;
        }
        self.reply_text.borrow_mut().push_str(text);
        if !matches!(&*self.reply.borrow(), Some(Answering::Said(_))) {
            let next = self.act(|front| {
                front.is_next_asked.set(true);
                front.raise(OverlayEvent::NextStepRequested);
            });
            let new = self.act(|front| {
                front.close_reply();
                front.raise(OverlayEvent::NewConversationRequested);
            });
            let reply = Reply::new(next, new, self.act(Self::close_reply));
            if self.layer.is_pointing() {
                reply.next.el.show(true);
            }
            if self.guide_step.get().is_some() {
                reply.set_step(self.guide_step.get());
            }
            self.reply.replace(Some(Answering::Said(reply)));
            // The answer has come: the wait goes off over it.
            self.host.end_cord(CordEnd::Pop);
        }
        self.with_reply(|reply| reply.set_text(&self.reply_text.borrow()));
        self.refresh();
    }

    fn close_reply(&self) {
        // Words still on their way belong to an answer the user has put away.
        self.ignores_reply.set(true);
        self.reply.take();
        self.guide_step.set(None);
        self.guide_steps.set(0);
        self.is_next_asked.set(false);
        self.layer.end_pointing();
        // Its marks go with it: left behind, they float over whatever comes there next.
        self.clear_marks();
        self.refresh();
        self.raise(OverlayEvent::CancelRequested);
    }

    // ---- The rebuilt screen

    pub fn mockup(&self) -> Option<Rc<MockupWindow>> {
        self.mockup.borrow().clone()
    }

    /// Opens the editor in a window of its own, replacing one already open. False when it could not be drawn, which is then said.
    pub fn show_mockup(&self, mockup: Mockup, flaws: &[DesignFlaw], say: Option<&str>) -> bool {
        self.close_mockup();
        self.progress.take();
        // The page is open after all: what an earlier try said no longer holds.
        self.take_plain_error();
        self.refresh();
        let copy = self.outside.copy_for_ai.clone();
        let (copied, close) = (self.outside.events.clone(), self.act(Self::close_mockup));
        let asks = window::Asks {
            revise: Box::new(self.with(|front, revision| front.tell(OverlayEvent::MockupRevisionRequested(Box::new(revision))))),
            copy: Box::new(move |picture, brief| copy(picture, brief)),
            copied: Box::new(move |original, wanted| {
                copied(OverlayEvent::MockupCopied { original: Box::new(original.clone()), wanted: Box::new(wanted.clone()) });
            }),
            close: Box::new(move || close()),
        };
        let (pasting, folder) = (self.outside.pasting.clone(), self.outside.export_folder.clone());
        match MockupWindow::new(self.stage.clone(), mockup, pasting, folder, flaws, asks) {
            Ok(mockup) => {
                let now = self.settings.current();
                mockup.view.keep_clear_of(now.island_edge, now.island_at);
                if say.is_some() {
                    mockup.view.tell(say);
                }
                self.mockup.replace(Some(mockup.clone()));
                self.editor_generation.fetch_add(1, Ordering::Release);
                self.is_editing.store(true, Ordering::Release);
                mockup.show();
                true
            }
            Err(why) => {
                // The picture Fuse made cannot be read: say so instead of showing half a page.
                self.note(format!("A page did not open: {why}"));
                self.set_result(Some(Rc::new(factory::error(&message(&why), None, self.act(Self::close_result)))));
                self.refresh();
                false
            }
        }
    }

    /// Fuse's answer to the last revision. Ignored when the user closed the editor in the meantime.
    pub fn update_mockup(&self, change: MockupChange) {
        let Some(mockup) = self.mockup() else {
            return self.note("A mockup change arrived after the editor was closed; it was dropped.");
        };
        if let Err(why) = mockup.update(change) {
            // The page stays as it was and its note is free again: one left waiting can be neither sent nor closed.
            self.note(format!("Fuse's change to the mockup was not applied: {why}"));
            mockup.fail(get("MockupWrongSize"));
        }
    }
    pub fn show_mockup_problem(&self, message: &str) {
        match self.mockup() {
            Some(mockup) => mockup.fail(message),
            None => self.show_error(message),
        }
    }
    /// Closes the editor, if one is open, and says how it was used: once per editor, whether closed, replaced or as Fuse quits.
    fn close_mockup(&self) {
        let Some(mockup) = self.mockup.take() else { return };
        self.editor_generation.fetch_add(1, Ordering::Release);
        self.is_editing.store(false, Ordering::Release);
        let session = mockup.session();
        drop(mockup);
        self.tell(OverlayEvent::MockupClosed(session));
    }

    // ---- Connecting Claude Code

    /// `setup.done` is a share from 0 to 1.
    pub fn show_claude_setup(&self, setup: Option<ClaudeSetup>) {
        self.setup_closing.take();
        let Some(setup) = setup else { return self.close_setup() };
        let before = self.setup.borrow().clone();
        let was = self.setup_now.replace(Some(setup.clone())).filter(|_| before.is_some()).map(|was| was.stage);
        let burning = before.as_ref().and_then(|panel| Some((panel, panel.cord.as_ref()?)));
        if let Some((panel, cord)) = burning {
            // More of the same install: the spark moves on in the panel already there, which would otherwise come in anew at every report.
            if let Some(more) = setup.done.filter(|_| was == Some(setup.stage)) {
                cord.measure(more, 0.0);
                if let Some(edge) = panel.el.find("EdgeFuse") {
                    edge.invalidate_paint();
                }
                return;
            }
            // Installed, with only the sign-in left, is a wait that ended well.
            if !setup::waits(setup.stage) {
                let is_installed = was == Some(ClaudeSetupStage::Installing) && setup.stage == ClaudeSetupStage::NotSignedIn;
                let is_good = setup.stage == ClaudeSetupStage::Ready || is_installed;
                self.host.end_cord(if is_good { CordEnd::Pop } else { CordEnd::Fizzle });
            }
        }
        self.build_setup(&setup, before.as_ref().and_then(|panel| panel.cord.as_deref()));
        self.refresh_and(setup::actions(setup.stage).0.is_some());
        if setup.stage == ClaudeSetupStage::Ready {
            // Connected: said for a moment, then out of the way.
            let close = self.act(Self::close_setup);
            self.setup_closing.replace(Some(after(SETUP_READY_STAYS, move || close())));
        }
    }
    fn build_setup(&self, setup: &ClaudeSetup, before: Option<&Cord>) {
        let cord = setup::waits(setup.stage).then(|| {
            // One cord across the stages that wait, so the spark does not start again at each.
            let cord = self.cord(before);
            if let Some(done) = setup.done {
                cord.measure(done, 0.0);
            }
            cord
        });
        let choose = self.with(|front, action| {
            if action == ClaudeSetupAction::Later {
                front.close_setup();
            }
            front.raise(OverlayEvent::ClaudeSetupChosen(action));
        });
        let notice = self.settings.current().share_usage.then(|| get("UsageNotice"));
        let panel = setup::build(setup, cord, choose, self.act(Self::close_setup), notice);
        self.setup.replace(Some(Rc::new(panel)));
    }
    fn close_setup(&self) {
        self.setup_closing.take();
        if self.setup.take().is_some() {
            self.refresh();
        }
    }

    // ---- The first-launch practice

    pub fn tutorial(&self) -> Option<Rc<TutorialCard>> {
        self.tutorial.borrow().as_ref().map(|t| t.0.clone())
    }
    pub fn show_tutorial(&self, step: Option<TutorialStep>) {
        let Some(step) = step else { return self.close_tutorial() };
        if self.tutorial.borrow().is_none() {
            let skip = self.act(|front| {
                front.close_tutorial();
                front.raise(OverlayEvent::TutorialSkipped);
            });
            let finish = self.act(Self::close_tutorial);
            let card = Rc::new(TutorialCard::new(move || skip(), move || finish()));
            let surface = match self.stage.create(card.el.clone(), Layer::Board) {
                Ok(surface) => surface,
                Err(why) => return self.note(format!("The practice did not open: {why}")),
            };
            // Clicks on Skip reach it while the user's own window stays in front.
            surface.keep_app_in_front(true);
            self.tutorial.replace(Some((card, surface)));
        }
        if let Some(card) = self.tutorial() {
            let now = self.settings.current();
            card.show(step, now.summon_key, now.share_usage);
        }
        self.place_tutorial();
    }

    /// On the monitor with the pointer, in its left part, so Tia and the review have the right part. All of it above the taskbar: what to
    /// circle is near its foot.
    fn place_tutorial(&self) {
        let Some((card, surface)) = self.tutorial.borrow().clone() else { return };
        let monitors = self.stage.monitors();
        let at = self.stage.cursor().unwrap_or_else(|| placement::primary(&monitors).work.center());
        let monitor = monitor_at(&monitors, at);
        let fit = |room: PixelRect| {
            let size = card.fit(room.height as f64 / monitor.scale - 16.0);
            let (w, h) = ((size.w * monitor.scale).ceil() as i32, (size.h * monitor.scale).ceil() as i32);
            let x = room.x + (room.width / 8).min(room.width - w).max(0);
            PixelRect::new(x, room.y + ((room.height - h) / 2).max(0), w, h)
        };
        let work = monitor.work;
        let edge = self.layer.island().edge();
        let island = self.layer.rect_for(hover_for(edge), 0.0);
        let mut place = fit(work);
        // On a narrow screen the card reaches under the island, which would cover the way out at its top right: there it hangs lower. On
        // another edge it moves clear of the island the same way.
        if overlap(place, island) {
            place = fit(match edge {
                ScreenEdge::Bottom => PixelRect { height: island.y - work.y, ..work },
                ScreenEdge::Left => PixelRect::new(island.right(), work.y, work.width - island.width, work.height),
                ScreenEdge::Right => PixelRect { width: island.x - work.x, ..work },
                ScreenEdge::Top => PixelRect::new(work.x, island.bottom(), work.width, work.bottom() - island.bottom()),
            });
        }
        surface.show(place);
    }
    fn close_tutorial(&self) {
        let tutorial = self.tutorial.take();
        if let Some((_, surface)) = tutorial {
            surface.hide();
        }
    }

    // ---- Hello

    /// Tia by the tray with one line, then back to rest. Never over something the user is doing: then it is only logged.
    pub fn show_hello(&self, text: &str, stays: Duration) {
        let said = text.trim();
        let is_hello = |panel: &Panel| self.hello.borrow().as_ref().is_some_and(|hello| Rc::ptr_eq(hello, panel));
        if self.host.current().is_some_and(|open| !is_hello(&open)) {
            return self.note("A hello was not shown because a panel was open.");
        }
        let font = Font { weight: 600, ..bold(13.5) };
        let line = fuse_ui::text(spec(said, font, true)).max_width(300.0).id("Hello");
        let panel = PanelView::bare(said, line, self.act(Self::close_hello));
        panel.el.set_min(Size::new(0.0, 44.0));
        if self.adjust_only {
            // The line lies over the island and says to click it, so a click on the line is that click.
            let clicked = self.act(|front| {
                front.close_hello();
                front.choose(MenuChoice::Adjust);
            });
            let _ = panel.el.clone().hit(HitTest::All).cursor(Some(Cursor::Hand)).on(move |_, event| {
                let is_click = matches!(event, Event::Up { button: Button::Left, .. });
                if is_click {
                    clicked();
                }
                is_click
            });
        }
        self.hello.replace(Some(Rc::new(panel)));
        self.refresh();
        let close = self.act(Self::close_hello);
        self.hello_closing.replace(Some(after(stays, move || close())));
    }
    fn close_hello(&self) {
        self.hello_closing.take();
        if self.hello.take().is_some() {
            self.refresh();
        }
    }

    /// `done` is a share from 0 to 1.
    pub fn show_progress(&self, message: Option<&str>, done: Option<f64>) {
        let panel = message.map(|message| {
            // A new line for the same work keeps its spark where it was; a known share puts it there.
            let before = self.progress.borrow().as_ref().and_then(|panel| panel.cord.clone());
            let cord = self.cord(before.as_deref());
            if let Some(share) = done {
                cord.measure(share, 0.0);
            }
            let stop = self.act(|front| {
                front.progress.take();
                front.refresh();
                front.raise(OverlayEvent::CancelRequested);
            });
            Rc::new(factory::bubble(message, Some(cord), self.stop_button(&stop), stop, false, None))
        });
        self.progress.replace(panel);
        self.refresh();
    }

    // ---- Results

    /// A new one is news, so it also takes the place of the welcome.
    fn set_result(&self, panel: Option<Panel>) {
        if panel.is_some() {
            self.welcome.take();
        }
        self.result.replace(panel);
    }
    fn is_result(&self, panel: &Panel) -> bool {
        self.result.borrow().as_ref().is_some_and(|result| Rc::ptr_eq(result, panel))
    }
    fn close_result(&self) {
        self.set_result(None);
        self.refresh();
    }

    pub fn show_review(&self, review: DesignReview, region: Screenshot) {
        // Put away, acted on or stopped since the reply began: whatever still arrives for it must not come back.
        if self.is_review_done.get() || self.ignores_reply.get() {
            return;
        }
        let area = region.clone();
        self.reviewed.replace(Some(region));
        let open = self.review.borrow().clone();
        if let Some(open) = open {
            if self.is_result(&open.panel) {
                open.update(review);
            }
            return;
        }
        self.sounds.play(UiMoment::ReviewArrived);
        // Text that arrives from now on waits behind the review.
        self.reply.take();
        self.reply_text.borrow_mut().clear();

        let can_rebuild = self.commands.borrow().iter().any(|command| command.id == REBUILD_COMMAND);
        let copy = self.me.clone();
        let look = self.me.clone();
        let asks = review::Asks {
            fix: Box::new(self.with(|front, flaws| {
                front.close_review();
                front.raise(OverlayEvent::FixRequested(flaws));
            })),
            use_layout: Box::new(self.with(|front, idea| {
                front.close_review();
                front.raise(OverlayEvent::IdeaChosen(idea));
            })),
            copy: Rc::new(move |hex| copy.upgrade().map_or(String::new(), |front| front.copy_color(hex))),
            flaws_shown: Box::new(self.with(|front, flaws: Vec<ShownFlaw>| front.show_flaws(&flaws))),
            look: Box::new(move |view| look.upgrade()?.look(&area, view)),
            rebuild: can_rebuild.then(|| {
                self.act(|front| {
                    front.close_review();
                    front.raise(OverlayEvent::RebuildRequested);
                })
            }),
            objected: Some(Rc::new(self.with(|front, text| {
                // The box keeps the keyboard: the user may well say more.
                front.sounds.play(UiMoment::ObjectionSent);
                front.tell(OverlayEvent::ObjectionSent(Objection(text)));
            }))),
        };
        // Put away by the user, like a reply: the work still coming for it stops.
        let close = self.act(|front| {
            front.close_review();
            front.raise(OverlayEvent::CancelRequested);
        });
        let opened = ReviewPanel::new(review, asks, close);
        self.set_result(Some(opened.panel.clone()));
        self.review.replace(Some(opened));
        self.layer.end_pointing();
        self.host.end_cord(CordEnd::Pop);
        self.refresh();
    }
    fn close_review(&self) {
        let review = self.review.borrow().clone();
        if review.is_some_and(|review| self.is_result(&review.panel)) {
            self.set_result(None);
        }
        self.is_review_done.set(true);
        self.clear_marks();
        self.clear_view();
        self.refresh();
    }
    fn show_flaws(&self, flaws: &[ShownFlaw]) {
        // Only while it is on screen: the pointer leaving a row as the panel goes must not bring its box back. It is not there yet when it
        // first says which ones.
        let review = self.review.borrow().clone();
        if review.is_some_and(|review| !self.is_result(&review.panel)) {
            return;
        }
        let Some(region) = self.reviewed.borrow().clone() else { return };
        let boxed = |f: &ShownFlaw| CanvasMark {
            kind: MarkKind::Box,
            target: to_screen(&region, f.flaw.bounds),
            text: Some(f.number.to_string()),
            color: None,
        };
        self.layer.show_marks(flaws.iter().map(boxed).collect());
    }

    pub fn show_objection_reply(&self, reply: &ObjectionReply) {
        // The review it answers was put away, or another took its place: the answer has nowhere to go.
        let open = self.review.borrow().clone().filter(|review| self.is_result(&review.panel) && !self.is_review_done.get());
        let Some(review) = open else { return self.note("An answer to an objection arrived with no review open; it was dropped.") };
        review.answer(reply);
        self.sounds.play(UiMoment::ObjectionAnswered);
    }

    /// Gives what went wrong, for the panel to say.
    fn look(&self, region: &Screenshot, view: FreshView) -> Option<String> {
        if view == FreshView::Normal {
            self.clear_view();
            return None;
        }
        match Image::decode(&region.png, None) {
            Ok(picture) => {
                self.layer.show_view(region.screen_bounds, Some(view.apply(&picture)));
                None
            }
            Err(why) => {
                self.note(format!("The reviewed area could not be shown another way: {why}"));
                self.clear_view();
                Some(get("FreshEyesBroken").into())
            }
        }
    }
    /// Gives what the swatch says for a moment.
    fn copy_color(&self, hex: &str) -> String {
        // It fails while another program is holding the clipboard.
        get(if (self.outside.copy)(hex).is_ok() { "Copied" } else { "CopyFailed" }).into()
    }

    pub fn offer_comparison(&self, before: Screenshot, after: Screenshot) {
        self.comparison.replace(Some((before, after)));
        // The bubble may be up already: it gets the second action in place.
        let bubble = self.undo_bubble.borrow().clone();
        if let Some((_, text)) = bubble.filter(|(panel, _)| self.is_result(panel)) {
            self.show_undo_bubble(&text);
            self.refresh();
        }
    }
    /// Undo is offered by the done bubble and, once it has closed, by the app's own commands in the text box.
    pub fn set_undo_available(&self, is_available: bool) {
        if !is_available {
            self.comparison.take();
        }
    }
    fn show_undo_bubble(&self, text: &str) {
        let compare = self.comparison.borrow().clone().map(|(before, after)| {
            let act = self.act(move |front| {
                let panel = factory::compare(&before, &after, front.act(Self::undo), front.act(Self::close_result));
                front.set_result(Some(Rc::new(panel)));
                front.refresh();
            });
            Action { text: get("Compare"), id: "Compare", act }
        });
        let undo = Action { text: get("Undo"), id: "Undo", act: self.act(Self::undo) };
        let bubble = Rc::new(factory::bubble(text, None, undo, self.act(Self::close_result), true, compare));
        self.set_result(Some(bubble.clone()));
        self.undo_bubble.replace(Some((bubble, text.to_owned())));
    }
    fn undo(&self) {
        // What it showed is no longer on the screen.
        self.comparison.take();
        self.close_result();
        self.raise(OverlayEvent::UndoRequested);
    }

    pub fn show_welcome(&self, problems: &[String]) {
        self.welcome.replace(Some(Rc::new(factory::welcome(problems, self.act(Self::close_welcome)))));
        self.refresh();
    }
    /// Once the user has called Fuse, they know how.
    fn close_welcome(&self) {
        if self.welcome.take().is_some() {
            self.refresh();
        }
    }

    pub fn show_error(&self, message: &str) {
        // Only while the plan runs is the error its own. One stopped long ago offered Undo when it stopped.
        let can_undo = self.plan.take().is_some_and(|run| run.finished > 0 && !run.is_stopped);
        self.progress.take();
        // No answer is coming: the spark goes out.
        self.host.end_cord(CordEnd::Fizzle);
        if self.is_waiting() {
            self.reply.take();
        }
        let review = self.review.borrow().clone().filter(|review| self.is_result(&review.panel));
        if let Some(review) = review {
            self.welcome.take();
            review.fail(message);
            return self.refresh();
        }
        let error = Rc::new(factory::error(message, can_undo.then(|| self.act(Self::undo)), self.act(Self::close_result)));
        self.set_result(Some(error.clone()));
        self.plain_error.replace((!can_undo).then(|| (error, message.to_owned())));
        self.refresh();
    }
    /// Takes the plain error away if it is the result now, and gives its words.
    fn take_plain_error(&self) -> Option<String> {
        let error = self.plain_error.borrow().clone();
        let (_, text) = error.filter(|(panel, _)| self.is_result(panel))?;
        self.set_result(None);
        Some(text)
    }

    // ---- Plans

    fn is_plan_running(&self) -> bool {
        self.plan.borrow().as_ref().is_some_and(|run| !run.is_stopped)
    }
    pub fn show_plan_progress(&self, plan: &EditPlan, finished: usize) {
        // Every run starts with nothing done.
        let same_run = self.plan.borrow().as_ref().filter(|run| run.plan == *plan && finished > 0).cloned();
        if same_run.is_none() {
            self.comparison.take();
            // "I will change..." is out of date once the plan runs; it would come back after Undo as if nothing had happened.
            self.reply.take();
            self.reply_text.borrow_mut().clear();
        }
        let is_stopped = same_run.as_ref().is_some_and(|run| run.is_stopped);
        let run = Running { plan: plan.clone(), finished, is_stopped };
        let count = plan.steps.len();
        if finished >= count {
            self.plan.take();
            self.host.end_cord(CordEnd::Pop);
            let done = if count == 1 { get("PlanDoneOne").to_owned() } else { fill("PlanDoneMany", &[&count]) };
            self.show_undo_bubble(&done);
        } else {
            self.plan.replace(Some(run.clone()));
            if is_stopped {
                self.show_stopped(&run);
            } else {
                // The cord of the panel before it, so the spark goes on from where it was.
                let before = self.result.borrow().as_ref().filter(|_| same_run.is_some()).and_then(|panel| panel.cord.clone());
                let stop = self.act(Self::stop_plan);
                let panel = factory::plan(plan, Some(finished), stop.clone(), stop, Some(self.cord(before.as_deref())));
                self.set_result(Some(Rc::new(panel)));
            }
        }
        self.refresh();
    }
    fn stop_plan(&self) {
        let stopped = self.plan.borrow_mut().as_mut().filter(|run| !run.is_stopped).map(|run| {
            run.is_stopped = true;
            run.clone()
        });
        let Some(run) = stopped else { return };
        self.show_stopped(&run);
        self.refresh();
        self.raise(OverlayEvent::CancelRequested);
    }
    fn show_stopped(&self, run: &Running) {
        let text = fill("PlanStopped", &[&run.finished, &run.plan.steps.len()]);
        if run.finished > 0 {
            return self.show_undo_bubble(&text);
        }
        let close = self.act(Self::close_result);
        let action = Action { text: get("Close"), id: "Close", act: close.clone() };
        self.set_result(Some(Rc::new(factory::bubble(&text, None, action, close, false, None))));
    }

    // ---- Diagnostics

    pub fn show_diagnostics(&self, rows: &[DiagnosticRow]) {
        self.close_welcome();
        // The panel stays open while its rows act, so a fixed row can be seen fixed.
        let me = self.me.clone();
        let act = move |id: &str| {
            if let Some(front) = me.upgrade() {
                front.raise(OverlayEvent::DiagnosticAction(id.to_owned()));
            }
        };
        let copy = self.act(|front| front.raise(OverlayEvent::CopyReportRequested));
        let log = self.act(|front| front.raise(OverlayEvent::OpenLogRequested));
        let panel = factory::diagnostics(rows, act, copy, log, self.act(Self::close_result));
        let panel = Rc::new(panel);
        self.diagnostics.replace(Some(panel.clone()));
        self.set_result(Some(panel));
        self.refresh();
    }

    pub fn update_diagnostics(&self, rows: &[DiagnosticRow]) {
        let is_open = self.diagnostics.borrow().as_ref().is_some_and(|panel| self.is_result(panel));
        if is_open {
            self.show_diagnostics(rows);
        }
    }

    // ---- Questions. Each gives a number for [`Self::call_off`].

    pub fn ask_for_text(&self, done: Done<Option<TypedRequest>>) -> u64 {
        self.ask(None, true, done, |front, answer: Rc<dyn Fn(Option<TypedRequest>)>| {
            front.layer.end_pointing();
            let hint = HINTS[front.asked.replace(front.asked.get() + 1) % HINTS.len()];
            // An error on screen as the box opens, such as a voice that is not ready, is said in the box. Under it, it could not be read,
            // and it would come back when the box closes.
            let notice = front.take_plain_error();
            let (send, close, run) = (answer.clone(), answer.clone(), answer);
            let (commands, chosen) = (front.me.clone(), front.me.clone());
            Ok(Asked::plain(ask::ask(ask::Asks {
                draft: front.draft.clone(),
                send: Box::new(move |request| send(Some(request))),
                close: Rc::new(move || close(None)),
                commands: Box::new(move || commands.upgrade().map_or(vec![], |front| front.commands.borrow().clone())),
                run: Box::new(move |id| {
                    run(None);
                    if let Some(front) = chosen.upgrade() {
                        front.raise(OverlayEvent::CommandChosen(id.to_owned()));
                    }
                }),
                hint: get(hint).to_owned(),
                pasting: front.outside.pasting.clone(),
                notice,
                struck: front.act(|front| front.sounds.play(UiMoment::ButtonPressed)),
                edge: front.layer.island().edge(),
            })))
        })
    }
    pub fn set_commands(&self, commands: Vec<CommandEntry>) {
        self.commands.replace(commands);
    }
    pub fn confirm_plan(&self, plan: &EditPlan, done: Done<bool>) -> u64 {
        self.ask(false, false, done, |_, answer| {
            let no = answer.clone();
            Ok(Asked::plain(factory::plan(plan, None, Rc::new(move || answer(true)), Rc::new(move || no(false)), None)))
        })
    }
    pub fn confirm_search(&self, query: &str, done: Done<SearchPermission>) -> u64 {
        self.ask(SearchPermission::Deny, false, done, |_, answer| Ok(Asked::plain(factory::search(query, move |a| answer(a)))))
    }
    pub fn confirm_picture(&self, picture: &Screenshot, prompt: &str, done: Done<bool>) -> u64 {
        self.ask(false, false, done, |_, answer| Ok(Asked::plain(factory::send_picture(picture, prompt, move |a| answer(a)))))
    }
    pub fn confirm(&self, question: &str, done: Done<bool>) -> u64 {
        self.ask(false, false, done, |_, answer| Ok(Asked::plain(factory::confirm(question, move |a| answer(a)))))
    }
    pub fn show_image(&self, image: &GeneratedImage, done: Done<ImageChoice>) -> u64 {
        self.ask(ImageChoice::Discard, false, done, |_, answer| Ok(Asked::plain(factory::generated(image, move |a| answer(a)))))
    }

    pub fn open_board(&self, context: &ScreenContext, region: PixelRect, done: Done<Option<ReferenceBoardResult>>) -> u64 {
        self.ask(None, false, done, |front, answer: Rc<dyn Fn(Option<ReferenceBoardResult>)>| {
            let images = front.images.clone().filter(|images| images.is_configured());
            let is_used = Rc::new(Cell::new(false));
            let used = is_used.clone();
            let board = BoardWindow::new(front.stage.clone(), context, region, images, move |result| {
                used.set(result.is_some());
                answer(result);
            })?;
            let kept = front.kept_board.take().filter(|kept| kept.fits(&context.screenshot, region));
            if let Some(kept) = kept {
                board.restore(kept.state);
            }
            front.layer.end_pointing();
            front.clear_marks();
            let shot = &context.screenshot;
            let (screen, size) = (shot.screen_bounds, (shot.width, shot.height));
            let (me, shown) = (front.me.clone(), board.clone());
            Ok(Asked {
                panel: board.panel.panel.clone(),
                shown: Box::new(move || shown.show()),
                closed: Box::new(move || {
                    // Closed without using it: a loop on the same area brings it back.
                    let state = board.state();
                    if let Some(front) = me.upgrade().filter(|_| !is_used.get() && !state.is_empty()) {
                        front.kept_board.replace(Some(KeptBoard { screen, size, region, state }));
                    }
                }),
            })
        })
    }

    /// Shows a question. Its answer goes to `done`: a newer question answers it with `dismissed`.
    fn ask<T: 'static>(
        &self,
        dismissed: T,
        takes_focus: bool,
        done: Done<T>,
        build: impl FnOnce(&Self, Rc<dyn Fn(T)>) -> Outcome<Asked>,
    ) -> u64 {
        self.end_question(false);
        self.close_welcome();
        let id = self.next_question.get() + 1;
        self.next_question.set(id);
        let done = Rc::new(Cell::new(Some(done)));
        let (me, answered) = (self.me.clone(), done.clone());
        let answer = Rc::new(move |value| {
            // The first answer counts.
            let Some(done) = answered.take() else { return };
            if let Some(front) = me.upgrade() {
                front.put_away(id);
            }
            done(Ok(value));
        });
        let asked = match build(self, answer) {
            Ok(asked) => asked,
            Err(why) => {
                self.refresh();
                if let Some(done) = done.take() {
                    done(Err(why));
                }
                return id;
            }
        };
        let give_up = Box::new(move |is_cancelled| {
            if let Some(done) = done.take() {
                done(if is_cancelled { Err(Fail::Cancelled) } else { Ok(dismissed) });
            }
        });
        self.question.replace(Some(Question { id, panel: asked.panel, closed: asked.closed, give_up }));
        (asked.shown)();
        self.refresh_and(takes_focus);
        id
    }
    /// The answered question goes, if it is still the one that is open.
    fn put_away(&self, id: u64) {
        let question = self.question.borrow_mut().take_if(|question| question.id == id);
        let Some(question) = question else { return };
        (question.closed)();
        self.host.release_focus();
        self.refresh();
    }
    fn end_question(&self, is_cancelled: bool) {
        let Some(question) = self.question.take() else { return };
        (question.closed)();
        (question.give_up)(is_cancelled);
    }
    /// Whoever asked does not need the answer any more.
    pub fn call_off(&self, id: u64) {
        if self.question.borrow().as_ref().is_some_and(|question| question.id == id) {
            self.end_question(true);
            self.host.release_focus();
            self.refresh();
        }
    }

    // ---- Menu and shared

    /// Clicking the island puts away what hangs on it; with nothing open it opens the menu.
    fn tia_clicked(&self) {
        let Some(open) = self.host.current() else {
            return if self.adjust_only { self.choose(MenuChoice::Adjust) } else { self.open_menu() };
        };
        // A running plan is stopped on purpose, with its button or Esc, never by a stray click.
        if !open.keeps_open() && !self.is_plan_running() {
            open.close();
        }
    }

    /// The three keycaps, answered by a click; a click elsewhere puts them away. Opened by a click, the menu borrows no keys: the user may
    /// go back to typing in their app, and its 1, 2, 3 and Esc stay theirs. Keys choose only while the keys that called Fuse are held.
    fn open_menu(&self) {
        self.close_welcome();
        self.menu_makes_way();
        self.layer.island().set_keys_work(false);
        self.layer.island().show(IslandState::Menu, false);
        self.menu.borrow_mut().push(self.stage.watch_clicks_elsewhere(self.act(Self::close_menu)));
    }
    /// A panel takes the island: the menu's keys and clicks go, and the island keeps the panel's shape.
    fn menu_makes_way(&self) {
        let watches = self.menu.take();
        drop(watches);
        self.is_menu_held.set(false);
        self.layer.island().set_note(None);
    }
    /// The menu's keys while the keys that called Fuse are down; letting go puts it away. Esc is not among them: Ctrl+Esc and its kin belong
    /// to Windows. `held`: the modifier keys among those held, which 1, 2 and 3 come with.
    fn watch_menu_keys(&self, held: HOT_KEY_MODIFIERS) {
        self.menu_makes_way();
        self.is_menu_held.set(true);
        self.layer.island().set_keys_work(true);
        let digits = ['1', '2', '3'].map(|digit| [Key::char(digit), number_pad(digit)]);
        let pressed = self.with(move |front, key| {
            front.sounds.play(UiMoment::ButtonPressed);
            let choices = [MenuChoice::Adjust, MenuChoice::Ask, MenuChoice::Terms];
            if let Some((_, choice)) = digits.iter().zip(choices).find(|(keys, _)| keys.contains(&key)) {
                front.choose(choice);
            }
        });
        let mut taken = vec![];
        let mut note = |key, held| {
            let name = key_name(key, held);
            self.note(format!("Menu key {name} is registered by another app, so it cannot choose from Fuse's menu."));
            if !taken.contains(&name) && !self.said_taken.borrow().contains(&name) {
                taken.push(name);
            }
        };
        let watch = KeyWatch { keys: digits.as_flattened(), also_held: held, pressed: Rc::new(pressed), taken: &mut note };
        match self.stage.watch_keys(watch) {
            Ok(watch) => self.menu.borrow_mut().push(watch),
            Err(why) => self.note(format!("The menu's keys do not work: {why}")),
        }
        // Said once in a run, in the menu itself; the log has every time.
        if !taken.is_empty() {
            self.layer.island().set_note(Some(&fill("MenuKeyTaken", &[&taken.join(", ")])));
            self.said_taken.borrow_mut().extend(taken);
        }
    }
    fn close_menu(&self) {
        self.menu_makes_way();
        // Under a panel the island is the panel's; only the menu goes.
        if !self.layer.is_glowing() && self.host.current().is_none() {
            self.layer.island().show(IslandState::Idle, false);
        }
    }
    fn choose(&self, choice: MenuChoice) {
        self.close_menu();
        self.raise(OverlayEvent::MenuChosen(choice));
    }

    fn refresh(&self) {
        self.refresh_and(false);
    }
    fn refresh_and(&self, takes_focus: bool) {
        let front = self.question.borrow().as_ref().map(|question| question.panel.clone());
        let open = |slot: &Slot| slot.borrow().clone();
        let front = front.or_else(|| open(&self.setup)).or_else(|| open(&self.progress)).or_else(|| open(&self.welcome));
        let front = front.or_else(|| open(&self.result));
        let front = front.or_else(|| self.reply.borrow().as_ref().map(|reply| reply.panel().clone()));
        self.host.show(front.or_else(|| open(&self.hello)), takes_focus);
        self.watch_escape();
    }

    /// Esc belongs to whichever app the user is in, so it is borrowed only while it stops something: Fuse changing their work, or a wait on
    /// the screen that says Esc. One watch for both, because Windows gives a key to the first who asks and refuses the second.
    fn watch_escape(&self) {
        let is_wait = |panel: &Panel| panel.stops_on_escape;
        // A question let go as Fuse quits still refreshes once.
        let is_wanted = !self.is_closed.get() && (self.is_plan_running() || self.host.current().as_ref().is_some_and(is_wait));
        if is_wanted == self.escape.borrow().is_some() {
            return;
        }
        let before = self.escape.take();
        drop(before);
        if !is_wanted {
            return;
        }
        let pressed = self.with(move |front, _| {
            if front.is_plan_running() {
                front.stop_plan();
            } else if let Some(waiting) = front.host.current().filter(is_wait) {
                waiting.close();
            }
        });
        let mut taken = |_, _| self.note("Esc is registered by another app, so it cannot stop Fuse from there; the Stop button can.");
        let watch = KeyWatch { keys: &[Key::ESCAPE], also_held: HOT_KEY_MODIFIERS(0), pressed: Rc::new(pressed), taken: &mut taken };
        match self.stage.watch_keys(watch) {
            Ok(watch) => drop(self.escape.replace(Some(watch))),
            Err(why) => self.note(format!("Esc cannot stop Fuse; the Stop button can: {why}")),
        }
    }

    /// Fuse quits: nothing waits any more, and what is open goes.
    pub fn close(&self) {
        if self.is_closed.replace(true) {
            return;
        }
        self.menu_makes_way();
        self.end_question(false);
        self.plan.take();
        self.watch_escape();
        self.close_mockup();
        self.close_tutorial();
        self.setup_closing.take();
        self.hello_closing.take();
        for slot in [&self.setup, &self.progress, &self.welcome, &self.result, &self.hello] {
            slot.take();
        }
        self.reply.take();
        self.refresh();
    }

    /// Copied pages are the user's work: none stays behind from the last run, nor after this one.
    pub fn empty_exports(&self) {
        let folder = &self.outside.export_folder;
        if let Err(why) = std::fs::remove_dir_all(folder)
            && why.kind() != std::io::ErrorKind::NotFound
        {
            self.note(format!("Could not clear the copied pictures in {}: {why}", folder.display()));
        }
    }
}

/// A question's panel, and what goes with it.
struct Asked {
    panel: Panel,
    shown: Box<dyn FnOnce()>,
    closed: Box<dyn FnOnce()>,
}

impl Asked {
    fn plain(panel: PanelView) -> Self {
        Self { panel: Rc::new(panel), shown: Box::new(|| ()), closed: Box::new(|| ()) }
    }
}

fn message(why: &Fail) -> String {
    match why {
        Fail::Cancelled => String::new(),
        Fail::Because { message, .. } => message.clone(),
    }
}

/// The modifier keys held to call Fuse, which the menu keys come with.
fn summoned(key: SummonKey) -> HOT_KEY_MODIFIERS {
    match key {
        SummonKey::None => MOD_CONTROL | MOD_WIN | MOD_ALT,
        SummonKey::RightCtrl => MOD_CONTROL,
        SummonKey::RightAlt => MOD_ALT,
        _ => HOT_KEY_MODIFIERS(0),
    }
}

const NUMBER_PAD: u16 = 0x60;

fn number_pad(digit: char) -> Key {
    Key(NUMBER_PAD + digit as u16 - '0' as u16)
}

/// A digit key as the user presses it, such as "Ctrl+Win+Alt+2". Those of the number pad are "Num 1".
fn key_name(key: Key, held: HOT_KEY_MODIFIERS) -> String {
    let digit = match key.0 {
        at @ NUMBER_PAD..0x6A => format!("Num {}", at - NUMBER_PAD),
        at => char::from_u32(at as u32).unwrap_or_default().to_string(),
    };
    let all = [(MOD_CONTROL, "Ctrl"), (MOD_WIN, "Win"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift")];
    let held = all.into_iter().filter(|(key, _)| held.contains(*key)).map(|(_, name)| name.to_owned());
    held.chain([digit]).collect::<Vec<_>>().join("+")
}

fn read_color(hex: &str) -> Option<Color> {
    let digits = hex.trim_start_matches('#');
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some(Color::rgb(r, g, b))
}

#[cfg(test)]
mod tests;
