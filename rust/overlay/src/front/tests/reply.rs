//! Answers, guides, the menu and what else hangs on the island.

use super::*;

#[test]
fn a_loop_left_open_fades_with_a_hint_instead_of_vanishing() {
    let desk = Desk::new("missed");
    desk.front.show_missed_loop();
    assert!(desk.is_blank());
    let wave = |i: i32| PixelPoint::new(600 + i * 8, 500 + (60.0 * (i as f64 / 8.0).sin()) as i32);
    desk.front.layer.add_trail(&(0..40).map(wave).collect::<Vec<_>>());
    desk.front.show_missed_loop();
    // The next stroke starts clean, while the missed one is still fading.
    desk.front.layer.add_trail(&[PixelPoint::new(300, 300)]);
    let canvas = desk.front.layer.canvases().remove(0);
    assert_eq!(canvas.missed(), 1);
    desk.front.layer.clear_trail();
    desk.wait(10.0);
    assert!(canvas.missed() == 0 && canvas.is_empty() && desk.stage.visible(Layer::Canvas).is_none());
}

#[test]
fn panels_still_open_beside_tia_when_windows_hides_the_cursor() {
    let desk = Desk::new("cursor");
    // The lock screen or a UAC prompt, before Tia was ever placed.
    desk.stage.cursor.set(None);
    desk.front.set_mood(MascotMood::Listening);
    desk.front.set_cursor_glow(true);
    desk.front.show_error("Hỏng.");
    assert!(desk.panel().is_some() && desk.stage.visible(Layer::Glow).is_none());
    let tia = desk.front.layer.tia_body();
    assert!(desk.stage.monitors()[0].bounds.contains(tia.center()));
    // On the island, hanging from the same edge.
    assert_eq!(desk.front.host.placed().y, tia.y);
    desk.front.begin_reply();
    desk.front.append_reply("Một câu.");
    let (_asked, done) = Asked::new();
    desk.front.confirm_search("q", done);
    desk.settle();
    assert_eq!(desk.front.layer.tia_body(), tia);
    assert_eq!(desk.notes().len(), 1);

    // Back on the user's desktop the glow follows the cursor again.
    desk.stage.cursor.set(Some(PixelPoint::new(400, 400)));
    desk.front.set_cursor_glow(false);
    desk.front.set_cursor_glow(true);
    desk.settle();
    assert_eq!(desk.stage.visible(Layer::Glow).unwrap().bounds().center(), PixelPoint::new(400, 400));
}

#[test]
fn a_growing_reply_never_moves_its_window_or_leaves_the_screen() {
    let desk = Desk::new("growing");
    desk.front.begin_reply();
    desk.front.append_reply("Một");
    let sheet = desk.sheet();
    let bounds = sheet.bounds();
    for _ in 0..60 {
        desk.front.append_reply(" chữ tới từng đoạn nhỏ và dài dần ra");
        assert_eq!(desk.sheet().bounds(), bounds);
    }
    let high = desk.panel().unwrap().el.size().h;
    assert!(high > 300.0 && high <= bounds.height as f64, "{high}");
}

#[test]
fn closing_a_reply_cancels_and_drops_the_words_still_coming() {
    let desk = Desk::new("closing");
    desk.front.begin_reply();
    assert!(desk.panel().unwrap().cord.is_some());
    desk.press("Stop");
    desk.front.append_reply("muộn");
    assert!(desk.is_clear());
    assert_eq!(desk.log(), ["cancel"]);
    desk.front.begin_reply();
    desk.front.append_reply("mới");
    desk.says("mới");
}

#[test]
fn a_wait_whose_job_ended_without_a_word_goes_away_and_an_answer_stays() {
    for end in [MascotMood::Idle, MascotMood::Confused] {
        let desk = Desk::new("ended");
        desk.front.begin_reply();
        desk.front.set_mood(MascotMood::Thinking);
        assert!(desk.panel().is_some());
        desk.front.set_mood(end);
        assert!(desk.is_clear());
        desk.front.begin_reply();
        desk.front.append_reply("Bấm nút Fill");
        desk.front.set_mood(end);
        desk.says("Bấm nút Fill");
    }
}

