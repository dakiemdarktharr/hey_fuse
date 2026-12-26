//! The parts together. What answers as `claude` and `codex` are the two small programs in `examples`.

mod answering;
mod asking;
mod attachments;
mod codex;
mod guiding;
mod mockups;
mod objecting;
mod pages;
mod replies;
mod setup;

use std::collections::HashMap;
use std::ops::Deref;
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{env, fs, thread};

use fuse_contracts::*;

use crate::win::{self, test_pictures};
use crate::{BrainOptions, ClaudeBrain};

pub const DESIGN_GUIDE: &str = "CRITERIA\n{\"flaws\":[{\"title\":\"\"}]}";

/// Where Cargo puts what it builds; the tests themselves are some folders deeper.
fn target() -> PathBuf {
    let tests = env::current_exe().unwrap();
    let folder = tests.ancestors().find(|folder| folder.join("examples").join("fake_claude.exe").is_file());
    folder.expect("the stand-ins are missing: run `cargo test -p fuse-brain` or `cargo build -p fuse-brain --examples`").into()
}

/// One of the two stand-ins, which Cargo builds with the tests.
fn stand_in(name: &str) -> PathBuf {
    target().join("examples").join(format!("{name}.exe"))
}

/// A new folder in the target folder, removed with all in it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let folder = target().join("fuse-brain-tests").join(win::random_hex::<8>());
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A virus scanner may still hold a program that was copied here.
        for _ in 0..50 {
            if fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if !thread::panicking() {
            panic!("{} could not be removed", self.0.display());
        }
    }
}

/// What was reported for the log.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn sink(&self) -> Sink<String> {
        let lines = self.0.clone();
        Arc::new(move |line| lines.lock().unwrap().push(line))
    }
    fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

fn options(folder: &Path) -> BrainOptions {
    BrainOptions {
        claude_path: Some(stand_in("fake_claude")),
        working_directory: folder.into(),
        // On a busy PC the program itself can take seconds to start.
        silence_timeout: Duration::from_secs(20),
        ..Default::default()
    }
}

/// A brain with a folder and a log of its own. The brain is dropped first: its program works in the folder.
struct Asker {
    brain: ClaudeBrain,
    log: Log,
    folder: Folder,
}

fn asker() -> Asker {
    asker_with(|_| {})
}

fn asker_with(change: impl FnOnce(&mut BrainOptions)) -> Asker {
    asker_of(Arc::new(FakeAdvisor::default()), HashMap::new(), change)
}

fn asker_that_edits() -> Asker {
    asker_of(Arc::new(FakeAdvisor::default()), HashMap::from([(DesignApp::PowerPoint, "set_text(shape, text)".into())]), |_| {})
}

fn asker_of(advisor: Arc<dyn DesignAdvisor>, guides: HashMap<DesignApp, String>, change: impl FnOnce(&mut BrainOptions)) -> Asker {
    let (folder, log) = (Folder::new(), Log::default());
    let mut options = options(&folder);
    change(&mut options);
    Asker { brain: ClaudeBrain::new(advisor, DESIGN_GUIDE, guides, options, log.sink()), log, folder }
}

impl Asker {
    fn all(&self, request: &BrainRequest) -> Vec<BrainEvent> {
        let mut events = vec![];
        self.brain.ask(request, &Cancel::new(), &mut |event| events.push(event)).unwrap();
        events
    }

    fn say(&self, words: &str) -> String {
        text(&self.all(&ask(words)))
    }

    /// The program's id, and which question of its conversation this was.
    fn who(&self) -> (u32, u32) {
        parts(&self.say("who"))
    }

    /// The prompt last sent with this request, which starts with "promptfile" and a name.
    fn prompt(&self, request: &str) -> String {
        let name = request.split(' ').nth(1).unwrap();
        fs::read_to_string(self.folder.join(format!("{name}.txt"))).unwrap().replace("\r\n", "\n")
    }
}

fn parts(who: &str) -> (u32, u32) {
    let (id, turn) = who.split_once('/').unwrap_or_else(|| panic!("{who}"));
    (id.parse().unwrap(), turn.parse().unwrap())
}

