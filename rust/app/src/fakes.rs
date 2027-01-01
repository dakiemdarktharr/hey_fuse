//! Stand-ins for the parts around the conductors: they note what they are asked and answer as a test tells them to.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use fuse_contracts::*;
use fuse_ui::Image;

use crate::ears::{Speech, Words};
use crate::jobs::Job;
use crate::testing::Shared;

pub const MONITOR: PixelRect = PixelRect::new(0, 0, 400, 300);

pub fn png(width: u32, height: u32, shade: u8) -> Png {
    Image::new(width, height, [shade, shade, shade, 255].repeat((width * height) as usize)).encode_png().unwrap().into()
}

pub fn part(id: i32, kind: &str, name: &str, bounds: PixelRect) -> UiElement {
    UiElement { id, kind: kind.into(), name: name.into(), bounds }
}

/// A button and a link, on a page that tells what is on it.
pub fn page_parts() -> Vec<UiElement> {
    vec![part(1, "Button", "Save", PixelRect::new(40, 40, 80, 30)), part(2, "Link", "Help", PixelRect::new(200, 40, 60, 20))]
}

// ---- The screen

pub struct Screen {
    pub shade: u8,
    pub app: DesignApp,
    pub window: WindowHandle,
    pub title: String,
    /// Where a window is whose picture is taken.
    pub window_at: PixelRect,
    pub elements: Vec<UiElement>,
    pub captures: u32,
    pub window_captures: Vec<WindowHandle>,
    pub window_fails: Option<Fail>,
    /// Taking a window's picture waits for it.
    pub slow: Option<Job>,
}

pub type FakeScreen = Shared<Screen>;

pub fn screen(app: DesignApp) -> Arc<FakeScreen> {
    let screen = Screen {
        shade: 0,
        app,
        window: 0,
        title: "Deck".into(),
        window_at: MONITOR,
        elements: vec![],
        captures: 0,
        window_captures: vec![],
        window_fails: None,
        slow: None,
    };
    Arc::new(Shared::new(screen))
}

impl ScreenCapture for FakeScreen {
    fn capture_monitor(&self, _: PixelPoint, _: &Cancel) -> Outcome<Screenshot> {
        let shade = self.with(|s| {
            s.captures += 1;
            s.shade
        });
        Ok(Screenshot::new(png(400, 300, shade), 400, 300, MONITOR))
    }
    fn capture_region(&self, _: PixelRect, _: &Cancel) -> Outcome<Screenshot> {
        panic!("nobody asks for a region")
    }
    fn capture_window(&self, window: WindowHandle, cancel: &Cancel) -> Outcome<Screenshot> {
        let (slow, fails) = self.with(|s| {
            s.window_captures.push(window);
            (s.slow.clone(), s.window_fails.clone())
        });
        if let Some(slow) = slow {
            slow.wait(cancel)?;
        }
        if let Some(e) = fails {
            return Err(e);
        }
        let seen = self.capture_monitor(PixelPoint::default(), cancel)?;
        Ok(Screenshot { screen_bounds: self.with(|s| s.window_at), ..seen })
    }
}

impl ScreenReader for FakeScreen {
    fn read(&self, _: PixelPoint, _: Duration, _: &Cancel) -> Outcome<(ForegroundApp, Vec<UiElement>)> {
        Ok(self.with(|s| {
            let process = if s.app == DesignApp::PowerPoint { "POWERPNT" } else { "chrome" };
            let app = ForegroundApp {
                window: s.window,
                process_name: process.into(),
                window_title: s.title.clone(),
                app: s.app,
                ..Default::default()
            };
            (app, s.elements.clone())
        }))
    }
}

impl PointResolver for FakeScreen {
    fn resolve(&self, _: &ScreenContext, _: &PointTarget) -> PixelRect {
        PixelRect::new(1, 1, 1, 1)
    }
}

// ---- Keys and settings

#[derive(Default)]
pub struct Keys {
    pub drawings: u32,
}
pub type FakeKeys = Shared<Keys>;