#[test]
fn an_answer_can_start_a_new_conversation_and_points_at_nothing() {
    let desk = Desk::new("new");
    desk.front.begin_reply();
    desk.front.append_reply("Màu cam hợp với thương hiệu.");
    assert!(!desk.shows("GuideStep") && !desk.shows("NextStep"));
    desk.press("NewConversation");
    assert!(desk.is_clear());
    assert_eq!(desk.log(), ["cancel", "new"]);
}

// ---- Marks and guides

fn show_marks(desk: &Desk) {
    let mark = |(x, y, w, h), text: &str| ScreenMark {
        kind: MarkKind::Box,
        bounds: PixelRect::new(x, y, w, h),
        text: Some(text.into()),
        color_hex: None,
    };
    desk.front.begin_reply();
    desk.front.append_reply("Sửa hai chỗ này.");
    desk.front.show_marks(&region(), vec![mark((20, 200, 160, 40), "BOOK NOW!"), mark((20, 150, 300, 40), "Thanh liên hệ")]);
}

#[test]
fn marks_go_with_their_answer_and_when_fuse_is_called_again() {
    let desk = Desk::new("marks");
    for close in [|desk: &Desk| desk.press("Close"), Desk::esc] {
        show_marks(&desk);
        assert_eq!(desk.marks(), ["BOOK NOW!", "Thanh liên hệ"]);
        close(&desk);
        assert!(desk.is_clear() && desk.marks().is_empty() && desk.is_blank());
    }
    show_marks(&desk);
    desk.front.set_cursor_glow(true);
    assert!(desk.marks().is_empty());
}

#[test]
fn a_mark_with_a_bad_color_is_drawn_in_the_usual_one_and_noted() {
    let desk = Desk::new("color");
    let mark = |hex: &str| ScreenMark { kind: MarkKind::Box, bounds: PixelRect::new(1, 1, 5, 5), text: None, color_hex: Some(hex.into()) };
    desk.front.show_marks(&region(), vec![mark("red"), mark("#FF5C00")]);
    let colors: Vec<_> = desk.front.layer.marks().iter().map(|mark| mark.color).collect();
    assert_eq!(colors, [None, Some(Color::rgb(0xFF, 0x5C, 0))]);
    assert!(desk.notes()[0].contains("red"));
}

#[test]
fn the_wait_goes_beside_the_area_just_circled_not_over_it() {
    let desk = Desk::new("circled");
    let area = PixelRect::new(700, 400, 420, 320);
    desk.front.set_cursor_glow(true);
    let point = |i: i32| {
        let a = i as f64 / 64.0 * std::f64::consts::TAU;
        PixelPoint::new(area.center().x + (210.0 * a.cos()) as i32, area.center().y + (160.0 * a.sin()) as i32)
    };
    desk.front.layer.add_trail(&(0..=64).map(point).collect::<Vec<_>>());
    desk.front.layer.clear_trail();
    desk.front.set_cursor_glow(false);
    assert!(desk.front.layer.last_loop().is_some());
    desk.front.begin_reply();
    desk.says(get("Thinking"));
    assert!(!overlap(desk.front.host.placed(), area) && !overlap(desk.front.layer.tia_body(), area));
    // The loop is used once.
    assert!(desk.front.layer.last_loop().is_none());
}

fn step(desk: &Desk, line: &str, target: PixelRect) {
    desk.front.begin_reply();
    desk.front.append_reply(line);
    let (asked, done) = Asked::new();
    desk.front.point_at(target, done);
    desk.wait(5.0);
    asked.answer();
}
fn step_number(desk: &Desk) -> &'static str {
    // The number is painted, so its name is what can be read.
    let name = desk.find("GuideStep").get_name();
    if name.contains('1') {
        "1"
    } else if name.contains('2') {
        "2"
    } else {
        "?"
    }
}

