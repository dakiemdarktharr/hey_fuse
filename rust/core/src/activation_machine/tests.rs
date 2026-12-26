use super::*;
use crate::lasso::tests::{arc, circle, ellipse};
use crate::testing::{ALT, CTRL, ESC, FakeWindows, K, Random, WIN};

const AFTER_DRAWING: PixelPoint = PixelPoint::new(500, 500);
const NO_KEYS: [&str; 0] = [];

/// The usual hold: Ctrl, then Win, then Alt.
fn held() -> FakeWindows {
    let mut windows = FakeWindows::new();
    windows.press(&[CTRL, WIN, ALT]);
    windows
}

#[test]
fn hold_in_order_then_release_any_way() {
    for release in [[ALT, WIN, CTRL], [ALT, CTRL, WIN], [WIN, ALT, CTRL], [WIN, CTRL, ALT], [CTRL, WIN, ALT], [CTRL, ALT, WIN]] {
        let mut windows = held();
        windows.assert_events(&["Started"]);
        windows.release(&release[..1]);
        windows.assert_events(&["Started", "ReleasedWithoutDrawing"]);
        windows.release(&release[1..]);
        assert_eq!(windows.apps.events.len(), 2);
        assert!(!windows.apps.keys.iter().any(|k| k.ends_with("Alt")), "{:?}", windows.apps.keys);
        windows.assert_clean();
    }
}

#[test]
fn key_repeat_while_holding_changes_nothing() {
    let mut windows = FakeWindows::new();
    windows.press(&[CTRL, CTRL, WIN, WIN, ALT, ALT, ALT]);
    windows.release(&[ALT, WIN, CTRL]);
    windows.assert_events(&["Started", "ReleasedWithoutDrawing"]);
    windows.assert_clean();
}

#[test]
fn can_be_used_again_and_again() {
    let mut windows = FakeWindows::new();
    for _ in 0..3 {
        windows.press(&[CTRL, WIN, ALT]);
        windows.release(&[ALT, WIN, CTRL]);
    }
    assert_eq!(windows.apps.events.len(), 6);
    windows.assert_clean();
}

#[test]
fn any_other_sequence_reaches_apps_untouched() {
    let (shift, right_alt, right_ctrl) = (keys::LEFT_SHIFT, keys::RIGHT_ALT, keys::RIGHT_CTRL);
    let sequences: [&[u16]; 17] = [
        &[CTRL, ALT, WIN],
        &[WIN, CTRL, ALT],
        &[WIN, ALT, CTRL],
        &[ALT, CTRL, WIN],
        &[ALT, WIN, CTRL],
        &[CTRL, ALT, K],
        &[CTRL, K],
        &[CTRL, WIN, K],
        &[CTRL, WIN, K, ALT],
        &[WIN, K],
        &[CTRL, right_alt, K],
        &[CTRL, WIN, right_alt],
        &[shift, CTRL, WIN, ALT],
        &[CTRL, shift, WIN, ALT],
        &[CTRL, WIN, shift, ALT],
        &[CTRL, right_ctrl, WIN, ALT],
        &[CTRL, ESC],
    ];
    for keys in sequences {
        let mut windows = FakeWindows::new();
        windows.press(keys);
        let release: Vec<_> = keys.iter().rev().copied().collect();
        windows.release(&release);
        windows.assert_events(&[]);
        assert_eq!(windows.apps.keys.len(), keys.len() * 2, "{keys:X?}");
        assert!(windows.apps.keys_down.is_empty(), "{keys:X?}");
    }
}

#[test]
fn tapping_win_again_while_ctrl_is_held_still_counts_as_in_order() {
    let mut windows = FakeWindows::new();
    windows.press(&[CTRL, WIN]);
    windows.release(&[WIN]);
    windows.press(&[WIN, ALT]);
    windows.assert_events(&["Started"]);
}

#[test]
fn a_letter_released_after_ctrl_goes_down_does_not_spoil_the_order() {
    let mut windows = FakeWindows::new();
    windows.press(&[K, CTRL]);
    windows.release(&[K]);
    windows.press(&[WIN, ALT]);
    windows.assert_events(&["Started"]);
}

