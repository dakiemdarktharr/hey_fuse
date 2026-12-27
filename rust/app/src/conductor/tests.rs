use std::sync::Arc;

use fuse_free_style::{FreeStyleEnd, FreeStyleJob, FreeStyleResult};

use super::*;
use crate::fakes::*;
use crate::testing::{Shared, TempFolder, held, until};

mod answers;
mod pages;
mod talking;

const CIRCLED: PixelRect = PixelRect::new(100, 50, 200, 100);
const AT: PixelPoint = PixelPoint::new(10, 10);

fn step(action: &str) -> EditStep {
    EditStep { description: "a".into(), action: action.into(), arguments: Default::default() }
}

fn plan(steps: &[&str]) -> BrainEvent {
    let steps = steps.iter().map(|action| step(action)).collect();
    BrainEvent::Plan(EditPlan { summary: "Fix".into(), app: DesignApp::PowerPoint, steps })
}

fn two_steps() -> BrainEvent {
    plan(&["set_font", "set_font"])
}

fn flaw() -> DesignFlaw {
    DesignFlaw {
        title: "Small type".into(),
        fix: "Raise it to 24".into(),
        severity: FlawSeverity::Major,
        bounds: PixelRect::new(1, 2, 3, 4),
        ..Default::default()
    }
}

fn review(flaws: Vec<DesignFlaw>) -> BrainEvent {
    BrainEvent::Suggestions(DesignReview { ideas: vec![], palettes: vec![], flaws })
}

fn text(words: &str) -> BrainEvent {
    BrainEvent::TextDelta(words.into())
}

fn answered(words: &str, kept: Vec<i32>) -> BrainEvent {
    BrainEvent::ObjectionAnswered(ObjectionReply { text: words.into(), kept, confirm: None })
}

struct Rig {
    keep: TempFolder,
    keys: Arc<FakeKeys>,
    overlay: Arc<FakeOverlay>,
    brain: Arc<FakeBrain>,
    editor: Arc<FakeEditor>,
    images: Arc<FakeImages>,
    screen: Arc<FakeScreen>,
    settings: Arc<FakeSettings>,
    voice: FakeVoice,
    mockups: Arc<FakeMockups>,
    designer: Arc<FakeDesigner>,
    ideas: Arc<FakeIdeas>,
    commands: Arc<CommandBoard>,
    window: Arc<Shared<Option<PixelRect>>>,
    opened: Arc<Shared<Vec<String>>>,
    log: Arc<Shared<Vec<String>>>,
    tracked: Arc<Shared<Vec<String>>>,
    /// What FreeStyle was given, how it ends, and how often Fuse stepped aside before and during its work.
    built: Arc<Shared<Vec<FreeStyleJob>>>,
    work_ends: Arc<Shared<FreeStyleResult>>,
    aside: Arc<Shared<(u32, u32)>>,
    fuse: Arc<Conductor>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.fuse.close();
    }
}

