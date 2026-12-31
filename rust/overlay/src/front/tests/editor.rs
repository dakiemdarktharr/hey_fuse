//! The page editor and the board, as the rest of Fuse opens and closes them.

use super::*;
use crate::mockups::samples::{pricing, pricing_flaws};

fn is_editing(desk: &Desk) -> bool {
    desk.front.is_editing().load(Ordering::Acquire)
}
fn editor(desk: &Desk) -> Rc<MockupWindow> {
    let window = desk.front.mockup().expect("the editor is open");
    desk.stage.visible(Layer::Board).unwrap().host().lay_out();
    window
}
fn press(desk: &Desk, id: &str) {
    editor(desk).view.el.find(id).unwrap().press();
    desk.settle();
}
fn sessions(desk: &Desk) -> Vec<MockupSession> {
    let events = std::mem::take(&mut *desk.events.lock().unwrap());
    events.into_iter().filter_map(|event| if let OverlayEvent::MockupClosed(session) = event { Some(session) } else { None }).collect()
}

#[test]
fn the_editor_says_how_it_was_used_once_however_it_ends() {
    let desk = Desk::new("sessions");
    let open = || desk.front.show_mockup(pricing(), &[], None);
    open();
    assert!(is_editing(&desk));
    editor(&desk).view.edit(|e| e.select(Some("button")));
    let host = desk.stage.visible(Layer::Board).unwrap().host().clone();
    host.key_down(Key::RIGHT, NONE, false);
    host.key_up(Key::RIGHT, NONE);
    press(&desk, "CopyForAi");
    press(&desk, "CopyForAi");
    press(&desk, "Close");
    let used = sessions(&desk);
    assert_eq!((used.len(), used[0].moves, used[0].copies), (1, 1, 2));
    assert!(!is_editing(&desk) && desk.front.mockup().is_none() && desk.stage.visible(Layer::Board).is_none());
    // Replaced by another page, and open as Fuse quits.
    open();
    open();
    assert_eq!(sessions(&desk).len(), 1);
    desk.front.close();
    desk.front.close();
    assert_eq!(sessions(&desk).len(), 1);
    assert!(!is_editing(&desk));
}

#[test]
fn alt_f4_closes_the_editor_and_the_next_one_opens() {
    let desk = Desk::new("alt-f4");
    desk.front.show_mockup(pricing(), &[], None);
    desk.stage.visible(Layer::Board).unwrap().press_alt_f4();
    desk.settle();
    assert!(!is_editing(&desk) && desk.front.mockup().is_none());
    assert_eq!(sessions(&desk).len(), 1);
    desk.front.show_mockup(pricing(), &[], None);
    assert!(is_editing(&desk) && desk.stage.visible(Layer::Board).is_some());
}

#[test]
fn copy_for_ai_gives_the_picture_and_the_brief_and_leaves_no_file_behind() {
    let desk = Desk::new("copy");
    desk.front.show_mockup(pricing(), &pricing_flaws(), None);
    press(&desk, "CopyForAi");
    let briefs = desk.briefs.borrow();
    let [(picture, brief)] = briefs.as_slice() else { panic!("{} copies", briefs.len()) };
    assert!(picture.width() >= 800 && brief.contains("Nút mua quá nhỏ"), "{brief}");
    // Only a live page is looked at again afterwards.
    assert!(desk.log().is_empty());
    // The picture is also a file, for a chat that takes no pictures from the clipboard.
    let export = desk.folder.join("export");
    assert_eq!(std::fs::read_dir(&export).unwrap().count(), 1);
    desk.front.empty_exports();
    assert!(!export.exists() && desk.notes().is_empty());

    drop(briefs);
    desk.front.show_mockup(Mockup { is_live: true, ..pricing() }, &[], None);
    desk.log();
    press(&desk, "CopyForAi");
    assert_eq!(desk.log(), ["mockup copied"]);
}

#[test]
fn a_copied_picture_that_is_in_use_is_noted_instead_of_stopping_fuse() {
    use std::os::windows::fs::OpenOptionsExt;
    let desk = Desk::new("locked");
    let export = desk.folder.join("export");
    std::fs::create_dir_all(&export).unwrap();
    let held = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(export.join("page.png")).unwrap();
    desk.front.empty_exports();
    assert!(desk.notes()[0].contains("Could not clear the copied pictures"));
    drop(held);
    desk.front.empty_exports();
    assert!(!export.exists());
}

