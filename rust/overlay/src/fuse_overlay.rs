//! The overlay from any thread: each call goes to the UI thread, in the order made there. Those that wait for the user block the thread
//! that asks.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use fuse_contracts::*;
use fuse_ui::{Clipboard, Image};

use crate::away::Home;
use crate::front::{Done, Front, HELLO_STAYS, Outside};
use crate::ideas::window as ideas;
use crate::panels::pasting::Pasting;
use crate::panels::words::fill;
use crate::screen::WindowStage;
use crate::settings::{DeleteLog, SettingsWindow};
use crate::sounds::wav::WavPlayer;
use crate::stage::Stage;
use crate::terms::{self, TermsWindow};

/// Opens an address in the user's own browser.
pub type OpenPage = Arc<dyn Fn(&str) -> Outcome<()> + Send + Sync>;

/// What the app gives.
pub struct Setup {
    pub settings: Arc<dyn SettingsStore>,
    /// Lets the board fill holes with a generated picture. Without it that button is not offered.
    pub images: Option<Arc<dyn ImageGenerator>>,
    /// Adjust page is all Fuse does: the island has no menu, and a click on it adjusts the page.
    pub adjust_only: bool,
    /// Called on the UI thread.
    pub events: Sink<OverlayEvent>,
    /// A line for the app's log, in English. Called on any thread, rarely.
    pub noted: Sink<String>,
    /// Where the browser in Fuse's own windows keeps cookies and its cache.
    pub browser_folder: PathBuf,
    pub open_page: OpenPage,
}

/// Points of one stroke that wait for the UI thread. It takes them all at once; None after that.
type Batch = Arc<Mutex<Option<Vec<PixelPoint>>>>;

pub struct FuseOverlay {
    home: Arc<Home<Front>>,
    terms: Arc<Home<Terms>>,
    /// Ends the watch on the settings.
    _settings: Box<dyn Send + Sync>,
    trail: Mutex<Option<Batch>>,
    is_editing: Arc<AtomicBool>,
    editor_generation: Arc<AtomicUsize>,
}

struct Terms {
    window: Rc<TermsWindow>,
    stage: Rc<dyn Stage>,
}

impl FuseOverlay {
    /// Called on the UI thread.
    pub fn new(setup: Setup) -> Outcome<Self> {
        let outside = Outside {
            events: setup.events.clone(),
            noted: setup.noted.clone(),
            copy: Box::new(|text| copy(None, text)),
            copy_for_ai: Rc::new(|picture, brief| copy(Some(picture), brief)),
            pasting: Pasting::from_clipboard(),
            export_folder: std::env::temp_dir().join("Fuse").join("export"),
        };
        let failed = setup.noted.clone();
        let player = WavPlayer::new(move |problem| failed(problem));
        let stage: Rc<dyn Stage> = WindowStage::new()?;
        let front = Front::new(setup.settings.clone(), setup.images, stage.clone(), player, setup.adjust_only, outside)?;
        let overlay = Self::around(front, &setup.settings, stage, setup.browser_folder, setup.open_page, setup.noted);
        // Later, so that whoever listens is there.
        overlay.post(|front| {
            front.empty_exports();
            tell_broken_sounds(front, &WavPlayer::problems());
        });
        Ok(overlay)
    }

    pub(crate) fn around(
        front: Rc<Front>,
        settings: &Arc<dyn SettingsStore>,
        stage: Rc<dyn Stage>,
        browser_folder: PathBuf,
        open_page: OpenPage,
        noted: Sink<String>,
    ) -> Self {
        let is_editing = front.is_editing().clone();
        let editor_generation = front.editor_generation.clone();
        let home = Arc::new(Home::of(front));
        let to_change = Arc::downgrade(&home);
        let watch = settings.on_change(Box::new(move |now| {
            let now = now.clone();
            if let Some(home) = to_change.upgrade() {
                home.ask(move |front| front.settings_changed(&now));
            }
        }));
        let to_tell = Arc::downgrade(&home);
        let failed = move |problem: &str| {
            let problem = problem.to_owned();
            if let Some(home) = to_tell.upgrade() {
                home.ask(move |front| front.show_error(&problem));
            }
        };
        let outside = terms::Outside {
            open_elsewhere: Box::new(move |page| open_page(page)),
            failed: Box::new(failed),
            noted: Box::new(move |line| noted(line)),
        };
        let terms = Terms { window: TermsWindow::new(browser_folder, outside), stage };
        let terms = Arc::new(Home::of(Rc::new(terms)));
        Self { home, terms, _settings: watch, trail: Mutex::default(), is_editing, editor_generation }
    }