#[test]
fn a_guide_step_is_one_line_its_number_and_next_with_the_target_painted() {
    let desk = Desk::new("guide");
    let (text, color) = (PixelRect::new(400, 80, 36, 36), PixelRect::new(900, 80, 36, 36));
    desk.front.set_mood(MascotMood::Talking);
    step(&desk, "Bấm công cụ Text", text);
    assert_eq!(step_number(&desk), "1");
    desk.says("Bấm công cụ Text");
    assert_eq!(desk.actions(), ["NextStep"]);
    let canvas = desk.front.layer.canvases().into_iter().find(|canvas| !canvas.is_empty()).unwrap();
    let brush = canvas.brush_state();
    let stroke = brush.stroke.unwrap();
    assert!(brush.painted == 1.0 && stroke.x < text.x && stroke.right() > text.right() && canvas.labels().is_empty());
    assert!(!overlap(desk.front.host.placed(), text));

    desk.press("NextStep");
    assert_eq!(desk.log(), ["next"]);
    step(&desk, "Chọn ô màu nâu", color);
    assert_eq!(step_number(&desk), "2");
    let stroke = canvas.brush_state().stroke.unwrap();
    assert!(overlap(stroke, color) && !overlap(stroke, text));

    // Closing the guide takes the stroke away; a new question starts again from one.
    desk.press("Close");
    assert!(!desk.front.layer.is_pointing() && desk.is_blank());
    step(&desk, "Bấm công cụ Text", text);
    assert_eq!(step_number(&desk), "1");
    desk.front.begin_reply();
    assert!(!desk.front.layer.is_pointing());
}

#[test]
fn next_is_offered_only_once_the_target_is_painted() {
    let desk = Desk::new("next");
    desk.front.begin_reply();
    desk.front.append_reply("Bấm Align.");
    assert!(!desk.shows("NextStep"));
    let (asked, done) = Asked::new();
    desk.stage.motion.set(true);
    desk.front.point_at(PixelRect::new(700, 500, 90, 30), done);
    desk.settle();
    assert!(asked.is_open() && !desk.shows("NextStep"));
    desk.wait(5.0);
    assert!(!asked.is_open() && desk.shows("NextStep"));
}

// ---- The menu

#[test]
fn a_click_on_the_island_opens_the_menu_and_a_click_elsewhere_puts_it_away() {
    let desk = Desk::new("menu");
    desk.front.set_mood(MascotMood::Listening);
    assert_eq!(desk.front.layer.mood(), MascotMood::Listening);
    desk.front.set_mood(MascotMood::Idle);
    assert!(desk.stage.visible(Layer::Tia).is_some() && desk.island().state() == IslandState::Idle);
    desk.click_island();
    assert!(desk.island().state() == IslandState::Menu && desk.is_clear());
    // Esc stays with the user's app, and so do 1, 2 and 3: the caps do not show them.
    assert!(!desk.stage.is_borrowed(Key::ESCAPE) && !desk.stage.is_borrowed(Key::char('1')));
    assert!(desk.island().keys().all(|cap| !cap.shows_key()));
    desk.stage.click_elsewhere();
    assert_eq!(desk.island().state(), IslandState::Idle);
    assert!(desk.log().is_empty());

    // The error lies on the island; a click on it puts it away.
    desk.front.show_error("Hỏng.");
    assert_eq!(desk.panel().map(|_| desk.island().state()), Some(IslandState::Panel));
    desk.click_panel();
    assert!(desk.is_clear() && desk.island().state() == IslandState::Idle);

    // Under a panel the island is that panel's shape.
    desk.front.begin_reply();
    let size = desk.panel().unwrap().el.size();
    assert_eq!(desk.island().state(), IslandState::Panel);
    let shape = desk.island().shape();
    assert!((shape.w - size.w).abs() < 0.01 && (shape.h - size.h).abs() < 0.01, "{shape:?} {size:?}");
}

#[test]
fn the_menu_keys_and_keycaps_each_say_what_was_chosen() {
    let desk = Desk::new("keys");
    let one = Key::char('1');
    for (digit, choice) in [('1', "menu Adjust"), ('2', "menu Ask"), ('3', "menu Terms")] {
        desk.front.set_cursor_glow(true);
        assert_eq!(desk.island().state(), IslandState::Menu);
        assert!(desk.island().keys().all(|cap| cap.shows_key()));
        assert!(desk.stage.press(Key::char(digit)));
        assert_eq!(desk.log(), [choice]);
        desk.front.set_cursor_glow(false);
        assert!(desk.island().state() == IslandState::Idle && !desk.stage.is_borrowed(one));
    }
    desk.click_island();
    desk.island().keys().nth(1).unwrap().el.press();
    assert_eq!(desk.log(), ["menu Ask"]);

    // They answer with the keys that called Fuse still down.
    let held_with = |key: SummonKey| {
        desk.change(|now| now.summon_key = key);
        desk.front.set_cursor_glow(true);
        assert!(!desk.stage.is_borrowed(Key::ESCAPE));
        desk.front.set_cursor_glow(false);
        desk.stage.held_with.borrow().iter().find(|held| held.0 == one).unwrap().1
    };
    assert_eq!(held_with(SummonKey::None), MOD_CONTROL | MOD_WIN | MOD_ALT);
    assert_eq!(held_with(SummonKey::RightAlt), MOD_ALT);
    assert_eq!(held_with(SummonKey::RightCtrl), MOD_CONTROL);
    assert_eq!(held_with(SummonKey::CapsLock), HOT_KEY_MODIFIERS(0));
}