#[test]
fn a_change_of_the_wrong_size_leaves_the_page_and_a_late_one_is_dropped() {
    let desk = Desk::new("changes");
    desk.front.show_mockup(pricing(), &[], None);
    let small = Mockup { source: Screenshot::new(photo(400, 250), 400, 250, PixelRect::new(0, 0, 400, 250)), ..pricing() };
    desk.front.update_mockup(MockupChange { result: small, summary: "Xong.".into() });
    assert!(desk.notes()[0].contains("400 x 250"));
    assert_eq!(editor(&desk).view.see(|e| e.find("button").cloned()).unwrap().bounds, PixelRect::new(64, 330, 160, 48));
    desk.front.show_mockup_problem("Claude ngắt giữa chừng.");
    let shown: Vec<_> = editor(&desk).view.el.descendants().iter().filter(|el| el.is_shown()).filter_map(said).collect();
    assert!(shown.iter().any(|line| line.contains("Claude ngắt giữa chừng.")), "{shown:?}");
    press(&desk, "Close");
    desk.front.update_mockup(MockupChange { result: pricing(), summary: "Xong.".into() });
    assert!(desk.front.mockup().is_none() && desk.notes()[0].contains("dropped"));
    // With the editor gone, a problem has a panel of its own.
    desk.front.show_mockup_problem("Claude ngắt giữa chừng.");
    desk.says("Claude ngắt giữa chừng.");
}

#[test]
fn a_page_that_cannot_be_drawn_is_said_and_nothing_opens() {
    let desk = Desk::new("undrawable");
    let source = Screenshot { png: vec![1, 2, 3].into(), ..pricing().source };
    assert!(!desk.front.show_mockup(Mockup { source, ..pricing() }, &[], None));
    assert!(desk.front.mockup().is_none() && !is_editing(&desk) && desk.stage.visible(Layer::Board).is_none());
    assert!(!desk.is_clear() && desk.notes()[0].contains("did not open"));
}

// ---- The board

fn on_screen() -> ScreenContext {
    ScreenContext {
        screenshot: Screenshot::new(photo(600, 400), 600, 400, PixelRect::new(0, 0, 600, 400)),
        app: ForegroundApp::default(),
        elements: vec![],
    }
}
fn open_board(desk: &Desk, region: PixelRect) -> Asked<Option<ReferenceBoardResult>> {
    let (asked, done) = Asked::new();
    desk.front.open_board(&on_screen(), region, done);
    desk.settle();
    asked
}
/// Deletes a rectangle in the middle, with the mouse and the keyboard.
fn change_board(desk: &Desk) {
    let host = desk.stage.visible(Layer::Board).unwrap().host().clone();
    host.lay_out();
    host.pointer_moved(pt(200.0, 150.0), NONE);
    host.pointer_down(pt(200.0, 150.0), Button::Left, 1, NONE);
    host.pointer_moved(pt(230.0, 170.0), NONE);
    host.pointer_moved(pt(300.0, 220.0), NONE);
    host.pointer_up(pt(300.0, 220.0), Button::Left, NONE);
    host.key_down(Key::DELETE, NONE, false);
    host.key_up(Key::DELETE, NONE);
    desk.settle();
}
const BACK: &str = "Here is the board from last time. Undo to start over.";

#[test]
fn a_board_closed_unused_comes_back_for_the_same_area_only() {
    let desk = Desk::new("board");
    let area = PixelRect::new(50, 50, 500, 320);
    let asked = open_board(&desk, area);
    assert!(desk.stage.visible(Layer::Board).is_some());
    change_board(&desk);
    assert!(desk.shows("BoardUndo"));
    desk.press("Close");
    assert!(asked.answer().is_none() && desk.stage.visible(Layer::Board).is_none());
    // Nearly the same loop.
    let asked = open_board(&desk, PixelRect::new(53, 48, 496, 324));
    desk.says(BACK);
    assert!(desk.shows("BoardUndo"));
    // A newer question closes it.
    desk.asks_text();
    assert!(asked.answer().is_none() && desk.stage.visible(Layer::Board).is_none());
    desk.press("Close");
    open_board(&desk, PixelRect::new(300, 200, 200, 150));
    desk.says_not(BACK);
}

#[test]
fn a_board_that_was_used_is_forgotten() {
    let desk = Desk::new("board-used");
    let area = PixelRect::new(50, 50, 500, 320);
    let asked = open_board(&desk, area);
    change_board(&desk);
    desk.press("BoardUse");
    // The picture is made on another thread.
    for _ in 0..500 {
        if !asked.is_open() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        desk.settle();
    }
    let used = asked.answer().unwrap();
    assert_eq!((used.image.width, used.image.height, used.changes.len()), (600, 400, 1));
    open_board(&desk, area);
    desk.says_not(BACK);
}