impl ActivationSource for FakeKeys {
    fn start(&self) -> Outcome<()> {
        Ok(())
    }
    fn start_drawing(&self) {
        self.with(|k| k.drawings += 1);
    }
}

type Watcher = Arc<dyn Fn(&FuseSettings) + Send + Sync>;

#[derive(Default)]
pub struct Settings {
    current: FuseSettings,
    watchers: Vec<Watcher>,
}
pub type FakeSettings = Shared<Settings>;

impl FakeSettings {
    pub fn change(&self, how: impl FnOnce(&mut FuseSettings)) {
        let (now, watchers) = self.with(|s| {
            how(&mut s.current);
            (s.current.clone(), s.watchers.clone())
        });
        for watcher in watchers {
            watcher(&now);
        }
    }
}

impl SettingsStore for FakeSettings {
    fn current(&self) -> FuseSettings {
        self.with(|s| s.current.clone())
    }
    fn on_change(&self, on: Box<dyn Fn(&FuseSettings) + Send + Sync>) -> Box<dyn Send + Sync> {
        self.with(|s| s.watchers.push(on.into()));
        Box::new(())
    }
    fn save(&self, settings: FuseSettings) -> Outcome<()> {
        self.change(|now| *now = settings);
        Ok(())
    }
}

// ---- Claude and the pictures

#[derive(Default)]
pub struct Claude {
    pub requests: Vec<BrainRequest>,
    next: Vec<BrainEvent>,
    hangs: bool,
    pub forgotten: u32,
}
pub type FakeBrain = Shared<Claude>;

impl FakeBrain {
    /// What the next request gets.
    pub fn answer(&self, events: impl IntoIterator<Item = BrainEvent>) {
        self.with(|c| (c.next, c.hangs) = (events.into_iter().collect(), false));
    }
    pub fn hang(&self) {
        self.with(|c| c.hangs = true);
    }
    pub fn requests(&self) -> Vec<BrainRequest> {
        self.with(|c| c.requests.clone())
    }
    /// The newest request.
    pub fn last(&self) -> BrainRequest {
        self.with(|c| c.requests.last().cloned()).expect("nothing was asked")
    }
    pub fn only(&self) -> BrainRequest {
        assert_eq!(self.requests().len(), 1);
        self.last()
    }
}

impl Brain for FakeBrain {
    fn ask(&self, request: &BrainRequest, cancel: &Cancel, on: &mut dyn FnMut(BrainEvent)) -> Outcome<()> {
        let (events, hangs) = self.with(|c| {
            c.requests.push(request.clone());
            (std::mem::take(&mut c.next), c.hangs)
        });
        if hangs {
            cancel.sleep(Duration::from_secs(60))?;
        }
        events.into_iter().for_each(&mut *on);
        on(BrainEvent::Completed);
        Ok(())
    }
    fn warm_up(&self, _: &Cancel) -> Outcome<()> {
        Ok(())
    }
    fn reset(&self) {
        self.with(|c| c.forgotten += 1);
    }
}

pub type FakeImages = Shared<Vec<ImageRequest>>;

impl ImageGenerator for FakeImages {
    fn is_configured(&self) -> bool {
        true
    }
    fn generate(&self, request: &ImageRequest, _: &Cancel) -> Outcome<GeneratedImage> {
        self.with(|asked| asked.push(request.clone()));
        Ok(GeneratedImage { png: png(8, 8, 0), cost_usd: None })
    }
}

// ---- PowerPoint

pub struct Editor {
    pub is_open: bool,
    pub described: u32,
    pub part: String,
    pub document: String,
    pub applied: u32,
    pub undone: u32,
    pub after_step: Option<Arc<dyn Fn() + Send + Sync>>,
    pub fails: Option<Fail>,
}
pub type FakeEditor = Shared<Editor>;

pub fn editor() -> Arc<FakeEditor> {
    let editor = Editor {
        is_open: true,
        described: 0,
        part: "1:Scene".into(),
        document: "the open slide".into(),
        applied: 0,
        undone: 0,
        after_step: None,
        fails: None,
    };
    Arc::new(Shared::new(editor))
}

