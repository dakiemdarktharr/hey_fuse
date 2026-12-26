//! Edits under way: the steps, stopping, undoing, comparing, and how a wait ends.

use super::*;
use crate::panels::flip::FlipPicture;

fn crop(width: i32, height: i32) -> Screenshot {
    picture_of(width, height)
}
fn finish(desk: &Desk) {
    desk.front.show_plan_progress(&a_plan(), 0);
    desk.front.show_plan_progress(&a_plan(), 2);
}

#[test]
fn a_wait_that_says_esc_stops_with_esc_from_any_app() {
    let desk = Desk::new("esc");
    let waits: [fn(&Desk); 2] = [|desk| desk.front.begin_reply(), |desk| desk.front.show_progress(Some("Đang tạo ảnh"), None)];
    for wait in waits {
        assert!(!desk.esc_elsewhere());
        wait(&desk);
        desk.says("Esc");
        assert!(!desk.sheet().is_active());
        assert!(desk.esc_elsewhere());
        assert_eq!(desk.log(), ["cancel"]);
        assert!(desk.is_clear() && !desk.stage.is_borrowed(Key::ESCAPE));
    }
}

#[test]
fn esc_goes_back_to_the_users_app_once_the_answer_is_there_or_a_question_is_asked() {
    let desk = Desk::new("esc-back");
    let has_esc = || desk.stage.is_borrowed(Key::ESCAPE);
    desk.front.begin_reply();
    assert!(has_esc());
    let (asked, done) = Asked::new();
    desk.front.confirm_search("q", done);
    assert!(!has_esc());
    desk.press("Close");
    assert!(asked.answer() == SearchPermission::Deny && has_esc());
    desk.front.append_reply("Xong.");
    assert!(!has_esc() && desk.log().is_empty());
    // A plan that starts while a wait has the key is stopped by it.
    desk.front.begin_reply();
    desk.front.show_plan_progress(&a_plan(), 0);
    assert!(desk.esc_elsewhere());
    assert_eq!(desk.log(), ["cancel"]);
    desk.says("Stopped, 0 of 2 done");
    assert!(!has_esc());
}

#[test]
fn a_plan_runs_stops_and_can_be_undone() {
    let desk = Desk::new("plan");
    desk.front.begin_reply();
    desk.front.append_reply("Mình sẽ đổi tiêu đề");
    desk.front.show_plan_progress(&a_plan(), 0);
    // Never by a stray click.
    desk.click_island();
    assert!(desk.shows("StopPlan") && desk.log().is_empty());
    assert!(desk.esc_elsewhere());
    desk.says("Stopped, 0 of 2 done");
    // The step that was under way still finishes.
    desk.front.show_plan_progress(&a_plan(), 1);
    desk.says("Stopped, 1 of 2 done");
    desk.press("Undo");
    assert_eq!(desk.log(), ["cancel", "undo"]);
    // What was said before the plan does not come back after it.
    assert!(desk.is_clear());
    finish(&desk);
    desk.says("2 steps done");
    assert!(!desk.stage.is_borrowed(Key::ESCAPE));
}

#[test]
fn an_error_during_a_plan_offers_undo_and_one_long_after_it_does_not() {
    let desk = Desk::new("plan-error");
    desk.front.show_plan_progress(&a_plan(), 0);
    desk.front.show_plan_progress(&a_plan(), 1);
    desk.front.show_error("PowerPoint đã đóng.");
    assert!(!desk.stage.is_borrowed(Key::ESCAPE));
    desk.press("Undo");
    assert_eq!(desk.log(), ["undo"]);
    desk.front.show_error("Mất mạng.");
    assert!(!desk.shows("Undo"));

    desk.front.show_plan_progress(&a_plan(), 0);
    desk.front.show_plan_progress(&a_plan(), 1);
    desk.press("StopPlan");
    assert!(desk.shows("Undo"));
    desk.press("Close");
    desk.front.show_error("Mất mạng.");
    desk.says("Mất mạng.");
    assert!(!desk.shows("Undo"));
}

