//! The editor alone: every point here is an image pixel of the 800 x 500 sample.

use fuse_contracts::*;
use fuse_ui::Align;

use crate::mockups::art::{self, SMALLEST_SHARE};
use crate::mockups::editor::{Counts, Editor, Guide, Handle, Press, SMALLEST, Sides};
use crate::mockups::samples::{bounds, pricing};

const BUTTON: PixelRect = PixelRect::new(64, 330, 160, 48);

const fn at(x: i32, y: i32) -> PixelPoint {
    PixelPoint::new(x, y)
}
fn editor() -> Editor {
    Editor::new(pricing())
}
fn drag(editor: &mut Editor, from: PixelPoint, dx: i32, dy: i32) {
    editor.press(from, Press::Plain);
    editor.drag(at(from.x + dx / 2, from.y + dy / 2));
    editor.drag(at(from.x + dx, from.y + dy));
    editor.release();
}
/// Says whether a loop was drawn.
fn draw(editor: &mut Editor, how: Press, points: &[PixelPoint]) -> bool {
    editor.press(points[0], how);
    points[1..].iter().for_each(|p| editor.drag(*p));
    editor.release()
}

#[test]
fn a_drag_moves_by_the_image_pixels_it_covers_and_undo_puts_it_back() {
    let mut editor = editor();
    let moved = PixelRect::new(94, 340, 160, 48);
    drag(&mut editor, at(144, 354), 30, 10);
    assert_eq!(bounds(&editor, "button"), moved);
    assert_eq!(editor.selected().unwrap().id, "button");
    editor.undo();
    assert_eq!(bounds(&editor, "button"), BUTTON);
    editor.redo();
    assert_eq!(bounds(&editor, "button"), moved);
}

#[test]
fn what_was_selected_beside_something_gone_does_not_come_back() {
    let mut editor = editor();
    editor.select(Some("button"));
    editor.remove();
    editor.undo();
    editor.select(Some("button"));
    editor.toggle("title");
    editor.redo();
    assert!(editor.selection().is_empty());
    editor.toggle("photo");
    assert_eq!(editor.selection().iter().map(|e| &*e.id).collect::<Vec<_>>(), ["photo"]);
}

#[test]
fn a_short_wobble_is_a_click_not_a_move() {
    let mut editor = editor();
    drag(&mut editor, at(144, 354), 1, 1);
    assert_eq!(bounds(&editor, "button"), BUTTON);
    assert!(!editor.can_undo());
}

#[test]
fn an_edge_near_another_elements_edge_snaps_to_it_and_shows_the_line() {
    let mut editor = editor();
    editor.press(at(144, 354), Press::Plain);
    editor.drag(at(144 - 22, 354));
    assert_eq!(bounds(&editor, "button").x, 40);
    assert!(editor.guides().contains(&Guide { is_vertical: true, at: 40 }));
    editor.release();
    assert!(editor.guides().is_empty());
    assert_eq!(bounds(&editor, "button"), PixelRect::new(40, 330, 160, 48));
}

#[test]
fn handles_resize_in_image_pixels_whatever_the_zoom_and_never_below_the_smallest() {
    // Zoomed out to half: a unit on screen is two image pixels, so the handle is easier to reach.
    let mut editor = editor();
    editor.set_unit(2.0);
    editor.select(Some("button"));
    let corner = Sides { right: true, bottom: true, ..Default::default() };
    assert_eq!(editor.handle_at(at(224 + 9, 378 - 9)), Some(Handle::Resize(corner)));
    drag(&mut editor, at(224, 378), 40, 12);
    assert_eq!(bounds(&editor, "button"), PixelRect::new(64, 330, 200, 60));
    drag(&mut editor, at(64, 360), 400, 0);
    assert_eq!(bounds(&editor, "button"), PixelRect::new(264 - SMALLEST, 330, SMALLEST, 60));
    editor.undo();
    editor.undo();
    assert_eq!(bounds(&editor, "button"), BUTTON);
}

#[test]
fn a_word_wider_than_its_box_is_made_smaller_and_never_split() {
    let title = MockupElement { kind: MockupKind::Title, bounds: PixelRect::new(0, 0, 120, 120), ..Default::default() };
    let fit = |text: &str, width: f64, size: f64| art::fit(&title, text, width, size, Align::Left);
    let line = |size: f64| fit("A", 10000.0, size).words.size().h;
    // Shrunk until the word fits, on one line.
    let fitted = fit("Adventure", 160.0, 44.0).words;
    assert!(fitted.size().h < line(44.0));
    assert_eq!(fitted.line_count(), 1);
    assert!(fitted.size().w <= 160.0);
    // Too narrow even at the smallest: one line that runs over the box.
    let over = fit("Adventure", 40.0, 44.0);
    assert_eq!(over.words.line_count(), 1);
    assert!(over.words.size().h < line(44.0) * SMALLEST_SHARE * 1.6);
    assert!(over.width > 40.0);
    // Words that fit wrap between words at the size asked for.
    let lines = fit("Great Wall of China", 120.0, 20.0);
    assert!(lines.words.size().h > line(20.0) * 1.5);
    assert_eq!(lines.width, 120.0);
}