impl Rig {
    fn new() -> Self {
        let keep = TempFolder::new();
        let (overlay, screen, editor) = (Arc::<FakeOverlay>::default(), screen(DesignApp::PowerPoint), editor());
        let (keys, brain, images) = (Arc::<FakeKeys>::default(), Arc::<FakeBrain>::default(), Arc::<FakeImages>::default());
        let (settings, mockups) = (Arc::<FakeSettings>::default(), Arc::<FakeMockups>::default());
        let (designer, ideas, voice) = (Arc::<FakeDesigner>::default(), Arc::<FakeIdeas>::default(), FakeVoice::default());
        let window = Arc::new(Shared::new(Some(MONITOR)));
        let (opened, log) = (Arc::<Shared<Vec<String>>>::default(), Arc::<Shared<Vec<String>>>::default());
        let tracked = Arc::<Shared<Vec<String>>>::default();
        let built = Arc::<Shared<Vec<FreeStyleJob>>>::default();
        let work_ends = Arc::new(Shared::new(FreeStyleResult { end: FreeStyleEnd::Done, text: "ok".into(), turns: 3, actions: 5 }));
        let aside = Arc::<Shared<(u32, u32)>>::default();

        let into = |list: &Arc<Shared<Vec<String>>>| -> Say {
            let list = list.clone();
            Arc::new(move |line| list.with(|l| l.push(line.into())))
        };
        let names = into(&tracked);
        let track: Track = Arc::new(move |name, _| names(name));
        let on_ui = Box::new(|run: Arc<dyn Fn() + Send + Sync>| run());
        let commands = Arc::new(CommandBoard::new(overlay.clone(), into(&log), track.clone(), Box::new(|| false), on_ui));

        let (jobs, ends, stood, stands) = (built.clone(), work_ends.clone(), aside.clone(), aside.clone());
        let studio = StudioParts {
            designer: designer.clone(),
            ideas: ideas.clone(),
            work: Box::new(move |job, say, _, _| {
                say("Placing");
                jobs.with(|jobs| jobs.push(job.clone()));
                stood.with(|a| a.1 = a.0);
                Ok(ends.with(|end| end.clone()))
            }),
            render: Box::new(|svg| Ok(svg.as_bytes().into())),
            fill_in: Box::new(|svg| Ok(svg.replace("PLACE", "TIA"))),
            step_aside: Box::new(move || stands.with(|a| a.0 += 1)),
            face_stays: Duration::ZERO,
            look_again: Duration::from_millis(5),
            canvas_patience: Duration::from_millis(400),
        };
        let (bounds, open, pictures) = (window.clone(), into(&opened), keep.path().to_owned());
        let fuse = Conductor::new(Parts {
            settings: settings.clone(),
            activation: keys.clone(),
            capture: screen.clone(),
            reader: screen.clone(),
            resolver: screen.clone(),
            brain: brain.clone(),
            images: images.clone(),
            overlay: overlay.clone(),
            voice: Arc::new(voice.clone()),
            editors: vec![editor.clone()],
            pictures: Arc::new(PictureShelf::new()),
            mockups: mockups.clone(),
            studio,
            commands: commands.clone(),
            skills: SkillLog::new(keep.join("skills.json")),
            brand: BrandMemory::new(keep.join("brand.json")),
            active_window: Arc::new(move || bounds.with(|w| *w)),
            active_handle: Arc::new(|| 42),
            active_title: Arc::new(|| Some(("POWERPNT".into(), "Deck - PowerPoint".into()))),
            cursor: Arc::new(|| PixelPoint::new(5, 5)),
            save_picture: Box::new(move |png| {
                let path = pictures.join("kept.png");
                std::fs::write(&path, png).map(|()| path)
            }),
            open_page: Arc::new(move |page| {
                open(page);
                Ok(())
            }),
            log: into(&log),
            track,
            wake_patience: Duration::from_millis(200),
            redraw_wait: Duration::ZERO,
        });
        Self {
            keep,
            keys,
            overlay,
            brain,
            editor,
            images,
            screen,
            settings,
            voice,
            mockups,
            designer,
            ideas,
            commands,
            window,
            opened,
            log,
            tracked,
            built,
            work_ends,
            aside,
            fuse,
        }
    }

    fn hold(&self) {
        self.fuse.on_keys(ActivationEvent::Started(AT));
    }
    fn release(&self, end: ActivationEnd) {
        self.fuse.on_keys(ActivationEvent::Ended(end));
    }
    fn hold_and_release(&self) {
        self.hold();
        self.release(ActivationEnd::ReleasedWithoutDrawing);
    }
    fn draw(&self, area: PixelRect) {
        circle(&self.fuse, area);
    }
    /// Circles the usual place and waits for the end.
    fn circle(&self) {
        self.draw(CIRCLED);
        self.wait();
    }
    fn type_with(&self, words: &str, files: Vec<PathBuf>) {
        self.overlay.with(|o| o.types = Some(TypedRequest { text: words.into(), files }));
        self.hold_and_release();
        self.wait();
    }
    fn types(&self, words: &str) {
        self.type_with(words, vec![]);
    }
    fn open_the_box_and_close(&self) {
        self.overlay.with(|o| o.types = None);
        self.hold_and_release();
        self.wait();
    }
    fn on(&self, event: OverlayEvent) {
        self.fuse.on_overlay(event);
    }
    /// Something the user does on the overlay, to its end.
    fn does(&self, event: OverlayEvent) {
        self.on(event);
        self.wait();
    }
    fn menu(&self, choice: MenuChoice) {
        self.does(OverlayEvent::MenuChosen(choice));
    }
    fn object(&self, words: &str) {
        self.does(OverlayEvent::ObjectionSent(Objection(words.into())));
    }
    fn command(&self, id: &str) {
        self.commands.run(id);
        self.wait();
    }
    /// A command said aloud starts a job of its own from inside a job.
    fn wait(&self) {
        self.fuse.job().join();
        self.fuse.job().join();
    }
    /// Until the page being designed rests too.
    fn settle(&self) {
        self.wait();
        self.fuse.studio.work().join();
    }
    fn applied(&self) -> u32 {
        self.editor.with(|e| e.applied)
    }
    fn undone(&self) -> u32 {
        self.editor.with(|e| e.undone)
    }
    fn asked(&self) -> usize {
        self.brain.requests().len()
    }
    fn shown_review(&self) -> DesignReview {
        self.overlay.with(|o| o.review.clone()).expect("no review was shown").0
    }
}