#[test]
fn a_menu_key_another_app_has_is_said_once_in_the_menu_and_noted_each_time() {
    let desk = Desk::new("taken");
    desk.stage.taken_elsewhere.borrow_mut().push((Key::char('2'), MOD_CONTROL | MOD_WIN | MOD_ALT));
    desk.front.set_cursor_glow(true);
    assert!(desk.island().note().unwrap().contains("Ctrl+Win+Alt+2"));
    desk.front.set_cursor_glow(false);
    desk.front.set_cursor_glow(true);
    assert_eq!(desk.island().note(), None);
    assert_eq!(desk.notes().len(), 2);
}

#[test]
fn the_island_is_where_the_user_left_it() {
    let desk = Desk::new("settled");
    assert_eq!(desk.front.layer.island_at(), 0.5);
    desk.front.settings_changed(&FuseSettings { island_edge: ScreenEdge::Left, island_at: 0.25, ..desk.store.current() });
    assert_eq!((desk.island().edge(), desk.front.layer.island_at()), (ScreenEdge::Left, 0.25));
}

// ---- Diagnostics and progress

#[test]
fn diagnostics_list_each_check_and_only_lines_with_a_fix_act() {
    let desk = Desk::new("diagnostics");
    desk.front.show_diagnostics(&checks());
    // Two buttons, a way out that can be seen, and no title: the lines are the content.
    assert_eq!(desk.actions(), ["CopyReport", "OpenLog"]);
    for check in checks() {
        desk.says(&check.text);
    }
    let open = desk.panel().unwrap();
    for id in ["DiagnosticVersion", "DiagnosticClaude", "DiagnosticVoice", "DiagnosticMic"] {
        desk.find(id).press();
    }
    desk.press("CopyReport");
    desk.press("OpenLog");
    assert_eq!(desk.log(), ["diagnostic openClaude", "diagnostic testMic", "copy report", "open log"]);
    // Still open: what was fixed is seen fixed when the app sends the rows again.
    assert!(Rc::ptr_eq(&open, &desk.panel().unwrap()));
    let fixed =
        DiagnosticRow { text: "Claude Code 2.1, đã đăng nhập".into(), is_problem: false, action_id: None, ..checks().remove(1) };
    desk.front.show_diagnostics(&[fixed]);
    desk.says("đã đăng nhập");
    desk.find("DiagnosticClaude").press();
    desk.esc();
    assert!(desk.is_clear() && desk.log().is_empty());
}

#[test]
fn a_late_check_does_not_bring_back_diagnostics_the_user_closed_or_cover_what_came_since() {
    let desk = Desk::new("late-diagnostics");
    desk.front.show_diagnostics(&checks());
    desk.front.update_diagnostics(&checks()[..1]);
    assert!(desk.shows("DiagnosticVersion") && !desk.shows("DiagnosticMic"));
    desk.esc();
    desk.front.update_diagnostics(&checks());
    assert!(desk.is_clear());

    desk.front.show_diagnostics(&checks());
    desk.front.show_error("Hỏng.");
    desk.front.update_diagnostics(&checks());
    desk.says("Hỏng.");
    assert!(!desk.shows("DiagnosticVersion"));
}

#[test]
fn alt_f4_on_a_panel_closes_it_and_the_island_rests() {
    let desk = Desk::new("panel-alt-f4");
    desk.front.show_diagnostics(&checks());
    desk.sheet().press_alt_f4();
    assert!(desk.is_clear() && desk.island().state() == IslandState::Idle);
    // A question put away like that has been answered.
    let (asked, done) = Asked::new();
    desk.front.confirm_plan(&a_plan(), done);
    desk.sheet().press_alt_f4();
    desk.settle();
    assert!(!asked.answer() && desk.is_clear());
    // One that Esc does not close comes back.
    let checking = ClaudeSetup { stage: ClaudeSetupStage::Checking, done: None, problem: None, version: None };
    desk.front.show_claude_setup(Some(checking));
    desk.sheet().press_alt_f4();
    assert!(!desk.is_clear() && desk.sheet().is_visible());
}

