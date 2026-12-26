//! A single key from Settings summons Fuse like Ctrl+Win+Alt, and does its own job whenever Fuse does not use it.

use super::tests::{end_round, press_or_release};
use super::*;
use crate::lasso::tests::circle;
use crate::testing::{ALT, CTRL, ESC, FakeWindows, K, Random, WIN};

const C: u16 = b'C' as u16;
const E: u16 = b'E' as u16;
const NONE: [&str; 0] = [];

/// With the key and the name the fake gives it.
const HELD_KEYS: [(SummonKey, u16, &str); 4] = [
    (SummonKey::CapsLock, keys::CAPS_LOCK, "Caps"),
    (SummonKey::RightCtrl, keys::RIGHT_CTRL, "RCtrl"),
    (SummonKey::RightAlt, keys::RIGHT_ALT, "AltGr"),
    (SummonKey::ScrollLock, keys::SCROLL_LOCK, "Scroll"),
];

#[test]
fn held_alone_it_summons_draws_and_hides_itself() {
    for (setting, vk, _) in HELD_KEYS {
        let mut windows = FakeWindows::with_summon_key(setting);
        windows.press(&[vk]);
        assert!(windows.machine.is_pending());
        windows.assert_events(&[]);
        windows.press(&[vk]); // auto-repeat while held
        windows.hold_elapses();
        windows.assert_events(&["Started"]);
        windows.press(&[vk]);
        windows.draw(&circle());
        windows.release(&[vk]);
        windows.assert_events(&["Started", "Lasso", "LassoCompleted"]);
        assert_eq!(windows.apps.input, NONE);
        assert!(!windows.apps.is_caps_lock_on);
        windows.assert_clean();
    }
}

#[test]
fn released_without_drawing_it_opens_the_text_box() {
    for (setting, vk, _) in HELD_KEYS {
        let mut windows = FakeWindows::with_summon_key(setting);
        windows.press(&[vk]);
        windows.hold_elapses();
        windows.release(&[vk]);
        windows.assert_events(&["Started", "ReleasedWithoutDrawing"]);
        assert_eq!(windows.apps.keys, NONE);
        windows.assert_clean();
    }
}

#[test]
fn a_tap_shorter_than_the_hold_is_the_normal_key() {
    for (setting, vk, name) in HELD_KEYS {
        let mut windows = FakeWindows::with_summon_key(setting);
        windows.press(&[vk, vk]);
        windows.release(&[vk]);
        windows.assert_events(&[]);
        assert_eq!(windows.apps.keys, [format!("+{name}"), format!("-{name}")]);
        windows.assert_clean();
    }
}

#[test]
fn caps_lock_toggles_on_a_tap_and_not_on_a_summon() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::CapsLock);
    windows.press(&[keys::CAPS_LOCK]);
    windows.release(&[keys::CAPS_LOCK]);
    assert!(windows.apps.is_caps_lock_on);

    windows.press(&[keys::CAPS_LOCK]);
    windows.hold_elapses();
    windows.release(&[keys::CAPS_LOCK]);
    assert!(windows.apps.is_caps_lock_on);

    windows.press(&[keys::CAPS_LOCK]);
    windows.release(&[keys::CAPS_LOCK]);
    assert!(!windows.apps.is_caps_lock_on);
    windows.assert_events(&["Started", "ReleasedWithoutDrawing"]);
}

#[test]
fn right_ctrl_with_another_key_is_a_shortcut() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightCtrl);
    windows.press(&[keys::RIGHT_CTRL, C]);
    windows.release(&[C, keys::RIGHT_CTRL]);
    assert_eq!(windows.apps.keys, ["+RCtrl", "+C", "-C", "-RCtrl"]);
    windows.assert_events(&[]);
    windows.assert_clean();
}

#[test]
fn right_ctrl_held_long_then_a_key_still_makes_the_shortcut() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightCtrl);
    windows.press(&[keys::RIGHT_CTRL]);
    windows.hold_elapses();
    windows.press(&[C]);
    windows.release(&[C, keys::RIGHT_CTRL]);
    windows.assert_events(&["Started", "Cancelled"]);
    assert_eq!(windows.apps.keys, ["+RCtrl", "+C", "-C", "-RCtrl"]);
    windows.assert_clean();
}

#[test]
fn right_ctrl_still_starts_ctrl_win_alt() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightCtrl);
    windows.press(&[keys::RIGHT_CTRL, WIN, ALT]);
    windows.assert_events(&["Started"]);
    windows.release(&[ALT, WIN, keys::RIGHT_CTRL]);
    windows.assert_events(&["Started", "ReleasedWithoutDrawing"]);
    assert!(!windows.apps.keys.contains(&"+Alt".into()));
    windows.assert_clean();
}

