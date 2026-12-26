use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use fuse_contracts::*;
use fuse_ui::*;

use super::art::{BoardArt, to_rect};
use super::editor::{Editor, Element, Target};
use super::window::{BoardWindow, Raw};
use crate::drawing::fresh_eyes::FreshView;
use crate::panels::controls::{PaperButton, said};
use crate::panels::eyes::EyesButton;
use crate::panels::factory::BoardTool;
use crate::placement::MonitorArea;
use crate::stage::offscreen::{Desktop, Sheet, color_at, plain, screen};
use crate::stage::{Layer, Surface};

const PAGE: Color = Color::rgb(236, 238, 240);
const CARD_COLOR: Color = Color::rgb(40, 90, 200);
const WORD_COLOR: Color = Color::rgb(250, 220, 30);
const ALL: PixelRect = PixelRect::new(0, 0, 600, 400);
const CARD: PixelRect = PixelRect::new(100, 100, 200, 150);
const WORD: PixelRect = PixelRect::new(120, 130, 60, 20);
const NAMES: [(&str, PixelRect); 3] = [("Trang", ALL), ("Thẻ giá", CARD), ("Giá", WORD)];
const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
const CTRL: Mods = Mods { ctrl: true, ..NONE };

const fn at(x: i32, y: i32) -> PixelPoint {
    PixelPoint::new(x, y)
}
fn poster() -> Image {
    let drawn = picture(600, 400, 1.0, |canvas| {
        for (place, color) in [(ALL, PAGE), (CARD, CARD_COLOR), (WORD, WORD_COLOR)] {
            canvas.fill_rect(to_rect(place), color);
        }
    });
    drawn.unwrap().to_image()
}
fn editor() -> Editor {
    let elements = NAMES.map(|(name, bounds)| Element { name: name.into(), bounds });
    Editor::new(BoardArt::new(poster(), 1.0), ALL, elements.into())
}
fn drag(editor: &mut Editor, from: PixelPoint, to: PixelPoint) {
    editor.press(from);
    editor.drag(at((from.x + to.x) / 2, (from.y + to.y) / 2));
    editor.drag(to);
    editor.release();
}
fn click(editor: &mut Editor, on: PixelPoint) {
    editor.press(on);
    editor.release();
}
fn flat(editor: &Editor) -> Image {
    editor.art.flatten(editor.state()).unwrap()
}
fn look(editor: &Editor, x: i32, y: i32) -> Color {
    let [r, g, b] = color_at(&flat(editor), x, y);
    Color::rgb(r, g, b)
}
fn name_at(editor: &Editor, on: PixelPoint) -> Option<String> {
    match editor.hit(on) {
        Some(Target::Element(e)) => Some(e.name.clone()),
        _ => None,
    }
}

// ---- Moving and deleting

#[test]
fn an_element_moves_with_everything_still_on_it() {
    let mut e = editor();
    assert_eq!(name_at(&e, at(130, 140)).as_deref(), Some("Giá"));
    assert_eq!(name_at(&e, at(250, 200)).as_deref(), Some("Thẻ giá"));
    // The page is as large as the region, so it is background.
    assert_eq!(e.hit(at(20, 20)), None);

    drag(&mut e, at(250, 200), at(400, 220));
    assert_eq!((look(&e, 110, 110), look(&e, 260, 130), look(&e, 280, 160)), (PAGE, CARD_COLOR, WORD_COLOR));

    // Now the word alone leaves the moved card, which closes behind it.
    e.choose(BoardTool::Select);
    drag(&mut e, at(290, 160), at(290, 350));
    assert_eq!((look(&e, 280, 160), look(&e, 280, 350)), (CARD_COLOR, WORD_COLOR));
    assert_eq!(e.describe(), ["Moved \"Thẻ giá\" right 150 px and down 20 px.", "Moved \"Giá\" right 150 px and down 210 px."]);
}