#[test]
fn another_key_during_the_hold_becomes_the_shortcut_the_user_meant() {
    let mut windows = held();
    windows.press(&[K]);
    windows.assert_events(&["Started", "Cancelled"]);
    windows.release(&[K, ALT, WIN, CTRL]);
    assert_eq!(windows.apps.keys, ["+Ctrl", "+Win", "+Alt", "+K", "-K", "-Alt", "-Win", "-Ctrl"]);
    windows.assert_clean();
}

#[test]
fn escape_cancels_and_stays_hidden() {
    let mut windows = held();
    windows.press(&[ESC]);
    windows.assert_events(&["Started", "Cancelled"]);
    windows.release(&[ESC, ALT, WIN, CTRL]);
    windows.assert_events(&["Started", "Cancelled"]);
    assert_eq!(windows.apps.keys, ["+Ctrl", "+Win", "-Win", "-Ctrl"]);
    windows.assert_clean();
}

#[test]
fn escape_while_drawing_hides_the_rest_of_the_drag() {
    let mut windows = held();
    windows.drag(&circle());
    windows.press(&[ESC]);
    windows.mouse_up(AFTER_DRAWING);
    windows.release(&[ESC, ALT, WIN, CTRL]);
    windows.assert_events(&["Started", "Cancelled"]);
    assert_eq!(windows.apps.mouse, NO_KEYS);
    windows.assert_clean();
}

#[test]
fn closed_loop_is_reported_at_once_and_the_hold_goes_on_until_release() {
    let mut windows = held();
    windows.draw(&circle());
    windows.assert_events(&["Started", "Lasso"]);
    let trail = windows.apps.trail.len();
    assert_ne!(trail, 0);
    windows.draw(&circle());
    assert_eq!(windows.apps.trail.len(), trail);

    windows.release(&[ALT, WIN, CTRL]);
    windows.assert_events(&["Started", "Lasso", "LassoCompleted"]);
    assert_eq!(windows.apps.mouse, NO_KEYS);
    windows.assert_clean();
}

#[test]
fn open_stroke_ends_as_a_missed_loop_at_mouse_up() {
    let mut windows = held();
    windows.draw(&[PixelPoint::new(100, 100), PixelPoint::new(300, 120), PixelPoint::new(500, 100)]);
    windows.assert_events(&["Started", "MissedLoop"]);
    windows.release(&[ALT, WIN, CTRL]);
    assert_eq!(windows.apps.events.len(), 2);
    assert_eq!(windows.apps.mouse, NO_KEYS);
    windows.assert_clean();
}

#[test]
fn an_open_stroke_cut_short_is_cancelled_not_missed() {
    let cuts: [fn(&mut FakeWindows); 3] = [|w| w.press(&[ESC]), |w| w.press(&[K]), FakeWindows::reset];
    for cut in cuts {
        let mut windows = held();
        windows.drag(&arc(180.0));
        cut(&mut windows);
        windows.mouse_up(AFTER_DRAWING);
        windows.assert_events(&["Started", "Cancelled"]);
    }
}

#[test]
fn releasing_the_keys_before_the_mouse_judges_what_was_drawn() {
    let cases: [(_, &[&str]); 2] = [(circle(), &["Started", "Lasso", "LassoCompleted"]), (arc(180.0), &["Started", "MissedLoop"])];
    for (stroke, expected) in cases {
        let mut windows = held();
        windows.drag(&stroke);
        windows.release(&[ALT, WIN, CTRL]);
        windows.mouse_up(AFTER_DRAWING);
        windows.assert_events(expected);
        assert_eq!(windows.apps.mouse, NO_KEYS);
        windows.assert_clean();
    }
}

#[test]
fn mouse_works_normally_outside_a_hold() {
    let mut windows = FakeWindows::new();
    windows.draw(&circle());
    assert_eq!(windows.apps.mouse, ["down", "up"]);
    windows.assert_events(&[]);
}