#[test]
fn the_done_bubble_offers_a_comparison_whenever_it_arrives() {
    let desk = Desk::new("compare");
    desk.front.show_plan_progress(&a_plan(), 0);
    desk.front.offer_comparison(crop(200, 120), crop(200, 120));
    desk.front.show_plan_progress(&a_plan(), 2);
    assert_eq!(desk.texts()[..3], ["2 steps done", "Compare", "Undo"]);
    // A new plan forgets it.
    finish(&desk);
    assert!(!desk.shows("Compare"));
    // A wide crop is made smaller to fit, the same for both.
    desk.front.offer_comparison(crop(1200, 400), crop(1200, 400));
    desk.press("Compare");
    desk.says("Hold the picture to see it before");
    let picture = desk.all().iter().find_map(FlipPicture::of).unwrap();
    let size = picture.size();
    assert!(size.w < 450.0 && (size.w / size.h - 3.0).abs() < 0.05, "{size:?}");
    let host = desk.sheet().host().clone();
    host.pointer_moved(middle(&picture.el), NONE);
    host.pointer_down(middle(&picture.el), Button::Left, 1, NONE);
    assert!(picture.is_showing_before());
    host.pointer_up(middle(&picture.el), Button::Left, NONE);
    assert!(!picture.is_showing_before());
    picture.el.focus();
    host.key_down(Key::SPACE, NONE, false);
    assert!(picture.is_showing_before());
    host.key_up(Key::SPACE, NONE);
    assert!(!picture.is_showing_before());
    desk.press("Undo");
    assert_eq!(desk.log(), ["undo"]);
    assert!(desk.is_clear());

    // One that cannot be read says so and still undoes.
    finish(&desk);
    desk.front.offer_comparison(Screenshot { png: vec![1, 2, 3].into(), ..crop(200, 120) }, crop(200, 120));
    desk.press("Compare");
    desk.says("before and after pictures could not b");
    assert!(desk.all().iter().find_map(FlipPicture::of).is_none());
    desk.press("Undo");
    // Once the undo is spent, so is the comparison.
    desk.front.offer_comparison(crop(200, 120), crop(200, 120));
    desk.front.set_undo_available(false);
    finish(&desk);
    assert!(!desk.shows("Compare"));
}

// ---- How a wait ends

#[test]
fn a_plan_shows_its_steps_on_the_cord_and_the_last_sets_it_off() {
    let desk = Desk::new("cord");
    desk.stage.motion.set(true);
    let cord = || desk.panel().unwrap().cord.clone();
    desk.front.show_plan_progress(&a_plan(), 0);
    let first = cord().unwrap();
    assert!(first.is_measured());
    desk.front.show_plan_progress(&a_plan(), 1);
    let second = cord().unwrap();
    assert!(!Rc::ptr_eq(&first, &second) && second.burnt() >= 0.5);
    desk.front.show_plan_progress(&a_plan(), 2);
    assert!(cord().is_none());
    assert_eq!(desk.front.host.ending(), Some(CordEnd::Pop));
}

#[test]
fn an_answer_sets_the_cord_off_and_a_failure_puts_the_spark_out() {
    let desk = Desk::new("ending");
    desk.stage.motion.set(true);
    let ending = || desk.front.host.ending();
    desk.front.begin_reply();
    desk.settle();
    assert_eq!(ending(), None);
    desk.front.append_reply("Câu trả lời.");
    // The answer is in place at once; the pop only plays over it, and goes by itself.
    desk.says("Câu trả lời.");
    assert_eq!(ending(), Some(CordEnd::Pop));
    desk.front.append_reply(" Thêm.");
    assert_eq!(ending(), Some(CordEnd::Pop));
    desk.wait(3.0);
    assert_eq!(ending(), None);

    desk.front.begin_reply();
    desk.front.show_review(a_review(), region());
    desk.settle();
    assert_eq!(ending(), Some(CordEnd::Pop));
    desk.press("Close");

    desk.front.show_progress(Some("Đang tải giọng nói"), None);
    desk.wait(7.0);
    // A new line for the same download keeps the spark where it was.
    let burnt = desk.panel().unwrap().cord.as_ref().unwrap().burnt();
    desk.front.show_progress(Some("Đang tải giọng nói, 40%"), None);
    let next = desk.panel().unwrap().cord.as_ref().unwrap().burnt();
    assert!(burnt > 0.2 && (next - burnt).abs() < 1e-6, "{burnt} {next}");
    desk.front.show_error("Không tải được.");
    desk.says("Không tải được.");
    assert_eq!(ending(), Some(CordEnd::Fizzle));
    desk.press("Close");
    // Stopping the wait just puts it away.
    desk.front.show_progress(Some("Đang tải giọng nói"), None);
    desk.press("Stop");
    assert!(desk.is_clear() && ending().is_none());
}

#[test]
fn without_animations_the_cord_stands_still_and_the_result_comes_straight() {
    let desk = Desk::new("still");
    desk.front.begin_reply();
    let cord = desk.panel().unwrap().cord.clone().unwrap();
    let burnt = cord.burnt();
    desk.wait(300.0);
    assert!(cord.burnt() == burnt && (0.1..=0.9).contains(&burnt));
    desk.front.append_reply("Câu trả lời.");
    desk.says("Câu trả lời.");
    assert_eq!(desk.front.host.ending(), None);
}

// ---- What fits