#[test]
fn alt_gr_typing_reaches_apps_whole_and_in_order() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightAlt);
    windows.press_alt_gr();
    assert!(windows.machine.is_pending());
    windows.press(&[E]);
    windows.release(&[E]);
    windows.release_alt_gr();
    assert_eq!(windows.apps.keys, ["+Ctrl", "+AltGr", "+E", "-E", "-Ctrl", "-AltGr"]);
    windows.assert_events(&[]);
    windows.assert_clean();
}

#[test]
fn alt_gr_held_alone_summons_and_hides_both_halves() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightAlt);
    windows.press_alt_gr();
    windows.hold_elapses();
    windows.draw(&circle());
    windows.release_alt_gr();
    windows.assert_events(&["Started", "Lasso", "LassoCompleted"]);
    assert_eq!(windows.apps.keys, NONE);
    windows.assert_clean();
}

#[test]
fn alt_gr_held_long_then_a_key_still_types_it() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightAlt);
    windows.press_alt_gr();
    windows.hold_elapses();
    windows.press(&[E]);
    windows.release(&[E]);
    windows.release_alt_gr();
    windows.assert_events(&["Started", "Cancelled"]);
    assert_eq!(windows.apps.keys, ["+Ctrl", "+AltGr", "+E", "-E", "-Ctrl", "-AltGr"]);
    windows.assert_clean();
}

#[test]
fn a_tapped_alt_gr_leaves_no_ctrl_down() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightAlt);
    windows.press_alt_gr();
    windows.release_alt_gr();
    windows.assert_events(&[]);
    windows.assert_clean();
}

#[test]
fn the_hold_does_not_fire_between_alt_grs_two_halves() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightAlt);
    windows.press(&[keys::LEFT_CTRL]);
    // Not AltGr's Ctrl (ordinary scan code): passes at once.
    assert_eq!(windows.apps.keys, ["+Ctrl"]);

    let mut windows = FakeWindows::with_summon_key(SummonKey::RightAlt);
    let half = KeyStroke { vk: keys::LEFT_CTRL, scan: ALT_GR_CTRL_SCAN, extended: false, up: false };
    assert!(windows.machine.on_key(&mut windows.apps, half));
    windows.hold_elapses();
    windows.assert_events(&[]);
}

#[test]
fn alt_gr_is_left_alone_unless_right_alt_is_the_summon_key() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightCtrl);
    windows.press_alt_gr();
    assert!(!windows.machine.is_pending());
    windows.release_alt_gr();
    assert_eq!(windows.apps.keys, ["+Ctrl", "+AltGr", "-Ctrl", "-AltGr"]);
    windows.assert_clean();
}

#[test]
fn a_summon_key_pressed_with_another_key_down_is_left_alone() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::CapsLock);
    windows.press(&[keys::LEFT_SHIFT, keys::CAPS_LOCK]);
    assert!(!windows.machine.is_pending());
    windows.release(&[keys::CAPS_LOCK, keys::LEFT_SHIFT]);
    assert_eq!(windows.apps.keys, ["+Shift", "+Caps", "-Caps", "-Shift"]);
    assert!(windows.apps.is_caps_lock_on);
    windows.assert_clean();
}

#[test]
fn a_click_or_wheel_during_the_wait_belongs_to_the_key() {
    type Case<'a> = (fn(&mut FakeWindows), &'a [&'a str], &'a [&'a str]);
    let cases: [Case; 2] = [
        (FakeWindows::click, &["+RCtrl", "mouse", "mouse", "-RCtrl"], &["replayed", "up"]),
        (FakeWindows::other_mouse, &["+RCtrl", "mouse", "-RCtrl"], &["replayed"]),
    ];
    for (act, input, mouse) in cases {
        let mut windows = FakeWindows::with_summon_key(SummonKey::RightCtrl);
        windows.press(&[keys::RIGHT_CTRL]);
        act(&mut windows);
        windows.hold_elapses();
        windows.release(&[keys::RIGHT_CTRL]);
        windows.assert_events(&[]);
        assert_eq!(windows.apps.input, input);
        assert_eq!(windows.apps.mouse, mouse);
        windows.assert_clean();
    }
}

#[test]
fn clicks_with_nothing_pending_pass_untouched() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::RightCtrl);
    windows.click();
    windows.other_mouse();
    assert_eq!(windows.apps.mouse, ["down", "up", "other"]);
}