    /// Takes all of it off the screen for good, and the copied pages off the disk.
    pub fn close(&self) {
        // At once when this is the UI thread: as Fuse quits, nothing posted runs any more.
        self.home.ask_at_once(|front| {
            front.close();
            front.empty_exports();
        });
    }

    /// The page editor is open.
    pub fn is_editing(&self) -> bool {
        self.is_editing.load(Ordering::Acquire)
    }
    /// [`Overlay::show_hello`] for a line that needs more or less time.
    pub fn show_hello_for(&self, text: &str, stays: Duration) {
        let text = text.to_owned();
        self.post(move |front| front.show_hello(&text, stays));
    }

    pub(crate) fn post(&self, act: impl FnOnce(&Rc<Front>) + Send + 'static) {
        // Points that come after this are a stroke of their own, so nothing overtakes anything. Held until it is posted.
        let mut trail = self.trail.lock().unwrap();
        *trail = None;
        self.home.ask(act);
    }

    /// A replacement may already be queued when the answer arrives. Check again on the UI thread.
    fn post_to_editor(&self, act: impl FnOnce(&Front) + Send + 'static) {
        let recipient = self.editor_generation.load(Ordering::Acquire);
        self.post(move |front| {
            if recipient == front.editor_generation.load(Ordering::Acquire) {
                act(front);
            }
        });
    }

    /// Asks the user and waits. `ask` gives a number for `call_off`.
    fn wait<T: Send + 'static>(
        &self,
        cancel: &Cancel,
        ask: impl FnOnce(&Front, Done<T>) -> u64 + Send + 'static,
        call_off: fn(&Front, u64),
    ) -> Outcome<T> {
        assert!(!self.home.is_here(), "the UI thread cannot wait for the user");
        cancel.check()?;
        let (send, answer) = mpsc::channel();
        let asked = Arc::new(Mutex::new(None));
        let number = asked.clone();
        self.post(move |front| {
            let done = Box::new(move |given| drop(send.send(given)));
            *number.lock().unwrap() = Some(ask(front, done));
        });
        // Registered after the question was posted, so calling it off comes after it too.
        let home = Arc::downgrade(&self.home);
        let _guard = cancel.on_cancel(move || {
            if let Some(home) = home.upgrade() {
                home.ask(move |front| {
                    let number = *asked.lock().unwrap();
                    if let Some(number) = number {
                        call_off(front, number);
                    }
                });
            }
        });
        // Nobody answers once Fuse has quit.
        answer.recv().unwrap_or(Err(Fail::Cancelled))
    }
    fn question<T: Send + 'static>(&self, cancel: &Cancel, ask: impl FnOnce(&Front, Done<T>) -> u64 + Send + 'static) -> Outcome<T> {
        self.wait(cancel, ask, Front::call_off)
    }
}

fn check_share(done: Option<f64>) {
    assert!(done.is_none_or(|share| (0.0..=1.0).contains(&share)), "a share is from 0 to 1, not {done:?}");
}

/// Puts words on the clipboard. The error is Windows' own.
pub fn copy_text(text: &str) -> Result<(), String> {
    copy(None, text)
}

/// Everything in one copy, so a chat takes the picture and a terminal takes the words.
fn copy(picture: Option<&Image>, text: &str) -> Result<(), String> {
    let put = || {
        let clipboard = Clipboard::open()?;
        clipboard.clear()?;
        if let Some(picture) = picture {
            clipboard.put_picture(picture)?;
        }
        clipboard.put_text(text)
    };
    put().map_err(|why: windows::core::Error| why.message())
}

