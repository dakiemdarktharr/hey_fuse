//! A review: what it marks, how the rest of it joins, and what the user does with it.

use super::*;
use crate::panels::eyes::EyesButton;
use crate::panels::flaw::FlawRow;
use crate::panels::palette::LayoutCard;

fn arrive(desk: &Desk, review: DesignReview) {
    desk.front.show_review(review, region());
    desk.settle();
}
fn rows(desk: &Desk) -> Vec<FlawRow> {
    desk.all().iter().filter_map(FlawRow::of).collect()
}
fn tabs(desk: &Desk) -> Vec<String> {
    desk.actions().into_iter().filter(|id| id.starts_with("Tab")).collect()
}
fn cards(desk: &Desk) -> Vec<LayoutCard> {
    desk.all().iter().filter_map(LayoutCard::of).collect()
}

#[test]
fn the_review_marks_flaws_and_reports_choices() {
    let desk = Desk::new("review");
    arrive(&desk, a_review());
    desk.front.append_reply("Còn chữ tới sau.");
    assert_eq!(desk.front.layer.marks()[0].target, PixelRect::new(70, 280, 140, 24));
    let area = region().screen_bounds;
    assert!(!overlap(desk.front.host.placed(), area) && !overlap(desk.front.layer.tia_body(), area));
    desk.press("TabLayouts");
    assert!(desk.marks().is_empty());
    assert_eq!(cards(&desk).iter().map(LayoutCard::has_preview).collect::<Vec<_>>(), [true, true, false]);
    desk.press("TabColors");
    desk.find("Palette1").find("Color2").unwrap().press();
    assert_eq!(*desk.copied.borrow(), ["#373D36"]);
    desk.says("Copied");
    desk.press("TabFlaws");
    assert_eq!(desk.marks(), ["1", "2"]);
    desk.press("Fix");
    assert_eq!(desk.log(), ["fix 2"]);
    assert!(desk.marks().is_empty());
    // The words that came meanwhile were kept behind the review.
    desk.says("Còn chữ tới sau.");
}

#[test]
fn a_busy_clipboard_is_reported_on_the_color() {
    let desk = Desk::new("busy");
    desk.clipboard_is_busy.set(true);
    arrive(&desk, DesignReview { palettes: a_review().palettes, ..Default::default() });
    let swatch = desk.find("Color3");
    swatch.press();
    assert_eq!(PaperButton::of(&swatch).unwrap().text(), "Not copied");
}