#[test]
fn only_the_users_own_changes_are_counted_each_once() {
    let mut editor = editor();
    // A click without moving changes nothing.
    drag(&mut editor, at(100, 350), 1, 0);
    assert_eq!(editor.counts(), Counts::default());
    drag(&mut editor, at(100, 350), 30, 0);
    assert_eq!(editor.counts().moves, 1);
    // A held arrow key is one move; another element starts another.
    editor.select(Some("button"));
    (0..5).for_each(|_| editor.nudge(1, 0));
    assert_eq!(editor.counts().moves, 2);
    editor.select(Some("title"));
    editor.nudge(0, 1);
    assert_eq!(editor.counts().moves, 3);
    editor.select(Some("button"));
    drag(&mut editor, at(64 + 30 + 5 + 160, 378), 20, 10);
    assert_eq!(editor.counts().resizes, 1);
    for _ in 0..2 {
        editor.retype("title", "Giá");
    }
    for _ in 0..2 {
        editor.set_motion("card", MockupMotion::Pop);
    }
    let all = Counts { moves: 3, resizes: 1, retypes: 1, motions_set: 1, ..Default::default() };
    assert_eq!(editor.counts(), all);
    // Undo, redo and Fuse's own change are not the user's.
    editor.undo();
    editor.redo();
    editor.replace(pricing());
    assert_eq!(editor.counts(), all);
}

#[test]
fn the_background_lets_a_loop_start_and_a_click_on_it_only_puts_the_selection_down() {
    let mut editor = editor();
    editor.select(Some("title"));
    assert!(!draw(&mut editor, Press::Plain, &[at(600, 460), at(602, 461)]));
    assert!(editor.selected().is_none());
    assert!(editor.ring().is_none());
    assert_eq!(bounds(&editor, "bg"), PixelRect::new(0, 0, 800, 500));
}

#[test]
fn a_loop_names_what_is_inside_or_touched_and_never_crops() {
    let mut editor = editor();
    assert!(draw(&mut editor, Press::Plain, &[at(30, 20), at(460, 20), at(460, 120), at(30, 120), at(32, 24)]));
    assert_eq!(editor.focus(), Some(PixelRect::new(30, 20, 430, 100)));
    // Corners inside: the line and the title, the top of the card and of the photo. The page itself holds the loop.
    assert_eq!(editor.focus_ids(), ["line", "title", "card", "photo"]);
    // Drawing a loop changes nothing on the page.
    assert!(!editor.can_undo());
}

#[test]
fn a_tight_loop_names_only_what_it_goes_round_and_can_start_on_an_element() {
    let mut editor = editor();
    // It starts on the card, so it is asked for with the right button or Alt; a plain press there would move the card.
    assert!(draw(&mut editor, Press::Loop, &[at(60, 325), at(230, 325), at(230, 382), at(60, 382)]));
    assert_eq!(editor.focus_ids(), ["button"]);
    assert_eq!(bounds(&editor, "card"), PixelRect::new(40, 110, 340, 300));
    editor.forget_loop();
    assert!(editor.focus_ids().is_empty());
}

#[test]
fn the_circle_of_a_note_closed_or_answered_while_the_next_is_drawn_does_not_come_back() {
    for is_answered in [false, true] {
        let mut editor = editor();
        assert!(draw(&mut editor, Press::Plain, &[at(30, 20), at(460, 20), at(460, 120), at(30, 120), at(32, 24)]));
        editor.press(at(30, 420), Press::Plain);
        editor.drag(at(60, 440));
        editor.forget_loop();
        if is_answered {
            let page = (**editor.state()).clone();
            editor.replace(page);
        }
        editor.drag(at(90, 450));
        assert!(!editor.release());
        assert_eq!((editor.ring(), editor.focus()), (None, None));
    }
}

#[test]
fn words_and_motion_are_changes_that_undo_one_at_a_time() {
    let mut editor = editor();
    let look = |editor: &Editor| editor.find("button").map(|e| (e.text.clone().unwrap(), e.motion)).unwrap();
    editor.retype("button", "Đăng ký");
    editor.set_motion("button", MockupMotion::Pop);
    assert_eq!(look(&editor), ("Đăng ký".into(), MockupMotion::Pop));
    editor.undo();
    assert_eq!(look(&editor), ("Đăng ký".into(), MockupMotion::None));
    editor.undo();
    assert_eq!(look(&editor), ("Mua ngay".into(), MockupMotion::None));
    assert!(!editor.can_undo());
}

#[test]
fn holding_an_arrow_is_one_step() {
    let mut editor = editor();
    editor.select(Some("title"));
    (0..5).for_each(|_| editor.nudge(1, 0));
    assert_eq!(bounds(&editor, "title").x, 45);
    editor.undo();
    assert_eq!(bounds(&editor, "title").x, 40);
    assert!(!editor.can_undo());
}

#[test]
fn fuses_change_is_one_step_and_a_moved_photo_still_shows_itself() {
    let mut editor = editor();
    drag(&mut editor, at(144, 354), 30, 10);
    let mut fuses = (**editor.state()).clone();
    fuses.elements.iter_mut().find(|e| e.id == "photo").unwrap().bounds.x = 300;
    editor.replace(fuses);
    assert_eq!(bounds(&editor, "photo").x, 300);
    assert_eq!(editor.homes()["photo"], PixelRect::new(420, 110, 340, 300));
    editor.undo();
    assert_eq!(bounds(&editor, "button"), PixelRect::new(94, 340, 160, 48));
    assert_eq!(bounds(&editor, "photo").x, 420);
    editor.redo();
    assert_eq!(bounds(&editor, "photo").x, 300);
}

#[test]
fn colours_that_are_not_colours_are_refused_with_the_element_named() {
    let mut broken = pricing();
    broken.elements.iter_mut().find(|e| e.id == "button").unwrap().fill_hex = Some("orange".into());
    let error = art::check(&broken).unwrap_err();
    assert!(error.contains("button") && error.contains("orange"), "{error}");
}
