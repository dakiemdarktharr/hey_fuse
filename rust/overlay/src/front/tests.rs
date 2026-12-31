//! The whole overlay on a pretend desktop: what one part does to another. What a part does by itself is tested where it is.

mod door;
mod editor;
mod first_run;
mod plans;
mod questions;
mod reply;
mod review;

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::island::view::IslandView;
use crate::mockups::samples::photo;
use crate::panels::controls::{PaperButton, said};
use crate::panels::pasting::Pasted;
use crate::sounds::SoundId;
use crate::sounds::tests::FakeSound;
use crate::stage::offscreen::{Desktop, Sheet, screen};

const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
const SHIFT: Mods = Mods { shift: true, ..NONE };
const PASTE: Mods = Mods { ctrl: true, ..NONE };

type Heard = Arc<Mutex<Vec<OverlayEvent>>>;
type Lines = Arc<Mutex<Vec<String>>>;
type Listener = Box<dyn Fn(&FuseSettings) + Send + Sync>;

/// Settings that are kept nowhere.
#[derive(Default)]
struct Store {
    now: Mutex<FuseSettings>,
    listeners: Mutex<Vec<Listener>>,
}

impl SettingsStore for Store {
    fn current(&self) -> FuseSettings {
        self.now.lock().unwrap().clone()
    }
    fn on_change(&self, on: Listener) -> Box<dyn Send + Sync> {
        self.listeners.lock().unwrap().push(on);
        Box::new(())
    }
    fn save(&self, settings: FuseSettings) -> Outcome<()> {
        *self.now.lock().unwrap() = settings.clone();
        self.listeners.lock().unwrap().iter().for_each(|on| on(&settings));
        Ok(())
    }
}

/// What a question was answered, once it was.
struct Asked<T>(Rc<RefCell<Option<Outcome<T>>>>);

impl<T: 'static> Asked<T> {
    fn new() -> (Self, Done<T>) {
        let kept = Rc::new(RefCell::new(None));
        let answer = kept.clone();
        (Self(kept), Box::new(move |given| drop(answer.replace(Some(given)))))
    }
    fn is_open(&self) -> bool {
        self.0.borrow().is_none()
    }
    #[track_caller]
    fn answer(&self) -> T {
        self.0.take().expect("answered").expect("not called off")
    }
    #[track_caller]
    fn is_called_off(&self) -> bool {
        self.0.take().expect("answered").is_err_and(|why| why.is_cancelled())
    }
}