#[test]
fn a_known_share_puts_the_spark_there() {
    let desk = Desk::new("share");
    let burnt = || desk.panel().unwrap().cord.as_ref().unwrap().burnt();
    for share in [0.41, 1.0] {
        desk.front.show_progress(Some("Đang tải giọng nói"), Some(share));
        assert!((burnt() - share).abs() < 1e-3);
    }
    desk.front.show_progress(None, None);
    assert!(desk.is_clear());
    // It covers the reply and gives it back.
    desk.front.begin_reply();
    desk.front.append_reply("Đang làm.");
    desk.front.show_progress(Some("Đang tạo ảnh"), None);
    desk.says("Đang tạo ảnh");
    desk.front.show_progress(None, None);
    desk.says("Đang làm.");
}

// ---- Sounds

#[test]
fn the_island_and_its_buttons_sound_as_they_move_and_nothing_else_does() {
    use SoundId::*;
    let desk = Desk::new("sounds");
    desk.front.set_mood(MascotMood::Idle);
    desk.island().hover(true);
    desk.island().hover(false);
    assert_eq!(desk.sounds(), [IslandPeek]);
    desk.click_island();
    assert_eq!(desk.sounds(), [IslandOpen]);
    // A keycap clicks as it is pressed down; the menu then closes.
    let host = desk.stage.visible(Layer::Tia).unwrap().host().clone();
    host.lay_out();
    let at = middle(&desk.island().keys().next().unwrap().el);
    host.pointer_moved(at, NONE);
    host.pointer_down(at, Button::Left, 1, NONE);
    assert_eq!(desk.sounds(), [MenuKey]);
    host.pointer_up(at, Button::Left, NONE);
    assert_eq!(desk.sounds(), [IslandClose]);

    // The keys light the pointer: that sound alone, the menu opens quietly; letting go closes it.
    desk.front.set_cursor_glow(true);
    assert_eq!(desk.sounds(), [SummonHold]);
    desk.front.set_cursor_glow(false);
    assert_eq!(desk.sounds(), [IslandClose]);

    // Waiting, answering and pointing are silent; a press and a review arriving are not.
    step(&desk, "Bấm công cụ Text", PixelRect::new(100, 300, 40, 40));
    assert!(desk.sounds().is_empty());
    desk.click(&desk.find("NextStep"));
    assert_eq!(desk.sounds(), [MenuKey]);
    desk.press("Close");
    desk.sounds();
    desk.front.begin_reply();
    desk.front.show_review(a_review(), region());
    desk.front.show_review(a_review(), region());
    desk.settle();
    // The island grows from the wait into the review.
    assert_eq!(desk.sounds(), [AnalyzeDone, IslandExpand]);
    desk.press("Close");
    desk.sounds();

    desk.change(|now| now.sound_enabled = false);
    desk.island().hover(true);
    desk.click_island();
    desk.front.set_cursor_glow(true);
    assert!(desk.sounds().is_empty());
}

#[test]
fn an_island_sound_comes_as_the_wind_up_ends_not_when_the_move_starts() {
    let desk = Desk::new("wind-up");
    desk.stage.motion.set(true);
    desk.island().set_motion_on(true);
    desk.island().hover(true);
    desk.wait(0.05);
    assert!(desk.sounds().is_empty());
    desk.wait(0.2);
    assert_eq!(desk.sounds(), [SoundId::IslandPeek]);
}

#[test]
fn a_sound_that_will_not_load_is_said_when_fuse_starts() {
    let desk = Desk::new("broken-sound");
    crate::fuse_overlay::tell_broken_sounds(&desk.front, &[]);
    assert!(desk.is_clear());
    crate::fuse_overlay::tell_broken_sounds(&desk.front, &["island_peek.wav is missing".into()]);
    desk.says("island_peek");
    assert!(desk.notes()[0].contains("island_peek.wav is missing"));
}