#[test]
fn a_piece_keeps_its_depth_when_what_is_under_it_is_moved() {
    let mut e = editor();
    drag(&mut e, at(130, 140), at(230, 190));
    e.choose(BoardTool::Select);
    drag(&mut e, at(110, 240), at(100, 235));
    assert_eq!(look(&e, 230, 190), WORD_COLOR);
    // The hole the word left went along inside the card.
    assert_eq!(look(&e, 125, 130), CARD_COLOR);
}

#[test]
fn deleting_takes_away_what_is_still_on_it() {
    let mut e = editor();
    e.delete();
    assert!(!e.can_undo());
    click(&mut e, at(250, 200));
    assert!(!e.can_undo());
    e.delete();
    assert_eq!((look(&e, 250, 200), look(&e, 130, 140)), (PAGE, PAGE));
    assert_eq!(e.hit(at(130, 140)), None);
    assert_eq!(e.describe(), ["Deleted \"Thẻ giá\"."]);
    e.undo();
    assert_eq!(look(&e, 130, 140), WORD_COLOR);
    assert!(e.describe().is_empty());
}

#[test]
fn a_drag_on_empty_space_cuts_out_a_piece() {
    let mut e = editor();
    drag(&mut e, at(380, 50), at(384, 54));
    assert!(!e.can_undo());
    drag(&mut e, at(60, 60), at(220, 160));
    assert!(e.can_undo());
    assert!(flat(&e).pixels() == poster().pixels(), "cut out and not moved, nothing looks different");
    drag(&mut e, at(70, 70), at(370, 270));
    assert_eq!(look(&e, 510, 310), CARD_COLOR);
    assert_eq!(e.describe(), ["Moved the piece cut out at (60, 60) right 300 px and down 200 px."]);
}

#[test]
fn nothing_can_be_moved_out_of_the_picture() {
    let mut e = editor();
    drag(&mut e, at(250, 200), at(5000, -5000));
    let middle = e.bounds_of(e.selected.as_ref()).unwrap().center();
    assert!(rect(0.0, 0.0, 600.0, 400.0).contains(middle), "{middle:?}");
}

#[test]
fn undo_and_redo_walk_the_same_path() {
    let mut e = editor();
    let mut pictures = vec![flat(&e)];
    let steps: [fn(&mut Editor); 8] = [
        |e| drag(e, at(250, 200), at(300, 210)),
        |e| {
            e.choose(BoardTool::Select);
            drag(e, at(180, 150), at(420, 60));
        },
        |e| e.nudge(10, 0),
        |e| {
            e.choose(BoardTool::Pen);
            drag(e, at(20, 300), at(200, 360));
        },
        |e| {
            e.choose(BoardTool::Arrow);
            drag(e, at(400, 300), at(500, 200));
        },
        |e| e.write(None, at(30, 30), "To hơn"),
        |e| {
            let note = e.note_at(at(35, 35));
            e.write(note.as_ref(), at(0, 0), "Nhỏ hơn");
        },
        |e| {
            e.choose(BoardTool::Select);
            click(e, at(340, 250));
            e.delete();
        },
    ];
    for (i, step) in steps.into_iter().enumerate() {
        step(&mut e);
        let now = flat(&e);
        assert!(now.pixels() != pictures[i].pixels(), "step {i} changes something");
        pictures.push(now);
    }
    for before in pictures.iter().rev().skip(1) {
        e.undo();
        assert!(flat(&e).pixels() == before.pixels());
    }
    assert!(!e.can_undo());
    e.undo();
    for after in &pictures[1..] {
        e.redo();
        assert!(flat(&e).pixels() == after.pixels());
    }
    assert!(!e.can_redo());
    // A new change after an undo starts a new path.
    e.undo();
    e.write(None, at(300, 20), "Khác");
    assert!(!e.can_redo());
}

#[test]
fn holding_an_arrow_key_is_one_step() {
    let mut e = editor();
    click(&mut e, at(250, 200));
    (0..20).for_each(|_| e.nudge(2, 0));
    assert_eq!(e.describe(), ["Moved \"Thẻ giá\" right 40 px."]);
    e.undo();
    assert!(!e.can_undo());
}