impl AppEditor for FakeEditor {
    fn app(&self) -> DesignApp {
        DesignApp::PowerPoint
    }
    fn action_guide(&self) -> &str {
        ""
    }
    fn is_available(&self, _: &Cancel) -> bool {
        self.with(|e| e.is_open)
    }
    fn describe_target(&self, _: &Cancel) -> Outcome<EditTarget> {
        Ok(self.with(|e| {
            e.described += 1;
            EditTarget { text: e.document.clone(), app: self.app(), source: Some("window".into()), part: Some(e.part.clone()) }
        }))
    }
    fn describe(&self, _: &Cancel) -> Outcome<String> {
        Ok(self.with(|e| {
            e.described += 1;
            e.document.clone()
        }))
    }
    fn apply(&self, plan: &EditPlan, cancel: &Cancel, done: &mut dyn FnMut(&EditStep)) -> Outcome<()> {
        if let Some(e) = self.with(|e| e.fails.clone()) {
            return Err(e);
        }
        for step in &plan.steps {
            cancel.check()?;
            let after = self.with(|e| {
                e.applied += 1;
                e.after_step.clone()
            });
            if let Some(after) = after {
                after();
            }
            done(step);
        }
        Ok(())
    }
    fn undo_last_plan(&self, _: &Cancel) -> Outcome<()> {
        self.with(|e| e.undone += 1);
        Ok(())
    }
}

// ---- The voice

#[derive(Default)]
pub struct Mouth {
    pub calls: Vec<String>,
    pub heard: String,
    /// The words are worked out only once this is done.
    pub slow: Option<Job>,
    /// Voice was turned off meanwhile.
    pub words_are_lost: bool,
    pub fails_to_enable: Option<Fail>,
    pub is_loading: bool,
    /// Someone wants to know what is said while it is said.
    pub has_listener: bool,
}
#[derive(Clone, Default)]
pub struct FakeVoice(Arc<Shared<Mouth>>);

impl FakeVoice {
    pub fn with<R>(&self, look: impl FnOnce(&mut Mouth) -> R) -> R {
        self.0.with(look)
    }
    pub fn hears(&self, words: &str) {
        self.with(|m| m.heard = words.into());
    }
    pub fn calls(&self) -> Vec<String> {
        self.with(|m| m.calls.clone())
    }
    fn note(&self, call: &str) {
        self.with(|m| m.calls.push(call.into()));
    }
}

impl Voice for FakeVoice {
    fn enable(&self, cancel: &Cancel) -> Outcome<()> {
        let (is_loading, fails) = self.with(|m| (m.is_loading, m.fails_to_enable.clone()));
        if is_loading {
            cancel.sleep(Duration::from_secs(60))?;
        }
        if let Some(e) = fails {
            return Err(e);
        }
        self.note("on");
        Ok(())
    }
    fn disable(&self) {
        self.note("off");
    }
    fn start_listening(&self, _: &Cancel) -> Outcome<()> {
        self.note("listen");
        Ok(())
    }
    fn stop_listening(&self, _: &Cancel) -> Outcome<String> {
        panic!("the ears end a listen without waiting")
    }
    fn speak(&self, text: &str, _: &Cancel) -> Outcome<()> {
        self.note(&format!("say {text}"));
        Ok(())
    }
}

impl Speech for FakeVoice {
    fn end_listening(&self) -> Outcome<Words> {
        self.note("stop");
        let me = self.clone();
        Ok(Box::new(move |cancel| {
            if let Some(slow) = me.with(|m| m.slow.clone()) {
                slow.wait(cancel)?;
            }
            me.with(|m| if m.words_are_lost { Err(Fail::Cancelled) } else { Ok(m.heard.clone()) })
        }))
    }
    fn want_partials(&self, wants: bool) {
        self.with(|m| m.has_listener = wants);
    }
}

// ---- The mockup

#[derive(Default)]
pub struct Mockups {
    pub rebuilds: Vec<RebuildRequest>,
    pub fails: Option<Fail>,
    pub made: Option<Mockup>,
    /// A note is answered only once this is done, whether or not anyone still waits for it.
    pub late: Option<Job>,
}
pub type FakeMockups = Shared<Mockups>;