struct Desk {
    stage: Rc<Desktop>,
    store: Arc<Store>,
    front: Rc<Front>,
    sound: FakeSound,
    events: Heard,
    notes: Lines,
    copied: Rc<RefCell<Vec<String>>>,
    briefs: Rc<RefCell<Vec<(Image, String)>>>,
    clipboard_is_busy: Rc<Cell<bool>>,
    clip: Rc<RefCell<Option<Pasted>>>,
    folder: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        Self::on(name, Desktop::plain(), false)
    }
    fn on(name: &str, stage: Rc<Desktop>, adjust_only: bool) -> Self {
        stop_the_clock();
        let folder = std::env::temp_dir().join(format!("fuse-front-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let (store, sound) = (Arc::new(Store::default()), FakeSound::default());
        let (events, notes) = (Heard::default(), Lines::default());
        let (copied, briefs, clipboard_is_busy, clip) =
            <(Rc<RefCell<Vec<String>>>, Rc<RefCell<Vec<(Image, String)>>>, Rc<Cell<bool>>, _)>::default();
        let (heard, noted, taken, both, busy) = (events.clone(), notes.clone(), copied.clone(), briefs.clone(), clipboard_is_busy.clone());
        let held: Rc<RefCell<Option<Pasted>>> = clip;
        let clip = held.clone();
        let outside = Outside {
            events: Arc::new(move |event| heard.lock().unwrap().push(event)),
            noted: Arc::new(move |line| noted.lock().unwrap().push(line)),
            copy: Box::new(move |text| {
                if busy.get() {
                    return Err("busy".into());
                }
                taken.borrow_mut().push(text.into());
                Ok(())
            }),
            copy_for_ai: Rc::new(move |picture, brief| {
                both.borrow_mut().push((picture.clone(), brief.into()));
                Ok(())
            }),
            pasting: Pasting::new(move || held.borrow_mut().take(), folder.join("pasted")),
            export_folder: folder.join("export"),
        };
        let front = Front::new(store.clone(), None, stage.clone(), sound.clone(), adjust_only, outside).unwrap();
        Self { stage, store, front, sound, events, notes, copied, briefs, clipboard_is_busy, clip, folder }
    }

    /// Lets what was put off run, without time going by.
    fn settle(&self) {
        advance(Duration::ZERO);
        if let Some(sheet) = self.stage.visible(Layer::Panel) {
            sheet.host().lay_out();
        }
    }
    fn wait(&self, seconds: f64) {
        advance(Duration::from_secs_f64(seconds));
        self.settle();
    }
    fn change(&self, change: impl FnOnce(&mut FuseSettings)) {
        let mut now = self.store.current();
        change(&mut now);
        self.store.save(now).unwrap();
    }

    /// What the app was told, in short words. Only since the last look.
    fn log(&self) -> Vec<String> {
        self.events.lock().unwrap().drain(..).map(|event| short(&event)).collect()
    }
    fn notes(&self) -> Vec<String> {
        std::mem::take(&mut *self.notes.lock().unwrap())
    }
    fn sounds(&self) -> Vec<SoundId> {
        let heard = self.sound.heard();
        self.sound.0.borrow_mut().clear();
        heard
    }

    fn island(&self) -> &Rc<IslandView> {
        self.front.layer.island()
    }
    fn panel(&self) -> Option<Rc<PanelView>> {
        self.settle();
        self.front.host.current()
    }
    fn is_clear(&self) -> bool {
        self.panel().is_none()
    }
    fn sheet(&self) -> Rc<Sheet> {
        self.settle();
        self.stage.visible(Layer::Panel).expect("a panel is open")
    }
    fn all(&self) -> Vec<El> {
        self.panel().map_or(vec![], |panel| panel.el.descendants().into_iter().filter(El::is_shown).collect())
    }
    /// Everything the panel says, a line each.
    fn texts(&self) -> Vec<String> {
        self.all().iter().filter_map(read).filter(|text| !text.is_empty()).collect()
    }
    fn words(&self) -> String {
        self.texts().join(" | ")
    }
    #[track_caller]
    fn says(&self, words: &str) {
        assert!(self.words().contains(words), "\"{words}\" is not in \"{}\"", self.words());
    }
    #[track_caller]
    fn says_not(&self, words: &str) {
        assert!(!self.words().contains(words), "\"{words}\" is in \"{}\"", self.words());
    }
    fn shows(&self, id: &str) -> bool {
        self.all().iter().any(|el| &*el.get_id() == id)
    }
    #[track_caller]
    fn find(&self, id: &str) -> El {
        self.all().into_iter().find(|el| &*el.get_id() == id).unwrap_or_else(|| panic!("no {id} in \"{}\"", self.words()))
    }
    /// The ids of what can be pressed, without the way out.
    fn actions(&self) -> Vec<String> {
        let buttons = self.all().into_iter().filter(|el| PaperButton::of(el).is_some());
        buttons.map(|el| el.get_id().to_string()).filter(|id| id != "Close").collect()
    }
    #[track_caller]
    fn press(&self, id: &str) {
        let el = self.find(id);
        assert!(el.is_enabled(), "{id} cannot be pressed now");
        el.press();
        self.settle();
    }
    /// With the mouse, where it is seen.
    fn click(&self, el: &El) {
        let host = self.sheet().host().clone();
        let at = middle(el);
        host.pointer_moved(at, NONE);
        host.pointer_down(at, Button::Left, 1, NONE);
        host.pointer_up(at, Button::Left, NONE);
        self.settle();
    }
    /// On the panel's words, where nothing can be pressed.
    fn click_panel(&self) {
        let words = self.all().into_iter().find(|el| said(el).is_some()).expect("it says something");
        self.click(&words);
    }
    /// The user clicked into the panel before, unless its text box has the keyboard.
    fn key(&self, key: Key, mods: Mods) {
        let (sheet, panel) = (self.sheet(), self.panel().unwrap());
        if sheet.host().focused().is_none() {
            sheet.host().set_focus(Some(&panel.el));
        }
        sheet.host().key_down(key, mods, false);
        sheet.host().key_up(key, mods);
        self.settle();
    }
    fn esc(&self) {
        self.key(Key::ESCAPE, NONE);
    }
    /// The user is in another app and presses Esc there. False when Fuse has not borrowed it.
    fn esc_elsewhere(&self) -> bool {
        let is_heard = self.stage.press(Key::ESCAPE);
        self.settle();
        is_heard
    }
    fn click_island(&self) {
        self.island().click();
        self.settle();
    }

    fn asks_text(&self) -> Asked<Option<TypedRequest>> {
        let (asked, done) = Asked::new();
        self.front.ask_for_text(done);
        self.settle();
        asked
    }
    fn typed(&self) -> String {
        self.find("AskText").widget::<Input>().unwrap().text()
    }
    fn write(&self, text: &str) {
        let field = self.find("AskText");
        field.widget::<Input>().unwrap().set_text(&field, text);
        self.settle();
    }
    fn write_and(&self, text: &str, key: Key) {
        self.write(text);
        self.key(key, NONE);
    }
    fn paste(&self, image: Option<Image>, files: &[PathBuf]) {
        self.clip.replace(Some(Pasted { image, files: files.to_vec() }));
        self.key(Key::char('V'), PASTE);
    }
    fn marks(&self) -> Vec<String> {
        self.front.layer.marks().into_iter().map(|mark| mark.text.unwrap_or_default()).collect()
    }
    fn is_blank(&self) -> bool {
        self.front.layer.canvases().iter().all(|canvas| canvas.is_empty())
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.front.close();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn read(el: &El) -> Option<String> {
    PaperButton::of(el).map(|button| button.text()).or_else(|| said(el))
}
fn middle(el: &El) -> Point {
    el.to_window().bounds(Rect::at(Point::default(), el.size())).center()
}
/// Where it is in its window.
fn place(el: &El) -> Rect {
    el.to_window().bounds(Rect::at(Point::default(), el.size()))
}

fn short(event: &OverlayEvent) -> String {
    match event {
        OverlayEvent::IdeaChosen(idea) => format!("idea {}", idea.title),
        OverlayEvent::MenuChosen(choice) => format!("menu {choice:?}"),
        OverlayEvent::FixRequested(flaws) => format!("fix {}", flaws.len()),
        OverlayEvent::RebuildRequested => "rebuild".into(),
        OverlayEvent::NextStepRequested => "next".into(),
        OverlayEvent::CancelRequested => "cancel".into(),
        OverlayEvent::UndoRequested => "undo".into(),
        OverlayEvent::NewConversationRequested => "new".into(),
        OverlayEvent::CommandChosen(id) => format!("command {id}"),
        OverlayEvent::DiagnosticAction(id) => format!("diagnostic {id}"),
        OverlayEvent::CopyReportRequested => "copy report".into(),
        OverlayEvent::OpenLogRequested => "open log".into(),
        OverlayEvent::MockupRevisionRequested(revision) => format!("revise {}", revision.note),
        OverlayEvent::MockupClosed(_) => "mockup closed".into(),
        OverlayEvent::MockupCopied { .. } => "mockup copied".into(),
        OverlayEvent::ClaudeSetupChosen(action) => format!("setup {action:?}"),
        OverlayEvent::TutorialSkipped => "skipped".into(),
        OverlayEvent::ObjectionSent(objection) => format!("objection {}", objection.0),
    }
}

// ---- Made-up answers

/// An area of 400 x 300 in the upper left of the screen, at its real size.
fn region() -> Screenshot {
    Screenshot::new(vec![], 400, 300, PixelRect::new(40, 40, 400, 300))
}
fn picture_of(width: i32, height: i32) -> Screenshot {
    Screenshot::new(photo(width, height), width, height, PixelRect::new(40, 40, width, height))
}
fn flaw(title: &str, severity: FlawSeverity, (x, y, w, h): (i32, i32, i32, i32), why: &str) -> DesignFlaw {
    DesignFlaw {
        title: title.into(),
        fix: "Sửa".into(),
        severity,
        bounds: PixelRect::new(x, y, w, h),
        why: why.into(),
        ..Default::default()
    }
}
fn idea(title: &str, why: &str) -> LayoutIdea {
    let preview_svg = r##"<svg viewBox="0 0 160 100"><rect width="80" height="100" fill="#414b3c"/></svg>"##;
    LayoutIdea { title: title.into(), why: why.into(), preview_svg: preview_svg.into() }
}
fn palette(name: &str, hexes: &[&str]) -> Palette {
    let color = |hex: &&str| PaletteColor { hex: hex.to_string(), role: "Nền".into() };
    Palette { name: name.into(), colors: hexes.iter().map(color).collect(), why: "Dịu, đủ tương phản.".into() }
}
/// Two flaws, with a palette and layouts.
fn a_review() -> DesignReview {
    let broken = LayoutIdea {
        preview_svg: "<svg viewBox='0 0 10 10'><path d='M1 q'/></svg>".into(),
        ..idea("Chữ lớn", "Hợp khi xem từ xa.")
    };
    DesignReview {
        ideas: vec![idea("Hai cột", "Đọc một lượt từ trái sang phải."), idea("Canh giữa", "Tiêu đề là điểm nhìn đầu tiên."), broken],
        palettes: vec![palette("Xanh lá", &["#EFEEE5", "#373D36", "#C7D27B", "#A6B66C"])],
        flaws: vec![
            flaw("Chữ chân trang quá nhạt", FlawSeverity::Major, (30, 240, 140, 24), ""),
            flaw("Hai dòng chân trang bị lệch", FlawSeverity::Minor, (230, 236, 130, 24), ""),
        ],
    }
}
/// As its flaws arrive, before the rest.
fn early() -> DesignReview {
    DesignReview { flaws: a_review().flaws, ..Default::default() }
}
/// One flaw of each severity, two with a reason.
fn three() -> DesignReview {
    let flaws = vec![
        flaw("Tiêu đề chìm vào ảnh nền", FlawSeverity::Critical, (30, 120, 200, 40), "Người xem không đọc được thông điệp chính."),
        flaw("Chữ chân trang quá nhạt", FlawSeverity::Major, (30, 240, 140, 24), ""),
        flaw("Hai dòng chân trang bị lệch", FlawSeverity::Minor, (230, 236, 130, 24), "Mắt thấy hai khối thay vì một."),
    ];
    DesignReview { flaws, ..Default::default() }
}
fn a_plan() -> EditPlan {
    let step = |description: &str, action: &str, arguments: &[(&str, &str)]| EditStep {
        description: description.into(),
        action: action.into(),
        arguments: arguments.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
    };
    EditPlan {
        summary: "Sửa chân trang".into(),
        app: DesignApp::PowerPoint,
        steps: vec![
            step("Tăng tương phản chữ chân trang", "set_font", &[("shape", "#7"), ("color", "#252421")]),
            step("Căn thẳng hai dòng chân trang", "place", &[("shape", "#8"), ("x", "48")]),
        ],
    }
}
fn checks() -> Vec<DiagnosticRow> {
    let row = |id: &str, text: &str, is_problem, action: Option<&str>| DiagnosticRow {
        id: id.into(),
        text: text.into(),
        is_problem,
        action_id: action.map(Into::into),
    };
    vec![
        row("version", "Fuse 0.3.0", false, None),
        row("claude", "Claude Code chưa đăng nhập", true, Some("openClaude")),
        row("voice", "Giọng nói: đang tải 41%", false, None),
        row("mic", "Microphone: say something", false, Some("testMic")),
    ]
}