#[test]
fn drawings_are_reported_where_they_are() {
    let mut e = editor();
    e.choose(BoardTool::Pen);
    drag(&mut e, at(10, 20), at(90, 60));
    e.choose(BoardTool::Arrow);
    drag(&mut e, at(400, 300), at(402, 301));
    drag(&mut e, at(400, 300), at(500, 200));
    e.write(None, at(30, 330), " Đổi\r\nmàu ");
    let pen = "Drew by hand in the area (10, 20) to (90, 60).";
    assert_eq!(e.describe(), [pen, "Drew an arrow from (400, 300) to (500, 200).", "Note at (30, 330): \"Đổi màu\""]);
    // Drawings can be picked up again.
    e.choose(BoardTool::Select);
    drag(&mut e, at(450, 250), at(450, 260));
    click(&mut e, at(40, 340));
    e.delete();
    assert_eq!(e.describe(), [pen, "Drew an arrow from (400, 310) to (500, 210)."]);
}

// ---- The window

/// Answers with whatever the test sends, or gives up when it is cancelled.
struct Painter {
    asked: Mutex<Vec<ImageRequest>>,
    answers: Mutex<mpsc::Receiver<Outcome<GeneratedImage>>>,
    was_cancelled: AtomicBool,
}

impl Painter {
    fn new() -> (Arc<Self>, mpsc::Sender<Outcome<GeneratedImage>>) {
        let (send, answers) = mpsc::channel();
        (Arc::new(Self { asked: Mutex::default(), answers: answers.into(), was_cancelled: AtomicBool::default() }), send)
    }
    fn count(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

impl ImageGenerator for Painter {
    fn is_configured(&self) -> bool {
        true
    }
    fn generate(&self, request: &ImageRequest, cancel: &Cancel) -> Outcome<GeneratedImage> {
        self.asked.lock().unwrap().push(request.clone());
        loop {
            if let Ok(answer) = self.answers.lock().unwrap().recv_timeout(Duration::from_millis(5)) {
                return answer;
            }
            if cancel.is_cancelled() {
                self.was_cancelled.store(true, Ordering::Release);
                return Err(Fail::Cancelled);
            }
        }
    }
}

type Answers = Rc<RefCell<Vec<Option<ReferenceBoardResult>>>>;

struct Desk {
    stage: Rc<Desktop>,
    context: ScreenContext,
    region: PixelRect,
}

/// A second monitor at 150 %, left of the first, with the screenshot at half its size.
fn left() -> MonitorArea {
    screen(1200, 800, 1.5, -1200, 100)
}

impl Desk {
    fn new() -> Self {
        stop_the_clock();
        let on_screen = |r: PixelRect| PixelRect::new(-1200 + r.x * 2, 100 + r.y * 2, r.width * 2, r.height * 2);
        let elements = NAMES.iter().zip(0..).map(|((name, bounds), id)| UiElement {
            id,
            kind: "Text".into(),
            name: (*name).into(),
            bounds: on_screen(*bounds),
        });
        let context = ScreenContext {
            screenshot: Screenshot::new(poster().encode_png().unwrap(), 600, 400, left().bounds),
            app: ForegroundApp::default(),
            elements: elements.collect(),
        };
        Self { stage: Desktop::new(&[screen(1920, 1200, 1.0, 0, 0), left()]), context, region: on_screen(PixelRect::new(50, 50, 500, 320)) }
    }
    fn open_with(&self, images: Option<Arc<dyn ImageGenerator>>) -> (Rc<BoardWindow>, Answers) {
        let answers = Answers::default();
        let to = answers.clone();
        let board = BoardWindow::new(self.stage.clone(), &self.context, self.region, images, move |a| to.borrow_mut().push(a)).unwrap();
        board.show();
        // The panel lies on the island, which is not this module's.
        lay_out(&board.panel.panel.el);
        (board, answers)
    }
    fn open(&self) -> (Rc<BoardWindow>, Answers) {
        self.open_with(None)
    }
    fn sheet(&self) -> Option<Rc<Sheet>> {
        self.stage.visible(Layer::Board)
    }
}

fn lay_out(panel: &El) {
    let size = panel.measure(Size::new(450.0, 900.0));
    panel.arrange(Rect::at(Point::default(), size));
}
fn press(board: &BoardWindow, button: &str) {
    let all = [&board.panel.panel.el, &board.view.el].map(|e| e.find(button));
    all.into_iter().flatten().next().unwrap_or_else(|| panic!("no button {button}")).press();
}
fn offers(board: &BoardWindow, text: &str) -> bool {
    let button = board.view.el.find("BoardFill").filter(El::is_shown).and_then(|b| PaperButton::of(&b));
    button.is_some_and(|b| b.text() == text)
}
fn says(board: &BoardWindow, text: &str) -> bool {
    board.panel.panel.el.descendants().iter().filter(|e| e.is_shown()).filter_map(said).any(|s| s.contains(text))
}
fn pull(board: &BoardWindow, from: PixelPoint, to: PixelPoint) {
    board.view.edit(|e| drag(e, from, to));
}
fn until(done: impl Fn() -> bool) {
    for _ in 0..2000 {
        advance(Duration::ZERO);
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never happened");
}

#[test]
fn the_board_covers_its_monitor_and_gives_back_a_picture_of_the_same_size() {
    let desk = Desk::new();
    let (board, answers) = desk.open();
    let sheet = desk.sheet().unwrap();
    assert_eq!(sheet.bounds(), left().bounds);
    assert!(sheet.is_active());
    // Units on the screen to pixels in the picture: 1.5 physical pixels a unit, 2 physical pixels an image pixel.
    assert_eq!(board.view.to_image(pt(400.0, 200.0)), at(300, 150));
    assert_eq!(board.view.to_image(pt(5000.0, -5.0)), at(599, 0));
    // What the user sees is the frozen screenshot, darker outside the area.
    let shown = desk.stage.picture(left().bounds, plain);
    assert_eq!(color_at(&shown, 260, 270), [250, 220, 30]);
    assert!(color_at(&shown, 20, 20)[0] < 150);

    pull(&board, at(250, 200), at(290, 200));
    press(&board, "BoardUse");
    until(|| !answers.borrow().is_empty());
    let used = answers.borrow_mut().remove(0).unwrap();
    assert_eq!((used.image.width, used.image.height, used.image.screen_bounds), (600, 400, left().bounds));
    let picture = Image::decode(&used.image.png, None).unwrap();
    assert_eq!((picture.width(), picture.height()), (600, 400));
    assert_eq!((color_at(&picture, 110, 110), color_at(&picture, 330, 200)), ([236, 238, 240], [40, 90, 200]));
    assert_eq!(used.changes, ["Moved \"Thẻ giá\" right 40 px."]);
    drop((board, sheet));
    assert!(desk.sheet().is_none());
}

#[test]
fn an_untouched_board_gives_back_the_screenshot_itself() {
    let desk = Desk::new();
    let (board, answers) = desk.open();
    press(&board, "BoardUse");
    let used = answers.borrow_mut().remove(0).unwrap();
    assert!(Arc::ptr_eq(&used.image.png, &desk.context.screenshot.png));
    assert!(used.changes.is_empty());
}

#[test]
fn a_board_put_back_is_as_it_was_and_one_undo_from_clean() {
    let desk = Desk::new();
    let (first, _) = desk.open();
    pull(&first, at(250, 200), at(290, 200));
    let kept = first.state();
    drop(first);
    let (board, _) = desk.open();
    assert!(!says(&board, "Here is the board from last time"));
    board.restore(kept.clone());
    assert!(board.state().is_same(&kept));
    assert!(says(&board, "Here is the board from last time. Undo to start over."));
    // New pieces do not get the number of an old one.
    pull(&board, at(250, 200), at(250, 260));
    press(&board, "BoardUndo");
    press(&board, "BoardUndo");
    assert!(board.state().is_empty());
}

#[test]
fn a_board_that_cannot_be_packed_says_so_and_can_be_used_again() {
    let desk = Desk::new();
    let (board, answers) = desk.open();
    let fails = Arc::new(AtomicBool::new(true));
    let now = fails.clone();
    board.encode_with(Arc::new(move |p: Raw| if now.load(Ordering::Acquire) { Err("Hết bộ nhớ.".into()) } else { p.into_png() }));
    pull(&board, at(250, 200), at(250, 260));
    press(&board, "BoardUse");
    assert!(!board.panel.use_it.el.is_enabled());
    until(|| board.panel.use_it.el.is_enabled());
    assert!(answers.borrow().is_empty() && says(&board, "Hết bộ nhớ."));
    fails.store(false, Ordering::Release);
    press(&board, "BoardUse");
    until(|| !answers.borrow().is_empty());
    assert!(!answers.borrow()[0].as_ref().unwrap().changes.is_empty());
    assert!(!says(&board, "Hết bộ nhớ."));
}

#[test]
fn fresh_eyes_cover_the_area_until_the_board_is_pressed() {
    let desk = Desk::new();
    let (board, _) = desk.open();
    let buttons = ["ToolSelect", "ToolPen", "ToolArrow", "ToolText", "BoardUse", "BoardUndo", "FreshEyes", "Close"];
    let is_button = |e: &El| matches!(e.get_role(), Role::Button | Role::Radio);
    let found: Vec<_> = board.panel.panel.el.descendants().iter().filter(|e| is_button(e)).map(|e| e.get_id().to_string()).collect();
    assert_eq!(found, buttons);
    let seen = || color_at(&desk.stage.picture(left().bounds, plain), 220, 460);
    assert_eq!(seen(), [40, 90, 200]);
    press(&board, "FreshEyes");
    assert_eq!(board.view.fresh_view(), FreshView::Gray);
    let gray = seen();
    assert!(gray[0] == gray[1] && gray[1] == gray[2], "{gray:?}");
    // Undo and keys still change the work, and the view follows.
    pull(&board, at(250, 200), at(290, 200));
    assert_ne!(seen(), gray);

    let before = board.state();
    let eyes = EyesButton { el: board.panel.panel.el.find("FreshEyes").unwrap() };
    let host = desk.sheet().unwrap().host().clone();
    host.pointer_down(pt(300.0, 300.0), Button::Left, 1, NONE);
    host.pointer_up(pt(300.0, 300.0), Button::Left, NONE);
    assert_eq!((board.view.fresh_view(), eyes.view()), (FreshView::Normal, FreshView::Normal));
    assert!(board.state().is_same(&before));
}

#[test]
fn the_mouse_and_the_keys_work_on_the_picture() {
    let desk = Desk::new();
    let (board, _) = desk.open();
    let host = desk.sheet().unwrap().host().clone();
    // Half an image pixel more, so each lands in the middle of one.
    let units = |p: PixelPoint| pt((p.x as f64 + 0.5) / 0.75, (p.y as f64 + 0.5) / 0.75);
    host.pointer_down(units(at(250, 200)), Button::Left, 1, NONE);
    host.pointer_moved(units(at(270, 200)), NONE);
    host.pointer_moved(units(at(290, 200)), NONE);
    host.pointer_up(units(at(290, 200)), Button::Left, NONE);
    host.pointer_moved(units(at(20, 20)), NONE);
    assert_eq!(board.view.see(Editor::describe), ["Moved \"Thẻ giá\" right 40 px."]);
    host.key_down(Key::RIGHT, Mods { shift: true, ..NONE }, false);
    host.key_down(Key::DOWN, NONE, false);
    assert_eq!(board.view.see(Editor::describe), ["Moved \"Thẻ giá\" right 50 px and down 2 px."]);
    host.key_down(Key::char('Z'), CTRL, false);
    host.key_down(Key::char('Z'), CTRL, false);
    assert!(board.view.see(Editor::describe).is_empty());
    host.key_down(Key::char('Y'), CTRL, false);
    host.key_down(Key::DELETE, NONE, false);
    // Undone, nothing was selected any more.
    assert_eq!(board.view.see(Editor::describe), ["Moved \"Thẻ giá\" right 40 px."]);
}

#[test]
fn esc_never_throws_work_away_but_the_close_button_does() {
    let desk = Desk::new();
    let (board, answers) = desk.open();
    let host = desk.sheet().unwrap().host().clone();
    host.key_down(Key::ESCAPE, NONE, false);
    assert_eq!(answers.borrow_mut().pop(), Some(None));
    pull(&board, at(250, 200), at(290, 200));
    host.key_down(Key::ESCAPE, NONE, false);
    assert!(answers.borrow().is_empty());
    press(&board, "BoardUndo");
    assert!(!board.view.see(Editor::can_undo));
    assert_eq!(board.panel.undo.el.get_visibility(), Visibility::Hidden);
    pull(&board, at(250, 200), at(290, 200));
    assert_eq!(board.panel.undo.el.get_visibility(), Visibility::Visible);
    press(&board, "Close");
    assert_eq!(answers.borrow_mut().pop(), Some(None));
}

#[test]
fn a_wrong_screenshot_fails_in_the_callers_hands() {
    let mut desk = Desk::new();
    desk.context.screenshot.width = 601;
    let made = BoardWindow::new(desk.stage.clone(), &desk.context, desk.region, None, |_| {});
    let Err(Fail::Because { detail, .. }) = made else { panic!("it was taken") };
    assert_eq!(detail, "The screenshot says 601 x 400 but its picture is 600 x 400.");
    assert!(desk.sheet().is_none());
}

#[test]
fn notes_are_typed_on_the_picture() {
    let desk = Desk::new();
    let (board, _) = desk.open();
    let view = &board.view;
    view.edit(|e| e.choose(BoardTool::Text));
    view.start_writing(at(60, 300));
    view.writing().unwrap().set_text("Chữ to hơn");
    // Keys belong to the note while it is being written.
    assert!(!view.on_shared_key(Key::DELETE, NONE));
    let host = desk.sheet().unwrap().host().clone();
    host.key_down(Key::ENTER, NONE, false);
    assert!(view.writing().is_none() && host.focused() == Some(view.el.clone()));
    assert_eq!(view.see(Editor::describe), ["Note at (60, 300): \"Chữ to hơn\""]);
    view.start_writing(at(65, 305));
    assert_eq!(view.writing().unwrap().text(), "Chữ to hơn");
    view.writing().unwrap().set_text("");
    view.finish_writing();
    assert!(view.see(Editor::describe).is_empty());
    assert!(view.on_shared_key(Key::char('Z'), CTRL));
    assert_eq!(view.see(Editor::describe).len(), 1);
    assert!(view.on_shared_key(Key::char('Y'), CTRL));
    assert!(view.see(Editor::describe).is_empty());
    // Esc leaves the note as it was.
    view.start_writing(at(10, 10));
    view.writing().unwrap().set_text("x");
    host.key_down(Key::ESCAPE, NONE, false);
    assert!(view.writing().is_none() && view.see(Editor::describe).is_empty());
}

#[test]
fn a_new_screen_layout_keeps_the_work() {
    let desk = Desk::new();
    let (board, answers) = desk.open();
    pull(&board, at(250, 200), at(290, 200));
    desk.stage.change_display(&[screen(1600, 900, 1.25, 0, 0)]);
    assert_eq!(desk.sheet().unwrap().bounds(), PixelRect::new(0, 0, 1600, 900));
    assert!(answers.borrow().is_empty());
    assert_eq!(board.view.see(Editor::describe).len(), 1);
}

// ---- Generated filling

#[test]
fn better_filling_is_offered_only_where_there_is_a_hole_and_a_generator() {
    let desk = Desk::new();
    let (board, _) = desk.open_with(Some(Painter::new().0));
    assert!(!offers(&board, "Fill better"));
    pull(&board, at(250, 200), at(290, 200));
    assert!(offers(&board, "Fill better"));
    board.view.edit(|e| e.choose(BoardTool::Pen));
    assert!(!offers(&board, "Fill better"));

    let (board, _) = desk.open();
    pull(&board, at(250, 200), at(290, 200));
    assert!(board.view.el.find("BoardFill").is_none());
}

#[test]
fn a_generated_filling_changes_the_hole_and_nothing_else() {
    let (painter, answers) = Painter::new();
    let desk = Desk::new();
    let (board, _) = desk.open_with(Some(painter.clone()));
    pull(&board, at(250, 200), at(250, 330));
    assert_eq!(painter.count(), 0);
    press(&board, "BoardFill");
    until(|| painter.count() == 1);
    assert!(offers(&board, "Filling the background"));
    let request = painter.asked.lock().unwrap()[0].clone();
    assert!(request.mask.is_none() && !request.portrait && request.tier == ImageTier::Draft && request.references.len() == 1);
    let sent = Image::decode(&request.references[0], None).unwrap();
    assert_eq!((sent.width(), sent.height()), (1536, 1024));
    assert_eq!((color_at(&sent, 768, 512), color_at(&sent, 5, 5)), ([255, 0, 255], [236, 238, 240]));

    let before = board.view.see(flat);
    let teal = Image::new(1536, 1024, [128, 128, 0, 255].repeat(1536 * 1024)).encode_png().unwrap();
    answers.send(Ok(GeneratedImage { png: teal.into(), cost_usd: None })).unwrap();
    until(|| offers(&board, "Fill better"));
    let seen = |x, y| board.view.see(|e| look(e, x, y));
    assert_eq!((seen(110, 110), seen(98, 98), seen(250, 330)), (Color::rgb(0, 128, 128), PAGE, CARD_COLOR));
    board.view.edit(Editor::undo);
    assert!(board.view.see(flat).pixels() == before.pixels());
}

#[test]
fn a_failed_filling_says_why_and_can_be_tried_again() {
    let (painter, answers) = Painter::new();
    let desk = Desk::new();
    let (board, _) = desk.open_with(Some(painter.clone()));
    pull(&board, at(250, 200), at(250, 330));
    press(&board, "BoardFill");
    answers.send(Err(Fail::new("Codex chưa đăng nhập.", ""))).unwrap();
    until(|| offers(&board, "Fill better"));
    assert!(says(&board, "Codex chưa đăng nhập."));

    answers.send(Ok(GeneratedImage { png: [1, 2, 3].into(), cost_usd: None })).unwrap();
    press(&board, "BoardFill");
    until(|| offers(&board, "Fill better"));
    assert!(painter.count() == 2 && says(&board, "the image arrived damaged"));

    // Closing the board stops a picture that is still being made.
    press(&board, "BoardFill");
    until(|| painter.count() == 3);
    drop(board);
    until(|| painter.was_cancelled.load(Ordering::Acquire));
}

#[test]
fn only_what_changed_is_drawn_again() {
    let desk = Desk::new();
    let (board, _) = desk.open();
    let sheet = desk.sheet().unwrap();
    pull(&board, at(250, 200), at(290, 200));
    let whole = sheet.host().snapshot().unwrap().to_image();
    // The same moment drawn from nothing looks the same as the one reached by changes.
    board.view.place(left());
    assert!(sheet.host().snapshot().unwrap().to_image().pixels() == whole.pixels());
}

/// `FUSE_SHEET=<folder> cargo test -p fuse-overlay board::tests::a_board_to_look_at -- --ignored`
#[test]
#[ignore = "draws a picture to look at"]
fn a_board_to_look_at() {
    let desk = Desk::new();
    let (board, _) = desk.open_with(Some(Painter::new().0));
    board.view.edit(|e| {
        e.choose(BoardTool::Pen);
        for x in 0..6 {
            drag(e, at(330 + x * 20, 90), at(340 + x * 20, 110));
        }
        e.choose(BoardTool::Arrow);
        drag(e, at(420, 320), at(330, 260));
        e.write(None, at(400, 180), "Make this larger, and give it room on both sides");
        e.choose(BoardTool::Select);
        drag(e, at(250, 200), at(280, 170));
        e.point(at(170, 110));
    });
    let host = desk.sheet().unwrap().host().clone();
    let picture = host.snapshot().unwrap().to_image().encode_png().unwrap();
    std::fs::write(format!("{}/board.png", std::env::var("FUSE_SHEET").unwrap()), picture).unwrap();
}