#[test]
fn long_text_wraps_and_scrolls_inside_the_paper() {
    let sentence = format!("{}{}", "Căn thẳng toàn bộ các dòng chữ ở chân trang theo mép trái. ".repeat(6), "w".repeat(200));
    let desk = Desk::on("long", Desktop::new(&[screen(1366, 768, 1.5, 0, 0)]), false);
    let plan = EditPlan { steps: vec![EditStep { description: sentence.clone(), ..a_plan().steps[0].clone() }; 12], ..a_plan() };
    let long = flaw(&sentence, FlawSeverity::Major, (1, 1, 5, 5), &sentence);
    let work = desk.stage.monitors()[0].work;
    let shows: [&dyn Fn(); 5] = [
        &|| _ = desk.front.confirm_plan(&plan, Box::new(drop)),
        &|| desk.front.show_error(&sentence),
        &|| desk.front.show_review(DesignReview { flaws: vec![long.clone(); 12], ..a_review() }, region()),
        &|| desk.front.show_progress(Some(&sentence), None),
        &|| _ = desk.front.confirm_search(&sentence.repeat(10), Box::new(drop)),
    ];
    for (i, show) in shows.iter().enumerate() {
        show();
        let panel = place(&desk.panel().unwrap().el);
        assert!(panel.h <= work.height as f64, "{i}: {panel:?}");
        for button in desk.all().iter().filter(|el| PaperButton::of(el).is_some()) {
            let at = place(button);
            assert!(at.x >= panel.x - 2.0 && at.x + at.w <= panel.x + panel.w + 2.0, "{i} {}: {at:?} in {panel:?}", button.get_id());
        }
        desk.front.show_progress(None, None);
    }
}

/// A click goes through whatever is not drawn, so a hole in a panel would be a dead spot over the island behind it.
#[test]
fn a_panel_on_the_island_has_no_hole_a_click_falls_through() {
    let desk = Desk::new("holes");
    let png = photo(320, 200);
    let shows: [(&str, &dyn Fn()); 10] = [
        ("review", &|| desk.front.show_review(a_review(), region())),
        ("reply", &|| {
            desk.front.begin_reply();
            desk.front.append_reply("Tăng cỡ tiêu đề.");
        }),
        ("wait", &|| desk.front.begin_reply()),
        ("plan", &|| _ = desk.front.confirm_plan(&a_plan(), Box::new(drop))),
        ("running plan", &|| desk.front.show_plan_progress(&a_plan(), 1)),
        ("search", &|| _ = desk.front.confirm_search("poster hội sách", Box::new(drop))),
        ("picture", &|| _ = desk.front.show_image(&GeneratedImage { png: png.clone().into(), cost_usd: None }, Box::new(drop))),
        ("error", &|| desk.front.show_error("Không đọc được ảnh.")),
        ("diagnostics", &|| desk.front.show_diagnostics(&checks())),
        ("box", &|| _ = desk.front.ask_for_text(Box::new(drop))),
    ];
    for (name, show) in shows {
        show();
        let (sheet, panel) = (desk.sheet(), place(&desk.panel().unwrap().el));
        let drawn = sheet.host().snapshot().unwrap().to_image();
        // Clear of the round corners.
        let inside = rect(panel.x + 24.0, panel.y + 4.0, panel.w - 48.0, panel.h - 8.0);
        for y in (inside.y as u32..inside.bottom() as u32).step_by(3) {
            for x in (inside.x as u32..inside.right() as u32).step_by(3) {
                assert!(drawn.pixels()[((y * drawn.width() + x) * 4 + 3) as usize] > 0, "{name} at {x},{y}");
            }
        }
    }
}

#[test]
fn no_control_is_without_an_id_or_has_one_twice() {
    let desk = Desk::new("ids");
    desk.front.set_commands(crate::panels::commands::tests::some());
    let look = |what: &str| {
        let all: Vec<_> = desk
            .all()
            .into_iter()
            .filter(|el| matches!(el.get_role(), Role::Button | Role::CheckBox | Role::TextInput | Role::Tab))
            .collect();
        let path = |el: &El| el.ancestors().map(|el| el.get_id().to_string()).filter(|id| !id.is_empty()).collect::<Vec<_>>().join("<");
        assert!(!all.is_empty() && all.iter().all(|el| !el.get_id().is_empty()), "{what}");
        let ids: Vec<_> = all.iter().map(path).collect();
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len(), "{what}: {ids:?}");
    };
    desk.asks_text();
    look("empty box");
    desk.write("hoan");
    look("box");
    desk.front.show_diagnostics(&checks());
    desk.esc();
    look("diagnostics");
    desk.front.begin_reply();
    look("wait");
    desk.front.append_reply("Một câu.");
    look("reply");
    desk.front.confirm_plan(&a_plan(), Box::new(drop));
    look("plan");
    desk.front.confirm_search("q", Box::new(drop));
    look("search");
    desk.front.show_image(&GeneratedImage { png: photo(320, 200).into(), cost_usd: None }, Box::new(drop));
    look("image");
    desk.press("Close");
    desk.front.show_review(DesignReview { flaws: three().flaws, ..a_review() }, region());
    for tab in ["TabFlaws", "TabColors", "TabLayouts"] {
        desk.press(tab);
        look(tab);
    }
}