fn circle(fuse: &Conductor, area: PixelRect) {
    fuse.on_keys(ActivationEvent::Started(AT));
    fuse.on_keys(ActivationEvent::Drawing(PixelPoint::new(11, 11)));
    fuse.on_keys(ActivationEvent::LassoCompleted(LassoGesture { points: vec![], bounds: area, monitor: MONITOR }));
    fuse.on_keys(ActivationEvent::Ended(ActivationEnd::LassoCompleted));
}

// ---- The keys, the menu and the commands

#[test]
fn a_cancelled_hold_asks_nothing_even_after_a_loop() {
    let rig = Rig::new();
    rig.hold();
    rig.fuse.on_keys(ActivationEvent::LassoCompleted(LassoGesture { points: vec![], bounds: CIRCLED, monitor: MONITOR }));
    rig.release(ActivationEnd::Cancelled);
    rig.wait();
    assert_eq!((rig.asked(), rig.overlay.count("begin")), (0, 0));
}

#[test]
fn closing_the_text_box_asks_nothing() {
    let rig = Rig::new();
    rig.open_the_box_and_close();
    assert_eq!(rig.asked(), 0);
}

#[test]
fn an_open_stroke_says_to_close_the_loop_but_a_plain_cancel_does_not() {
    let rig = Rig::new();
    // Esc in the middle of a stroke was meant.
    for end in [ActivationEnd::MissedLoop, ActivationEnd::Cancelled] {
        rig.hold();
        rig.fuse.on_keys(ActivationEvent::Drawing(PixelPoint::new(11, 11)));
        rig.release(end);
        rig.wait();
    }
    assert_eq!((rig.overlay.count("missed loop"), rig.asked()), (1, 0));
}

#[test]
fn a_cancelled_hold_ends_at_rest_only_when_nothing_is_running() {
    let rig = Rig::new();
    rig.hold();
    rig.release(ActivationEnd::Cancelled);
    assert_eq!(rig.overlay.mood(), MascotMood::Idle);

    let (waits, answer) = held();
    rig.overlay.with(|o| {
        (o.plan_waits, o.refuses_plans) = (Some(waits), true);
        o.types = Some(TypedRequest { text: "fix the title".into(), files: vec![] });
    });
    rig.brain.answer([two_steps()]);
    rig.hold_and_release();
    until(|| rig.overlay.with(|o| o.plans_confirmed) == 1);
    rig.hold();
    rig.release(ActivationEnd::Cancelled);
    assert_eq!(rig.overlay.mood(), MascotMood::Thinking);
    drop(answer);
    rig.wait();
    assert_eq!(rig.overlay.mood(), MascotMood::Idle);
}

#[test]
fn the_menu_and_the_word_both_open_the_terminology_without_asking_claude() {
    let rig = Rig::new();
    rig.menu(MenuChoice::Terms);
    assert_eq!(rig.overlay.count("terms"), 1);
    assert!(rig.commands.run_spoken("thuật ngữ"));
    assert_eq!((rig.overlay.count("terms"), rig.asked()), (2, 0));
}

#[test]
fn a_menu_key_pressed_while_the_keys_are_held_is_all_the_release_does() {
    let rig = Rig::new();
    let would_be_asked = TypedRequest { text: "would be asked if the release opened the box".into(), files: vec![] };
    rig.overlay.with(|o| o.types = Some(would_be_asked));
    rig.hold();
    rig.menu(MenuChoice::Review);
    rig.release(ActivationEnd::ReleasedWithoutDrawing);
    rig.wait();
    assert_eq!(rig.brain.only().kind, RequestKind::RegionSuggestions);

    rig.hold();
    rig.menu(MenuChoice::Region);
    rig.fuse.on_keys(ActivationEvent::LassoCompleted(LassoGesture { points: vec![], bounds: CIRCLED, monitor: MONITOR }));
    rig.release(ActivationEnd::LassoCompleted);
    rig.wait();
    assert_eq!(rig.keys.with(|k| k.drawings), 1);
    assert_eq!(rig.brain.last().region, Some(CIRCLED));
}