#[test]
fn a_drag_started_before_the_hold_still_gets_its_mouse_up() {
    let mut windows = FakeWindows::new();
    windows.drag(&[PixelPoint::new(10, 10)]);
    windows.press(&[CTRL, WIN, ALT]);
    windows.mouse_up(PixelPoint::new(50, 50));
    assert_eq!(windows.apps.mouse, ["down", "up"]);
    windows.assert_events(&["Started"]);
}

#[test]
fn drawing_stays_on_the_monitor_it_started_on() {
    let mut windows = FakeWindows::new();
    windows.apps.monitor = PixelRect::new(-2560, -200, 2560, 1440);
    windows.press(&[CTRL, WIN, ALT]);
    windows.draw(&ellipse(PixelPoint::new(-100, 300), 300.0, 300.0));
    let [lasso] = &windows.apps.loops[..] else { panic!("{:?}", windows.apps.loops) };
    assert_eq!(lasso.monitor, windows.apps.monitor);
    assert_eq!(lasso.points.iter().map(|p| p.x).max(), Some(-1));
}

#[test]
fn menu_tap_still_opens_the_context_menu_once() {
    let mut windows = FakeWindows::new();
    windows.press(&[keys::MENU, keys::MENU]);
    assert_eq!(windows.apps.keys, NO_KEYS);
    windows.release(&[keys::MENU]);
    assert_eq!(windows.apps.keys, ["+Menu", "-Menu"]);
    assert_eq!(windows.apps.context_menus_opened, 1);
    windows.assert_events(&[]);
}

#[test]
fn menu_hold_activates_and_opens_no_context_menu() {
    let mut windows = FakeWindows::new();
    windows.press(&[keys::MENU]);
    assert!(windows.machine.is_pending());
    windows.hold_elapses();
    windows.draw(&circle());
    windows.release(&[keys::MENU]);
    windows.assert_events(&["Started", "Lasso", "LassoCompleted"]);
    assert_eq!(windows.apps.input, NO_KEYS);
}

#[test]
fn key_after_menu_hold_cancels_without_a_context_menu() {
    let mut windows = FakeWindows::new();
    windows.press(&[keys::MENU]);
    windows.hold_elapses();
    windows.press(&[K]);
    windows.release(&[K, keys::MENU]);
    windows.assert_events(&["Started", "Cancelled"]);
    assert_eq!(windows.apps.keys, ["+K", "-K"]);
    assert_eq!(windows.apps.context_menus_opened, 0);
}

#[test]
fn key_right_after_menu_is_delivered_in_order() {
    let mut windows = FakeWindows::new();
    windows.press(&[keys::MENU, K]);
    windows.release(&[K, keys::MENU]);
    assert_eq!(windows.apps.keys, ["+Menu", "+K", "-K", "-Menu"]);
    windows.assert_events(&[]);
}

#[test]
fn menu_is_left_alone_when_turned_off_or_combined() {
    let mut windows = FakeWindows::new();
    windows.press(&[keys::LEFT_SHIFT, keys::MENU]);
    assert!(!windows.machine.is_pending());
    windows.release(&[keys::MENU, keys::LEFT_SHIFT]);
    windows.apps.menu_key_enabled = false;
    windows.press(&[keys::MENU]);
    assert!(!windows.machine.is_pending());
    assert_eq!(windows.apps.keys.last().unwrap(), "+Menu");
}

#[test]
fn lock_screen_during_a_hold_cancels_and_the_next_hold_works() {
    let mut windows = held();
    windows.reset();
    windows.release_unseen(&[CTRL, WIN, ALT]);
    windows.assert_events(&["Started", "Cancelled"]);
    windows.press(&[CTRL, WIN, ALT]);
    windows.release(&[ALT, WIN, CTRL]);
    windows.assert_events(&["Started", "Cancelled", "Started", "ReleasedWithoutDrawing"]);
    windows.assert_clean();
}