/// A sound that cannot be played is said when Fuse starts, never skipped quietly.
pub(crate) fn tell_broken_sounds(front: &Front, problems: &[String]) {
    if problems.is_empty() {
        return;
    }
    front.note(format!("Sounds failed to load: {}", problems.join("; ")));
    let names: Vec<_> = problems.iter().filter_map(|problem| problem.split(' ').next()).collect();
    front.show_error(&fill("SoundsBroken", &[&names.join(", ")]));
}

impl Overlay for FuseOverlay {
    fn set_cursor_glow(&self, on: bool) {
        self.post(move |front| front.set_cursor_glow(on));
    }
    fn add_trail_point(&self, point: PixelPoint) {
        // They come far faster than the screen is drawn.
        let mut trail = self.trail.lock().unwrap();
        if let Some(batch) = &*trail
            && let Some(points) = &mut *batch.lock().unwrap()
        {
            return points.push(point);
        }
        let batch: Batch = Arc::new(Mutex::new(Some(vec![point])));
        *trail = Some(batch.clone());
        self.home.ask(move |front| {
            let points = batch.lock().unwrap().take();
            front.layer.add_trail(&points.unwrap_or_default());
        });
    }
    fn clear_trail(&self) {
        self.post(|front| front.layer.clear_trail());
    }
    fn show_missed_loop(&self) {
        self.post(|front| front.show_missed_loop());
    }
    fn set_mood(&self, mood: MascotMood) {
        self.post(move |front| front.set_mood(mood));
    }
    fn point_at(&self, target: PixelRect, _label: &str, cancel: &Cancel) -> Outcome<()> {
        self.wait(cancel, move |front, done| front.point_at(target, done), |front, id| front.layer.cancel_pointing(id))?;
        // Called off, the brush stops on its way, which also ends the wait.
        cancel.check()
    }
    fn show_marks(&self, source: &Screenshot, marks: Vec<ScreenMark>) {
        let source = source.clone();
        self.post(move |front| front.show_marks(&source, marks));
    }
    fn clear_marks(&self) {
        self.post(|front| front.clear_marks());
    }
    fn begin_reply(&self) {
        self.post(|front| front.begin_reply());
    }
    fn append_reply(&self, text: &str) {
        let text = text.to_owned();
        self.post(move |front| front.append_reply(&text));
    }
    fn show_progress(&self, message: Option<&str>, done: Option<f64>) {
        check_share(done);
        let message = message.map(str::to_owned);
        self.post(move |front| front.show_progress(message.as_deref(), done));
    }
    fn show_review(&self, review: DesignReview, region: Screenshot) {
        self.post(move |front| front.show_review(review, region));
    }
    fn show_objection_reply(&self, reply: ObjectionReply) {
        self.post(move |front| front.show_objection_reply(&reply));
    }
    fn ask_for_text(&self, _near: PixelPoint, cancel: &Cancel) -> Outcome<Option<TypedRequest>> {
        self.question(cancel, |front, done| front.ask_for_text(done))
    }
    fn confirm_plan(&self, plan: &EditPlan, cancel: &Cancel) -> Outcome<bool> {
        let plan = plan.clone();
        self.question(cancel, move |front, done| front.confirm_plan(&plan, done))
    }
    fn show_plan_progress(&self, plan: &EditPlan, finished_steps: usize) {
        let plan = plan.clone();
        self.post(move |front| front.show_plan_progress(&plan, finished_steps));
    }
    fn confirm_search(&self, query: &str, cancel: &Cancel) -> Outcome<SearchPermission> {
        let query = query.to_owned();
        self.question(cancel, move |front, done| front.confirm_search(&query, done))
    }
    fn confirm_picture(&self, picture: &Screenshot, prompt: &str, cancel: &Cancel) -> Outcome<bool> {
        let (picture, prompt) = (picture.clone(), prompt.to_owned());
        self.question(cancel, move |front, done| front.confirm_picture(&picture, &prompt, done))
    }
    fn confirm(&self, question: &str, cancel: &Cancel) -> Outcome<bool> {
        let question = question.to_owned();
        self.question(cancel, move |front, done| front.confirm(&question, done))
    }
    fn show_image(&self, image: &GeneratedImage, cancel: &Cancel) -> Outcome<ImageChoice> {
        let image = image.clone();
        self.question(cancel, move |front, done| front.show_image(&image, done))
    }
    fn open_board(&self, context: &ScreenContext, region: PixelRect, cancel: &Cancel) -> Outcome<Option<ReferenceBoardResult>> {
        let context = context.clone();
        self.question(cancel, move |front, done| front.open_board(&context, region, done))
    }
    fn show_error(&self, message: &str) {
        let message = message.to_owned();
        self.post(move |front| front.show_error(&message));
    }
    fn offer_comparison(&self, before: Screenshot, after: Screenshot) {
        self.post(move |front| front.offer_comparison(before, after));
    }
    fn set_undo_available(&self, available: bool) {
        self.post(move |front| front.set_undo_available(available));
    }
    fn show_welcome(&self, problems: Vec<String>) {
        self.post(move |front| front.show_welcome(&problems));
    }
    fn set_commands(&self, commands: Vec<CommandEntry>, _list_all: bool) {
        // The fan lists them all, for everyone.
        self.post(move |front| front.set_commands(commands));
    }
    fn show_claude_setup(&self, setup: Option<ClaudeSetup>) {
        check_share(setup.as_ref().and_then(|setup| setup.done));
        self.post(move |front| front.show_claude_setup(setup));
    }
    fn show_tutorial(&self, step: Option<TutorialStep>) {
        self.post(move |front| front.show_tutorial(step));
    }
    fn show_hello(&self, text: &str) {
        self.show_hello_for(text, HELLO_STAYS);
    }
    fn show_diagnostics(&self, rows: Vec<DiagnosticRow>) {
        self.post(move |front| front.show_diagnostics(&rows));
    }
    fn update_diagnostics(&self, rows: Vec<DiagnosticRow>) {
        self.post(move |front| front.update_diagnostics(&rows));
    }
    fn show_mockup(&self, mockup: Mockup, flaws: Vec<DesignFlaw>, say: Option<&str>) {
        let say = say.map(str::to_owned);
        self.post(move |front| {
            front.show_mockup(mockup, &flaws, say.as_deref());
        });
    }
    fn open_mockup(&self, mockup: Mockup, flaws: Vec<DesignFlaw>, say: Option<&str>, cancel: &Cancel) -> Outcome<bool> {
        assert!(!self.home.is_here(), "the UI thread cannot wait for itself");
        let (say, stop) = (say.map(str::to_owned), cancel.clone());
        let (send, answer) = mpsc::channel();
        self.post(move |front| {
            let opened = stop.check().map(|()| front.show_mockup(mockup, &flaws, say.as_deref()));
            drop(send.send(opened));
        });
        // Nobody answers once Fuse has quit, or when opening stopped on a mistake.
        answer.recv().unwrap_or(Err(Fail::Cancelled))
    }
    fn update_mockup(&self, change: MockupChange) {
        self.post_to_editor(move |front| front.update_mockup(change));
    }
    fn show_mockup_problem(&self, message: &str) {
        let message = message.to_owned();
        self.post_to_editor(move |front| front.show_mockup_problem(&message));
    }
    fn open_terms(&self, near: PixelPoint) {
        self.terms.ask(move |terms| terms.window.open(&terms.stage.monitors(), near));
    }
}

impl Drop for FuseOverlay {
    fn drop(&mut self) {
        self.close();
    }
}

/// The window with design ideas. Called on the UI thread; `told` and `noted` are too.
pub fn ideas_window(
    browser_folder: PathBuf,
    open_page: OpenPage,
    told: impl Fn(IdeasEvent) + 'static,
    noted: impl Fn(String) + 'static,
) -> Outcome<impl IdeasWindow> {
    let stage = WindowStage::new()?;
    let outside = ideas::Outside {
        monitors: Box::new(move || stage.monitors()),
        open_elsewhere: Box::new(move |page| open_page(page)),
        told: Box::new(told),
        noted: Box::new(noted),
    };
    Ok(ideas::Ideas::new(browser_folder, outside))
}

/// The settings, in a window of their own. Called on the UI thread.
pub fn open_settings(settings: Arc<dyn SettingsStore>, delete_skill_log: Option<DeleteLog>, adjust_only: bool) -> Outcome<SettingsWindow> {
    SettingsWindow::open(&*WindowStage::new()?, settings, delete_skill_log, adjust_only)
}