#[test]
fn the_menu_reviews_the_active_window_or_says_there_is_none() {
    let rig = Rig::new();
    rig.menu(MenuChoice::Review);
    assert_eq!(rig.brain.only().region, Some(MONITOR));
    rig.window.with(|w| *w = None);
    rig.menu(MenuChoice::Review);
    assert_eq!(rig.asked(), 1);
    assert!(rig.overlay.take_error().contains("No window"));
    rig.menu(MenuChoice::Region);
    assert_eq!(rig.keys.with(|k| k.drawings), 1);
}

#[test]
fn the_text_box_offers_review_first_and_undo_only_after_an_edit() {
    let rig = Rig::new();
    let ranked = || {
        let mut ranked = rig.overlay.with(|o| o.commands.clone());
        assert!(ranked.iter().all(|c| !c.label.trim().is_empty()));
        ranked.retain(|c| c.empty_box_rank > 0);
        ranked.sort_by_key(|c| c.empty_box_rank);
        ranked.into_iter().map(|c| c.id).collect::<Vec<_>>()
    };
    rig.open_the_box_and_close();
    assert_eq!(ranked(), ["review"]);
    assert!(rig.overlay.with(|o| o.commands.iter().all(|c| c.id != "undo")));

    rig.brain.answer([two_steps()]);
    rig.types("raise the contrast of the title");
    rig.open_the_box_and_close();
    assert_eq!(ranked(), ["review", "undo"]);

    rig.command("undo");
    assert_eq!(rig.undone(), 1);
    assert!(!rig.overlay.with(|o| o.is_undo_offered));
}

#[test]
fn commands_have_unique_ids_and_words() {
    let all = Rig::new().commands.all();
    let mut ids: Vec<_> = all.iter().map(|(id, _)| *id).collect();
    let mut words: Vec<_> = all.iter().flat_map(|(_, words)| words).map(|word| crate::commands::normalize(word)).collect();
    let before = (ids.len(), words.len());
    ids.sort_unstable();
    ids.dedup();
    words.sort_unstable();
    words.dedup();
    assert_eq!((ids.len(), words.len()), before);
}

#[test]
fn a_command_that_is_not_available_does_nothing() {
    let rig = Rig::new();
    rig.command("undo");
    assert_eq!(rig.undone(), 0);
    assert!(rig.log.with(|l| l.iter().any(|line| line.contains("undo"))));
}

#[test]
fn a_new_conversation_forgets_the_old_one() {
    let rig = Rig::new();
    rig.does(OverlayEvent::NewConversationRequested);
    assert_eq!(rig.brain.with(|c| c.forgotten), 1);
}

// ---- The practice

#[test]
fn the_practice_follows_the_keys_answers_a_circle_with_the_sample_and_is_not_offered_again() {
    let rig = Rig::new();
    let step = || rig.overlay.with(|o| o.tutorial);
    rig.fuse.start_tutorial();
    assert_eq!(step(), Some(TutorialStep::HoldKeys));

    rig.circle();
    assert_eq!(step(), Some(TutorialStep::ReadReview));
    assert!(!rig.shown_review().flaws.is_empty());
    assert_eq!(rig.asked(), 0);

    rig.hold();
    assert_eq!(step(), Some(TutorialStep::Done));
    until(|| rig.settings.current().tutorial_done);
    for name in ["hold_ended", "tutorial"] {
        assert!(rig.tracked.with(|t| t.iter().any(|n| n == name)), "{name}");
    }
    rig.release(ActivationEnd::Cancelled);
}

#[test]
fn skipping_the_practice_ends_it_for_good() {
    let rig = Rig::new();
    rig.fuse.start_tutorial();
    rig.on(OverlayEvent::TutorialSkipped);
    until(|| rig.settings.current().tutorial_done);
    rig.hold();
    assert_eq!(rig.overlay.with(|o| o.tutorial), Some(TutorialStep::HoldKeys));
    rig.release(ActivationEnd::Cancelled);
}

#[test]
fn a_closed_editor_is_counted_without_its_content() {
    let rig = Rig::new();
    let session = MockupSession { moves: 3, resizes: 1, notes: 1, copies: 1, open: Duration::from_secs(95), ..Default::default() };
    rig.on(OverlayEvent::MockupClosed(session));
    assert!(rig.tracked.with(|t| t.iter().any(|n| n == "editor_closed")));
}