impl MockupBrain for FakeMockups {
    fn rebuild(&self, request: &RebuildRequest, _: &Cancel) -> Outcome<Mockup> {
        self.with(|m| {
            m.rebuilds.push(request.clone());
            if let Some(e) = &m.fails {
                return Err(e.clone());
            }
            let button = MockupElement {
                id: "b1".into(),
                kind: MockupKind::Button,
                bounds: PixelRect::new(10, 10, 50, 20),
                text: Some("OK".into()),
                ..Default::default()
            };
            let made = Mockup {
                source: request.source.clone(),
                background_hex: "#FFFFFF".into(),
                elements: vec![button],
                brand: vec!["Xanh #1F6FEB".into()],
                is_live: false,
                window_title: None,
                arranged: vec![],
                notes: vec![],
            };
            m.made = Some(made.clone());
            Ok(made)
        })
    }
    fn revise(&self, revision: &MockupRevision, _: &Cancel) -> Outcome<MockupChange> {
        if let Some(late) = self.with(|m| m.late.clone()) {
            late.join();
        }
        match self.with(|m| m.fails.clone()) {
            Some(e) => Err(e),
            None => Ok(MockupChange { result: revision.current.clone(), summary: "Bigger button.".into() }),
        }
    }
}

// ---- The page designer and its ideas

pub fn idea() -> LayoutIdea {
    LayoutIdea { title: "Big claim".into(), why: "It is short".into(), preview_svg: "<svg/>".into() }
}

#[derive(Default)]
pub struct Designer {
    pages: u32,
    pub briefs: Vec<PageBrief>,
    pub directions: Vec<PageDirection>,
    pub changes: Vec<PageChange>,
    pub fails: Option<Fail>,
}
pub type FakeDesigner = Shared<Designer>;

impl Designer {
    fn next(&mut self, inside: &str) -> PageDesign {
        self.pages += 1;
        PageDesign { svg: format!("<svg {}{inside}/>", self.pages), width: 1440, height: 3000, summary: "A calm page".into() }
    }
}

impl PageDesigner for FakeDesigner {
    fn ideas(&self, brief: &PageBrief, _: &Cancel, on: &mut dyn FnMut(PageIdea)) -> Outcome<()> {
        self.with(|d| d.briefs.push(brief.clone()));
        on(PageIdea::Search("design tool".into()));
        on(PageIdea::Layout(idea()));
        Ok(())
    }
    fn draw(&self, brief: &PageBrief, direction: &PageDirection, _: &Cancel) -> Outcome<PageDesign> {
        Ok(self.with(|d| {
            d.briefs.push(brief.clone());
            d.directions.push(direction.clone());
            d.next("")
        }))
    }
    fn revise(&self, change: &PageChange, _: &Cancel) -> Outcome<PageDesign> {
        self.with(|d| {
            d.changes.push(change.clone());
            d.fails.clone().map_or_else(|| Ok(d.next(if change.add_fuse { " PLACE" } else { "" })), Err)
        })
    }
}

#[derive(Default)]
pub struct Ideas {
    pub did: Vec<String>,
    pub picked: Option<PixelRect>,
    pub bounds: Option<PixelRect>,
}
pub type FakeIdeas = Shared<Ideas>;

impl IdeasWindow for FakeIdeas {
    fn open(&self, _: PixelPoint) {
        self.with(|i| {
            i.did.push("open".into());
            i.bounds = Some(MONITOR);
        });
    }
    fn add_layout(&self, idea: LayoutIdea) {
        self.with(|i| i.did.push(format!("idea {}", idea.title)));
    }
    fn search(&self, query: &str) {
        self.with(|i| i.did.push(format!("search {query}")));
    }
    fn end_layouts(&self, problem: Option<&str>) {
        self.with(|i| i.did.push(format!("end {}", problem.unwrap_or_default())));
    }
    fn close(&self) {
        self.with(|i| i.bounds = None);
    }
    fn pick(&self, region: PixelRect) {
        self.with(|i| i.picked = Some(region));
    }
    fn bounds(&self) -> Option<PixelRect> {
        self.with(|i| i.bounds)
    }
}