#[test]
fn pause_latches_because_it_cannot_be_held() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::Pause);
    windows.press_pause();
    windows.assert_events(&["Started"]);
    windows.draw(&circle());
    windows.press_pause();
    windows.assert_events(&["Started", "Lasso", "LassoCompleted"]);

    windows.press_pause();
    windows.press_pause();
    windows.assert_events(&["Started", "Lasso", "LassoCompleted", "Started", "ReleasedWithoutDrawing"]);

    windows.press_pause();
    windows.press(&[ESC]);
    windows.release(&[ESC]);
    assert_eq!(windows.apps.events.last(), Some(&"Cancelled"));
    assert_eq!(windows.apps.keys, NONE);
    windows.assert_clean();
}

#[test]
fn the_setting_applies_live() {
    let mut windows = FakeWindows::new();
    windows.press(&[keys::CAPS_LOCK]);
    windows.release(&[keys::CAPS_LOCK]);
    assert_eq!(windows.apps.keys, ["+Caps", "-Caps"]);

    windows.apps.summon_key = SummonKey::CapsLock;
    windows.press(&[keys::CAPS_LOCK]);
    windows.hold_elapses();
    windows.assert_events(&["Started"]);
    // Changed while held: the hold still ends cleanly on release.
    windows.apps.summon_key = SummonKey::ScrollLock;
    windows.release(&[keys::CAPS_LOCK]);
    windows.assert_events(&["Started", "ReleasedWithoutDrawing"]);

    windows.press(&[keys::CAPS_LOCK]);
    windows.release(&[keys::CAPS_LOCK]);
    assert_eq!(windows.apps.keys, ["+Caps", "-Caps", "+Caps", "-Caps"]);
    windows.press(&[keys::SCROLL_LOCK]);
    assert!(windows.machine.is_pending());
    windows.release(&[keys::SCROLL_LOCK]);

    windows.apps.summon_key = SummonKey::None;
    windows.press(&[keys::SCROLL_LOCK]);
    assert!(!windows.machine.is_pending());
    windows.release(&[keys::SCROLL_LOCK]);
    windows.assert_clean();
}

#[test]
fn the_menu_key_keeps_working_beside_a_summon_key() {
    let mut windows = FakeWindows::with_summon_key(SummonKey::CapsLock);
    for key in [keys::MENU, keys::CAPS_LOCK] {
        windows.press(&[key]);
        windows.hold_elapses();
        windows.release(&[key]);
    }
    windows.assert_events(&["Started", "ReleasedWithoutDrawing", "Started", "ReleasedWithoutDrawing"]);
    windows.assert_clean();
}

/// Random typing with every setting, changed mid-way, must never strand a key or leave a hold open.
#[test]
fn random_input_with_any_summon_key_never_leaves_a_key_stuck() {
    let random = Random::new(20261217);
    let keys =
        [CTRL, WIN, ALT, keys::RIGHT_ALT, keys::RIGHT_CTRL, keys::LEFT_SHIFT, keys::MENU, keys::CAPS_LOCK, keys::SCROLL_LOCK, ESC, K];
    let settings =
        [SummonKey::None, SummonKey::CapsLock, SummonKey::RightCtrl, SummonKey::RightAlt, SummonKey::ScrollLock, SummonKey::Pause];
    for _ in 0..5000 {
        let mut windows = FakeWindows::with_summon_key(random.pick(&settings));
        let mut down = vec![];
        let mut has_alt_gr = false;
        for _ in 0..24 {
            match random.below(30) {
                0 => windows.apps.summon_key = random.pick(&settings),
                1 => windows.press_pause(),
                2 if random.below(2) == 0 => windows.click(),
                2 => windows.other_mouse(),
                3 if !has_alt_gr && !down.contains(&CTRL) && !down.contains(&keys::RIGHT_ALT) => {
                    windows.press_alt_gr();
                    has_alt_gr = true;
                }
                4 if has_alt_gr => {
                    windows.release_alt_gr();
                    has_alt_gr = false;
                }
                3..9 => windows.hold_elapses(),
                _ => {
                    let key = random.pick(&keys);
                    if !(has_alt_gr && (key == CTRL || key == keys::RIGHT_ALT)) {
                        press_or_release(&mut windows, &mut down, key);
                    }
                }
            }
        }
        if has_alt_gr {
            windows.release_alt_gr();
        }
        end_round(&mut windows, &down);
    }
}