#[test]
fn putting_a_review_away_stops_the_work_behind_it_but_acting_on_it_does_not() {
    type Way = (fn(&Desk), &'static str);
    let ways: [Way; 3] = [(|desk| desk.press("Close"), "cancel"), (Desk::esc, "cancel"), (|desk| desk.press("Fix"), "fix 3")];
    for (put_away, told) in ways {
        let desk = Desk::new("away");
        desk.front.begin_reply();
        arrive(&desk, three());
        assert!(desk.log().is_empty());
        put_away(&desk);
        assert!(desk.is_clear());
        assert_eq!(desk.log(), [told]);
        // What still arrives for it stays away.
        arrive(&desk, a_review());
        assert!(desk.is_clear() && desk.marks().is_empty());
        // The next reply has its own review.
        desk.front.begin_reply();
        arrive(&desk, a_review());
        assert_eq!(desk.marks().len(), 2);
    }
    let desk = Desk::new("stopped");
    desk.front.begin_reply();
    desk.press("Stop");
    arrive(&desk, early());
    assert!(desk.is_clear());
}

#[test]
fn pointing_at_a_flaw_marks_only_its_box_and_says_why() {
    let desk = Desk::new("pointing");
    arrive(&desk, three());
    assert_eq!(desk.marks(), ["1", "2", "3"]);
    desk.says_not("Người xem");
    let host = desk.sheet().host().clone();
    host.pointer_moved(place(&rows(&desk)[0].el).origin() + pt(60.0, 8.0), NONE);
    assert_eq!(desk.marks(), ["1"]);
    desk.says("Người xem không đọc được thông điệp chính.");
    host.pointer_left();
    assert_eq!(desk.marks(), ["1", "2", "3"]);
    desk.says_not("Người xem");
}

#[test]
fn fix_sends_only_the_flaws_left_ticked() {
    let desk = Desk::new("ticked");
    arrive(&desk, three());
    desk.press("Flaw2Include");
    assert_eq!(desk.marks(), ["1", "3"]);
    desk.says("Fix 2 issues");
    desk.press("Flaw1Include");
    desk.says("Fix this issue");
    desk.press("Flaw3Include");
    assert!(!desk.shows("Fix") && desk.marks().is_empty());
    desk.press("Flaw3Include");
    desk.press("Flaw1Include");
    desk.press("Fix");
    let events = std::mem::take(&mut *desk.events.lock().unwrap());
    let [OverlayEvent::FixRequested(sent)] = events.as_slice() else { panic!("{events:?}") };
    assert_eq!(*sent, [three().flaws[0].clone(), three().flaws[2].clone()]);
    assert!(desk.marks().is_empty());
}

#[test]
fn the_rest_of_a_review_joins_the_open_panel_and_moves_nothing() {
    let desk = Desk::new("joins");
    desk.front.begin_reply();
    desk.front.append_reply("Câu mở đầu.");
    arrive(&desk, early());
    assert_eq!(tabs(&desk), ["TabFlaws"]);
    let look = || {
        let sheet = desk.sheet();
        let places: Vec<_> = rows(&desk).iter().map(|row| place(&row.el)).chain([place(&desk.find("Fix"))]).collect();
        (sheet.bounds(), sheet.shown.get(), desk.front.layer.tia_body(), desk.marks(), places)
    };
    let (panel, before) = (desk.panel().unwrap(), look());
    desk.front.append_reply("Chữ giữa hai lần.");
    arrive(&desk, a_review());
    assert!(Rc::ptr_eq(&panel, &desk.panel().unwrap()));
    assert_eq!(look(), before);
    assert_eq!(tabs(&desk), ["TabFlaws", "TabColors", "TabLayouts"]);
    // The new tabs work, and what arrived behind the review is there when it is closed.
    desk.press("TabColors");
    desk.press("Close");
    desk.says("Chữ giữa hai lần.");
}

#[test]
fn the_fix_button_means_the_list_on_the_paper() {
    let desk = Desk::new("list");
    desk.front.begin_reply();
    arrive(&desk, early());
    let fix = PaperButton::of(&desk.find("Fix")).unwrap();
    let new = |title: &str| flaw(title, FlawSeverity::Major, (10, 10, 50, 50), "");
    let last = vec![early().flaws.remove(0), new("Lề quá hẹp"), new("Ảnh mờ")];
    arrive(&desk, DesignReview { flaws: last, ..a_review() });
    desk.says("Lề quá hẹp");
    desk.says_not("Hai dòng chân trang");
    assert_eq!((desk.marks().len(), fix.text().as_str(), &*fix.el.get_name()), (3, "Fix 3 issues", "Fix 3 issues"));
    // A press meant for the two flaws that were there a moment ago approves nothing.
    desk.press("Fix");
    assert!(desk.log().is_empty() && fix.is_paused());
    desk.wait(3.0);
    desk.press("Fix");
    assert_eq!(desk.log(), ["fix 3"]);

    // The usual case: the same flaws again, so there is nothing new to read and no pause.
    desk.front.begin_reply();
    arrive(&desk, early());
    arrive(&desk, a_review());
    desk.press("Fix");
    assert_eq!(desk.log(), ["fix 2"]);
    desk.front.begin_reply();
    arrive(&desk, early());
    arrive(&desk, DesignReview { flaws: vec![], ..a_review() });
    desk.says("No issues found.");
    assert!(desk.marks().is_empty() && !desk.shows("Fix"));
}

#[test]
fn a_press_and_the_keyboard_survive_every_arriving_part() {
    let part = |colors: usize, ideas: usize| {
        let whole = a_review();
        let palettes = ["#370D36", "#371D36"][..colors].iter().map(|hex| palette("Bảng", &[hex])).collect();
        DesignReview { palettes, ideas: whole.ideas[..ideas].to_vec(), ..whole }
    };
    for (tab, id, told) in [("TabFlaws", "Fix", "fix 2"), ("TabLayouts", "UseLayout", "idea Hai cột")] {
        let desk = Desk::new("survives");
        desk.front.begin_reply();
        arrive(&desk, part(1, 1));
        desk.press(tab);
        let host = desk.sheet().host().clone();
        host.set_active(true);
        let button = desk.find(id);
        button.focus();
        host.key_down(Key::SPACE, NONE, false);
        let at = place(&button);
        for next in [part(2, 1), part(2, 2), part(2, 3)] {
            arrive(&desk, next);
            assert!(button.is_pressed() && button.is_focused() && button.is_shown());
            assert_eq!(place(&button), at);
        }
        host.key_up(Key::SPACE, NONE);
        desk.settle();
        assert_eq!(desk.log(), [told]);
    }
}

#[test]
fn a_chosen_layout_is_the_one_reported_however_much_arrives() {
    let desk = Desk::new("chosen");
    desk.front.begin_reply();
    arrive(&desk, DesignReview { flaws: vec![], ideas: a_review().ideas[..2].to_vec(), ..Default::default() });
    desk.press("Layout2");
    desk.says("Tiêu đề là điểm nhìn đầu tiên.");
    arrive(&desk, DesignReview { flaws: vec![], ..a_review() });
    assert_eq!(cards(&desk).iter().map(LayoutCard::is_chosen).collect::<Vec<_>>(), [false, true, false]);
    desk.press("UseLayout");
    assert_eq!(desk.log(), ["idea Canh giữa"]);
}

#[test]
fn flaws_stay_usable_when_the_rest_fails() {
    let desk = Desk::new("fails");
    desk.front.begin_reply();
    arrive(&desk, early());
    desk.front.show_error("Claude ngắt giữa chừng. Hãy hỏi lại.");
    desk.says("Claude ngắt giữa chừng. Hãy hỏi lại.");
    assert_eq!((rows(&desk).len(), desk.marks().len()), (2, 2));
    desk.press("Fix");
    assert_eq!(desk.log(), ["fix 2"]);
    // With the review put away, the error has its own panel.
    desk.front.show_error("Hỏng.");
    desk.says("Hỏng.");
}

#[test]
fn fresh_eyes_lay_the_area_over_itself_and_hide_the_boxes_meanwhile() {
    let desk = Desk::new("eyes");
    desk.front.show_review(a_review(), picture_of(400, 300));
    for view in ["Grayscale", "Blurred", "Thumbnail", "Mirrored"] {
        desk.press("FreshEyes");
        assert_eq!(&*desk.find("FreshEyes").get_status(), view);
        assert!(desk.marks().is_empty() && !desk.is_blank());
    }
    desk.press("FreshEyes");
    assert_eq!(desk.marks().len(), 2);
    // Gone with the panel.
    desk.press("FreshEyes");
    desk.press("Close");
    assert!(desk.is_blank());

    // An area that cannot be read says so and stays as it is.
    desk.front.begin_reply();
    arrive(&desk, a_review());
    desk.press("FreshEyes");
    desk.says("could not");
    assert_eq!((EyesButton { el: desk.find("FreshEyes") }.view(), desk.marks().len()), (FreshView::Normal, 2));
}

#[test]
fn a_rebuild_is_offered_beside_fix_only_when_fuse_can_rebuild() {
    let desk = Desk::new("rebuild");
    arrive(&desk, a_review());
    assert!(desk.shows("Fix") && !desk.shows("Rebuild"));
    desk.front.begin_reply();
    desk.front.set_commands(vec![CommandEntry { id: "rebuild".into(), label: "Rebuild".into(), words: vec![], empty_box_rank: 0 }]);
    arrive(&desk, a_review());
    desk.press("Rebuild");
    assert_eq!(desk.log(), ["command rebuild"]);
    assert!(desk.is_clear());
}

#[test]
fn the_review_is_the_island_with_its_tabs_beside_tia_and_its_top_stays() {
    let desk = Desk::new("wide");
    desk.front.begin_reply();
    arrive(&desk, a_review());
    let (panel, island) = (desk.panel().unwrap(), desk.front.layer.tia_body());
    assert_eq!(panel.el.size().w, 450.0);
    assert_eq!(desk.island().shape().w, 450.0);
    let beside = place(&desk.find("TabFlaws")).x - place(&panel.el).x;
    assert!((50.0..=60.0).contains(&beside), "{beside}");
    assert!(panel.slips().len() >= 4);
    for tab in ["TabColors", "TabLayouts", "TabFlaws"] {
        let placed = desk.front.host.placed();
        assert!(placed.y == island.y && (placed.center().x - island.center().x).abs() <= 1);
        let top = place(&panel.el).y;
        desk.press(tab);
        assert!((place(&panel.el).y - top).abs() < 0.1);
    }
}

// ---- Objections

fn object(desk: &Desk, text: &str) {
    let field = desk.find("ObjectionInput");
    field.widget::<Input>().unwrap().set_text(&field, text);
    desk.press("ObjectionSend");
}
fn is_waiting(desk: &Desk) -> bool {
    desk.texts().iter().any(|text| text.starts_with("Analyzing"))
}

#[test]
fn an_objection_that_fails_or_is_cancelled_stops_saying_it_is_being_analyzed() {
    let desk = Desk::new("objection");
    desk.front.begin_reply();
    arrive(&desk, three());
    let send = |text| {
        object(&desk, text);
        desk.front.set_mood(MascotMood::Thinking);
        assert!(is_waiting(&desk));
    };
    // The network is gone: the review says so, and nothing waits.
    send("Lỗi 2 là cố ý");
    desk.front.show_error("Mất mạng.");
    desk.front.set_mood(MascotMood::Confused);
    assert!(!is_waiting(&desk));
    desk.says("Mất mạng.");
    // A second message cancels the first: the line goes as the first ends and is back for the second.
    send("Một");
    object(&desk, "Hai");
    desk.front.set_mood(MascotMood::Idle);
    desk.front.set_mood(MascotMood::Thinking);
    assert_eq!(desk.texts().iter().filter(|text| text.starts_with("Analyzing")).count(), 1);
    // Another job cancels it with no word: Fuse comes to rest, and so does the box.
    desk.front.set_mood(MascotMood::Idle);
    assert!(!is_waiting(&desk));
    // Once answered, later work does not bring the line back.
    send("Ba");
    desk.front.show_objection_reply(&ObjectionReply { text: "Được, giữ lỗi 2.".into(), kept: vec![2], confirm: None });
    desk.front.set_mood(MascotMood::Idle);
    desk.front.set_mood(MascotMood::Thinking);
    assert!(!is_waiting(&desk));
}

#[test]
fn an_objection_is_sent_answered_and_forgotten_with_its_review() {
    let desk = Desk::new("answered");
    desk.front.begin_reply();
    arrive(&desk, three());
    desk.sounds();
    object(&desk, "  Lỗi 2 là cố ý  ");
    assert_eq!(desk.log(), ["objection Lỗi 2 là cố ý"]);
    assert_eq!(desk.sounds(), [SoundId::ChatSend]);
    let kept = ObjectionReply { text: "Được, giữ lỗi 2.".into(), kept: vec![2], confirm: None };
    desk.front.show_objection_reply(&kept);
    assert_eq!(desk.sounds(), [SoundId::ChatReply]);
    // A kept flaw is not marked on the screen as one to fix.
    assert_eq!(desk.marks(), ["1", "3"]);
    desk.press("Close");
    desk.log();
    // An answer with no review open has nowhere to go: noted, not shown.
    desk.front.show_objection_reply(&kept);
    assert!(desk.is_clear() && desk.notes()[0].contains("no review open"));
    desk.front.begin_reply();
    arrive(&desk, three());
    desk.says_not("Lỗi 2 là cố ý");
    assert!(rows(&desk).iter().all(|row| !row.is_kept()));
}