// ---- The overlay

/// What was shown, and what the user answers.
#[derive(Default)]
pub struct Front {
    pub calls: Vec<String>,
    pub mood: MascotMood,
    pub moods: Vec<MascotMood>,
    pub reply: String,
    pub error: Option<String>,
    pub review: Option<(DesignReview, Screenshot)>,
    pub objection_replies: Vec<ObjectionReply>,
    pub plans_confirmed: u32,
    pub pictures_asked: Vec<String>,
    pub search_shown: Option<String>,
    pub comparison: Option<(Screenshot, Screenshot)>,
    pub is_undo_offered: bool,
    pub commands: Vec<CommandEntry>,
    pub lists_all: bool,
    pub setup: Option<ClaudeSetup>,
    pub tutorial: Option<TutorialStep>,
    pub mockup: Option<Mockup>,
    pub pinned: Vec<DesignFlaw>,
    pub said: Option<String>,
    pub change: Option<MockupChange>,
    pub mockup_problem: Option<String>,

    pub types: Option<TypedRequest>,
    /// Windows will not show the editor.
    pub refuses_mockups: bool,
    pub refuses_plans: bool,
    /// The user takes their time to answer about a plan.
    pub plan_waits: Option<Job>,
    pub allows_search: bool,
    pub refuses_pictures: bool,
    /// How long the walk to the first place takes.
    pub first_walk: Duration,
    pub image_choices: VecDeque<ImageChoice>,
    pub board: Option<ReferenceBoardResult>,
}
pub type FakeOverlay = Shared<Front>;

impl FakeOverlay {
    fn note(&self, call: impl Into<String>) {
        self.with(|o| o.calls.push(call.into()));
    }
    pub fn count(&self, call: &str) -> usize {
        self.with(|o| o.calls.iter().filter(|c| *c == call).count())
    }
    pub fn error(&self) -> Option<String> {
        self.with(|o| o.error.clone())
    }
    /// What was said went wrong. Nothing afterwards, until the next time.
    pub fn take_error(&self) -> String {
        self.with(|o| o.error.take()).expect("no error was shown")
    }
    pub fn mood(&self) -> MascotMood {
        self.with(|o| o.mood)
    }
    pub fn reply(&self) -> String {
        self.with(|o| o.reply.clone())
    }
}