#[test]
fn missed_release_ends_the_hold() {
    let mut windows = held();
    windows.check_still_held();
    assert!(windows.machine.is_active());
    windows.release_unseen(&[WIN]);
    windows.check_still_held();
    windows.assert_events(&["Started", "Cancelled"]);
}

#[test]
fn missed_release_before_the_hold_does_not_block_the_next_one() {
    let mut windows = FakeWindows::new();
    windows.press(&[WIN]);
    windows.release_unseen(&[WIN]);
    windows.press(&[CTRL, WIN, ALT]);
    windows.assert_events(&["Started"]);
}

#[test]
fn drawing_without_keys_ends_after_one_stroke() {
    let cases: [(_, &[&str]); 2] = [(circle(), &["Started", "Lasso", "LassoCompleted"]), (arc(180.0), &["Started", "MissedLoop"])];
    for (stroke, expected) in cases {
        let mut windows = FakeWindows::new();
        windows.start_drawing();
        windows.draw(&stroke);
        windows.assert_events(expected);
        assert_eq!(windows.apps.mouse, NO_KEYS);
        windows.draw(&circle());
        assert_eq!(windows.apps.mouse, ["down", "up"]);
        windows.assert_clean();
    }
}

#[test]
fn drawing_without_keys_leaves_typing_alone_until_escape() {
    let mut windows = FakeWindows::new();
    windows.press(&[CTRL]);
    windows.start_drawing();
    windows.press(&[K, CTRL]);
    windows.release(&[K, CTRL]);
    windows.check_still_held();
    assert!(windows.machine.is_active());
    assert_eq!(windows.apps.keys, ["+Ctrl", "+K", "+Ctrl", "-K", "-Ctrl"]);
    windows.press(&[ESC]);
    windows.release(&[ESC]);
    windows.assert_events(&["Started", "Cancelled"]);
    assert!(!windows.apps.keys.contains(&"+Esc".into()));
    windows.assert_clean();
}

#[test]
fn drawing_without_keys_does_nothing_during_a_hold() {
    let mut windows = held();
    windows.start_drawing();
    windows.release(&[ALT, WIN, CTRL]);
    windows.assert_events(&["Started", "ReleasedWithoutDrawing"]);
    windows.assert_clean();
}

/// Random typing, with everything released at the end, must never strand a key or open Start because of Fuse.
#[test]
fn random_input_never_leaves_a_key_stuck() {
    let random = Random::new(20261214);
    let keys = [CTRL, WIN, ALT, keys::RIGHT_ALT, keys::LEFT_SHIFT, keys::MENU, ESC, K];
    for _ in 0..5000 {
        let mut windows = FakeWindows::new();
        let mut down = vec![];
        for _ in 0..20 {
            let key = random.pick(&keys);
            if random.below(6) == 0 {
                windows.hold_elapses();
            }
            if random.below(20) == 0 {
                windows.start_drawing();
            }
            press_or_release(&mut windows, &mut down, key);
        }
        end_round(&mut windows, &down);
    }
}

pub fn press_or_release(windows: &mut FakeWindows, down: &mut Vec<u16>, key: u16) {
    if let Some(at) = down.iter().position(|vk| *vk == key) {
        down.remove(at);
        windows.release(&[key]);
    } else {
        down.push(key);
        windows.press(&[key]);
    }
}

/// Lets everything go and checks that nothing is left: no key, no hold, and one end for each start.
#[track_caller]
pub fn end_round(windows: &mut FakeWindows, down: &[u16]) {
    windows.release(down);
    if windows.machine.is_active() {
        windows.press(&[ESC]);
        windows.release(&[ESC]);
    }
    assert!(windows.apps.keys_down.is_empty(), "{:?}", windows.apps.keys);
    assert!(!windows.machine.is_active() && !windows.machine.is_pending());
    let count = |is_wanted: fn(&str) -> bool| windows.apps.events.iter().filter(|e| is_wanted(e)).count();
    assert_eq!(count(|e| e == "Started"), count(|e| e != "Started" && e != "Lasso"));
}