/// Waits for a program to end. Opened while it runs, so its number cannot mean another one.
fn ends(program: &OwnedHandle) -> bool {
    win::wait(program.as_handle(), Duration::from_secs(15))
}

fn ask(text: &str) -> BrainRequest {
    BrainRequest { text: text.into(), ..Default::default() }
}

fn ask_about(kind: RequestKind, text: &str, screen: ScreenContext) -> BrainRequest {
    BrainRequest { kind, text: text.into(), screen: Some(screen), ..Default::default() }
}

/// A 400x300 picture of an 800x600 area left of the primary monitor, so image and screen pixels never coincide.
fn screen_of(app: DesignApp, elements: &[UiElement]) -> ScreenContext {
    ScreenContext {
        screenshot: Screenshot::new(png(400, 300), 400, 300, PixelRect::new(-800, 100, 800, 600)),
        app: ForegroundApp { process_name: "POWERPNT".into(), window_title: "Deck.pptx".into(), app, ..Default::default() },
        elements: elements.into(),
    }
}

fn screen() -> ScreenContext {
    screen_of(DesignApp::PowerPoint, &[])
}

fn element(id: i32, kind: &str, name: &str, bounds: PixelRect) -> UiElement {
    UiElement { id, kind: kind.into(), name: name.into(), bounds }
}

/// Each pixel holds its own position, so a crop can be checked exactly.
fn png(width: u32, height: u32) -> Png {
    let pixels: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, (x >> 8) as u8, 255])).collect();
    test_pictures::png(width, height, &pixels)
}

fn text(events: &[BrainEvent]) -> String {
    let words = events.iter().filter_map(|event| if let BrainEvent::TextDelta(text) = event { Some(text.as_str()) } else { None });
    words.collect()
}

fn points(events: &[BrainEvent]) -> Vec<&PointTarget> {
    events.iter().filter_map(|event| if let BrainEvent::Point(point) = event { Some(point) } else { None }).collect()
}

fn marks(events: &[BrainEvent]) -> Vec<&ScreenMark> {
    events.iter().filter_map(|event| if let BrainEvent::Mark(mark) = event { Some(mark) } else { None }).collect()
}

fn reviews(events: &[BrainEvent]) -> Vec<&DesignReview> {
    events.iter().filter_map(|event| if let BrainEvent::Suggestions(review) = event { Some(review) } else { None }).collect()
}

fn is_completed(events: &[BrainEvent]) -> bool {
    let completed = events.iter().filter(|event| matches!(event, BrainEvent::Completed)).count();
    completed == 1 && matches!(events.last(), Some(BrainEvent::Completed))
}

/// The message and detail of the failure that ended the answer.
fn failure(events: &[BrainEvent]) -> (&str, &str) {
    assert!(!events.iter().any(|event| matches!(event, BrainEvent::Completed)));
    match events.last() {
        Some(BrainEvent::Failed { message, detail }) => (message, detail),
        _ => panic!("no failure, but {:?}", text(events)),
    }
}

/// The same, when nothing else was shown.
fn only_failure(events: &[BrainEvent]) -> (&str, &str) {
    assert_eq!(events.len(), 1);
    failure(events)
}

#[track_caller]
fn message<T>(outcome: Outcome<T>) -> String {
    match outcome {
        Err(Fail::Because { message, detail }) => {
            assert!(!detail.is_empty(), "{message}");
            message
        }
        Err(Fail::Cancelled) => panic!("cancelled"),
        Ok(_) => panic!("no failure"),
    }
}

#[derive(Default)]
struct FakeAdvisor {
    measured: Mutex<Option<Screenshot>>,
}

impl DesignAdvisor for FakeAdvisor {
    fn measure(&self, region: &Screenshot, _: &Cancel) -> Outcome<String> {
        *self.measured.lock().unwrap() = Some(region.clone());
        Ok("CONTRAST 2.1:1".into())
    }

    fn parse_review(&self, json: &str, _: &Screenshot) -> Result<DesignReview, String> {
        serde_json::from_str::<serde_json::Value>(json).map(|_| DesignReview::default()).map_err(|e| e.to_string())
    }
}