impl Overlay for FakeOverlay {
    fn set_cursor_glow(&self, on: bool) {
        self.note(if on { "glow on" } else { "glow off" });
    }
    fn add_trail_point(&self, _: PixelPoint) {
        self.note("trail");
    }
    fn clear_trail(&self) {}
    fn show_missed_loop(&self) {
        self.note("missed loop");
    }
    fn set_mood(&self, mood: MascotMood) {
        self.with(|o| {
            o.mood = mood;
            o.moods.push(mood);
        });
    }
    fn point_at(&self, _: PixelRect, label: &str, cancel: &Cancel) -> Outcome<()> {
        cancel.sleep(self.with(|o| std::mem::take(&mut o.first_walk)))?;
        self.note(format!("point {label}"));
        Ok(())
    }
    fn show_marks(&self, _: &Screenshot, marks: Vec<ScreenMark>) {
        self.note(format!("marks {}", marks.len()));
    }
    fn clear_marks(&self) {}
    fn begin_reply(&self) {
        self.with(|o| {
            o.reply.clear();
            o.calls.push("begin".into());
        });
    }
    fn append_reply(&self, text: &str) {
        self.with(|o| o.reply += text);
    }
    fn show_progress(&self, _: Option<&str>, _: Option<f64>) {}
    fn show_review(&self, review: DesignReview, region: Screenshot) {
        self.with(|o| {
            o.review = Some((review, region));
            o.calls.push("review".into());
        });
    }
    fn show_objection_reply(&self, reply: ObjectionReply) {
        self.with(|o| o.objection_replies.push(reply));
    }
    fn ask_for_text(&self, _: PixelPoint, _: &Cancel) -> Outcome<Option<TypedRequest>> {
        Ok(self.with(|o| o.types.clone()))
    }
    fn confirm_plan(&self, _: &EditPlan, cancel: &Cancel) -> Outcome<bool> {
        let (waits, refuses) = self.with(|o| {
            o.plans_confirmed += 1;
            (o.plan_waits.clone(), o.refuses_plans)
        });
        if let Some(waits) = waits {
            waits.wait(cancel)?;
        }
        Ok(!refuses)
    }
    fn show_plan_progress(&self, _: &EditPlan, finished_steps: usize) {
        self.note(format!("progress {finished_steps}"));
    }
    fn confirm_search(&self, query: &str, _: &Cancel) -> Outcome<SearchPermission> {
        Ok(self.with(|o| {
            o.search_shown = Some(query.into());
            if o.allows_search { SearchPermission::Once } else { SearchPermission::Deny }
        }))
    }
    fn confirm_picture(&self, _: &Screenshot, prompt: &str, _: &Cancel) -> Outcome<bool> {
        Ok(self.with(|o| {
            o.pictures_asked.push(prompt.into());
            !o.refuses_pictures
        }))
    }
    fn confirm(&self, _: &str, _: &Cancel) -> Outcome<bool> {
        Ok(false)
    }
    fn show_image(&self, _: &GeneratedImage, _: &Cancel) -> Outcome<ImageChoice> {
        Ok(self.with(|o| o.image_choices.pop_front()).expect("no answer to this picture was planned"))
    }
    fn open_board(&self, _: &ScreenContext, _: PixelRect, _: &Cancel) -> Outcome<Option<ReferenceBoardResult>> {
        Ok(self.with(|o| {
            o.calls.push("board".into());
            o.board.clone()
        }))
    }
    fn show_error(&self, message: &str) {
        self.with(|o| {
            o.error = Some(message.into());
            o.calls.push("error".into());
        });
    }
    fn offer_comparison(&self, before: Screenshot, after: Screenshot) {
        self.with(|o| o.comparison = Some((before, after)));
    }
    fn set_undo_available(&self, available: bool) {
        self.with(|o| o.is_undo_offered = available);
    }
    fn show_welcome(&self, _: Vec<String>) {}
    fn set_commands(&self, commands: Vec<CommandEntry>, list_all: bool) {
        self.with(|o| (o.commands, o.lists_all) = (commands, list_all));
    }
    fn show_claude_setup(&self, setup: Option<ClaudeSetup>) {
        self.with(|o| {
            o.calls.push(format!("setup {}", setup.as_ref().map(|s| format!("{:?}", s.stage)).unwrap_or_default()));
            o.setup = setup;
        });
    }
    fn show_tutorial(&self, step: Option<TutorialStep>) {
        self.with(|o| o.tutorial = step);
    }
    fn show_hello(&self, _: &str) {}
    fn show_diagnostics(&self, _: Vec<DiagnosticRow>) {}
    fn update_diagnostics(&self, _: Vec<DiagnosticRow>) {}
    fn show_mockup(&self, mockup: Mockup, flaws: Vec<DesignFlaw>, say: Option<&str>) {
        self.with(|o| {
            (o.mockup, o.pinned, o.said) = (Some(mockup), flaws, say.map(Into::into));
            o.calls.push("mockup".into());
        });
    }
    fn open_mockup(&self, mockup: Mockup, flaws: Vec<DesignFlaw>, say: Option<&str>, cancel: &Cancel) -> Outcome<bool> {
        cancel.check()?;
        let opens = self.with(|o| !o.refuses_mockups);
        if opens {
            self.show_mockup(mockup, flaws, say);
        }
        Ok(opens)
    }
    fn update_mockup(&self, change: MockupChange) {
        self.with(|o| o.change = Some(change));
    }
    fn show_mockup_problem(&self, message: &str) {
        self.with(|o| o.mockup_problem = Some(message.into()));
    }
    fn open_terms(&self, _: PixelPoint) {
        self.note("terms");
    }
}
