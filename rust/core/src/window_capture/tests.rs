use std::sync::Arc;
use std::time::Instant;

use fuse_contracts::{Fail, FuseSettings, Outcome, ScreenCapture, Screenshot};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GW_CHILD, GetWindow};

use super::*;
use crate::screen_capture::DesktopCapture;
use crate::testing::FixedSettings;
use crate::win::hidden_desktop::{BLACK, BLUE, HiddenDesktop, RED, Style, taskbar};

const VISIBLE: PixelRect = PixelRect::new(100, 100, 400, 300);
/// The test owns these windows; Fuse would be another process.
const NOT_FUSE: u32 = u32::MAX;

fn over(bounds: PixelRect) -> WindowAbove {
    WindowAbove { handle: 1, bounds: Some(bounds), is_visible: true, ..WindowAbove::default() }
}

fn capture() -> DesktopCapture {
    let mut capture = DesktopCapture::new(Arc::new(FixedSettings(FuseSettings::default())), Arc::new(|_| {}));
    capture.own_process = NOT_FUSE;
    capture
}

fn take(window: WindowHandle) -> Outcome<Screenshot> {
    capture().capture_window(window, &Cancel::new())
}

fn message(outcome: Outcome<Screenshot>) -> String {
    match outcome {
        Err(Fail::Because { message, .. }) => message,
        other => panic!("{:?}", other.map(|shot| shot.screen_bounds)),
    }
}

/// How many pixels are red and how many blue.
fn count(shot: &Screenshot) -> (i32, i32) {
    let picture = image::load_from_memory(&shot.png).unwrap().into_rgb8();
    picture.pixels().fold((0, 0), |(red, blue), p| {
        let [r, _, b] = p.0;
        (red + i32::from(r > 200 && b < 50), blue + i32::from(b > 200 && r < 50))
    })
}

const ALL_RED: (i32, i32) = (VISIBLE.width * VISIBLE.height, 0);

#[test]
fn a_window_on_top_that_overlaps_covers() {
    assert!(covers(&[over(PixelRect::new(450, 350, 300, 300))], VISIBLE));
    assert!(!covers(&[over(PixelRect::new(500, 100, 300, 300))], VISIBLE)); // touches the edge only
    assert!(!covers(&[], VISIBLE));
}

#[test]
fn hidden_minimized_cloaked_fuse_and_owned_windows_do_not_cover() {
    let all = over(PixelRect::new(0, 0, 1920, 1080));
    let harmless = [
        WindowAbove { is_visible: false, ..all },
        WindowAbove { is_minimized: true, ..all },
        WindowAbove { is_cloaked: true, ..all },
        WindowAbove { is_fuse: true, ..all },
        WindowAbove { is_owned_by_target: true, ..all },
    ];
    assert!(!covers(&harmless, VISIBLE));
    assert!(covers(&[harmless[2], all], VISIBLE));
}

#[test]
fn crop_takes_the_visible_part_out_of_the_whole_window() {
    // A maximized window reaches past its monitor by its invisible border.
    let whole = PixelRect::new(-8, -8, 6, 4);
    let pixels: Vec<u8> = (0..24).flat_map(|i| [i, 0, 0, 0]).collect();
    let cut = crop(&pixels, whole, PixelRect::new(-6, -7, 3, 2)).unwrap();
    assert_eq!(cut.chunks(4).map(|p| p[0]).collect::<Vec<_>>(), [8, 9, 10, 14, 15, 16]);
    assert!(crop(&pixels, whole, PixelRect::new(-6, -7, 30, 2)).is_err());
}

#[test]
fn an_all_black_render_counts_as_failed() {
    assert!(is_blank(&[0; 16]));
    assert!(is_blank(&[0, 0, 0, 255]));
    assert!(!is_blank(&[0, 0, 0, 255, 0, 1, 0, 255]));
}

#[test]
fn stretching_fills_the_whole_target_and_keeps_places() {
    // Left half red, right half blue, at 100%; the screen shows the window at 150%.
    let pixels: Vec<u8> = (0..40 * 20).flat_map(|i| if i % 40 < 20 { [0, 0, 255, 0] } else { [255, 0, 0, 0] }).collect();
    let big = stretch(pixels.clone(), (40, 20), (60, 30));
    assert_eq!(big.len(), 60 * 30 * 4);
    for y in [0, 15, 29] {
        for (x, expected) in [(0, (0, 255)), (28, (0, 255)), (31, (255, 0)), (59, (255, 0))] {
            let at = (y * 60 + x) * 4;
            assert_eq!((big[at], big[at + 2]), expected, "{x}, {y}");
        }
    }
    let same = pixels.as_ptr();
    let unchanged = stretch(pixels, (40, 20), (40, 20));
    assert_eq!(unchanged.as_ptr(), same);
}

/// On a monitor at 100% this only shows that such a window still renders; above that it covers the scaling too.
#[test]
fn a_window_that_ignores_the_monitors_scale_fills_its_capture() {
    let desktop = HiddenDesktop::new();
    let target = desktop.styled_window(VISIBLE, RED, Style { ignores_scale: true, ..Style::default() });
    desktop.ready();
    let shot = take(target).unwrap();
    assert_eq!(count(&shot).0, shot.width * shot.height);
}

#[test]
fn a_frozen_window_fails_in_time_and_later_captures_still_work() {
    let (desktop, other) = (HiddenDesktop::new(), HiddenDesktop::new());
    let (frozen, fine) = (desktop.window(VISIBLE, RED), other.window(VISIBLE, RED));
    desktop.ready();
    other.ready();
    let mut capture = capture();
    capture.patience = Duration::from_secs(1);
    let since = Instant::now();
    let thaw = desktop.freeze();
    assert!(message(capture.capture_window(frozen, &Cancel::new())).contains("not responding"));

    let cancel = Cancel::new();
    let caller = cancel.clone();
    let calling_off = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        caller.cancel();
    });
    capture.patience = Duration::from_secs(60);
    assert_eq!(capture.capture_window(frozen, &cancel), Err(Fail::Cancelled));
    calling_off.join().unwrap();

    assert_eq!(count(&capture.capture_window(fine, &Cancel::new()).unwrap()), ALL_RED);
    assert!(since.elapsed() < Duration::from_secs(20));
    drop(thaw);
    desktop.ready();
    assert_eq!(count(&capture.capture_window(frozen, &Cancel::new()).unwrap()), ALL_RED);
}

/// Real windows on a desktop of their own, so nothing shows on the user's screen: a red one and a blue one partly over it.
/// Only the covered path runs here; a screen copy would read the user's own desktop.
#[test]
fn a_covered_window_is_captured_without_the_window_over_it() {
    let desktop = HiddenDesktop::new();
    let target = desktop.window(VISIBLE, RED);
    // Raising an owned window raises its owner too, so the other app's window comes last.
    desktop.styled_window(PixelRect::new(150, 150, 100, 100), BLUE, Style { owner: target, ..Style::default() });
    desktop.window(PixelRect::new(300, 200, 400, 300), BLUE);
    desktop.ready();

    // Checked first: an uncovered window would be copied from the screen, which here is the user's own desktop.
    assert_eq!(is_covered(target, VISIBLE, NOT_FUSE), Ok(true), "{:#?}", windows_above(target, NOT_FUSE));
    let shot = take(target).unwrap();
    assert_eq!(shot.screen_bounds, VISIBLE);
    assert_eq!(count(&shot), ALL_RED);
}

#[test]
fn a_window_not_on_the_screen_is_rendered_on_its_own_even_when_uncovered() {
    let desktop = HiddenDesktop::new();
    let target = desktop.window(VISIBLE, RED);
    desktop.ready();
    assert_eq!(is_covered(target, VISIBLE, NOT_FUSE), Ok(false));
    // A screen copy would show the user's desktop in its place.
    assert!(!on_screen::is_on_input_desktop(target));
    assert_eq!(screen_shows_only_it(target, VISIBLE, NOT_FUSE), Ok(false));
    assert_eq!(count(&take(target).unwrap()), ALL_RED);
}

/// Reads only the desktop's name, never what is on it.
#[test]
fn a_window_on_the_users_screen_is_on_the_input_desktop() {
    assert!(on_screen::is_on_input_desktop(taskbar()));
}

#[test]
fn a_layered_window_counts_as_showing_what_is_behind_it() {
    let desktop = HiddenDesktop::new();
    let plain = desktop.window(VISIBLE, RED);
    let layered = desktop.styled_window(PixelRect::new(600, 100, 100, 100), RED, Style { is_layered: true, ..Style::default() });
    desktop.ready();
    assert!(!on_screen::shows_through(plain));
    assert!(on_screen::shows_through(layered));
}

#[test]
fn only_the_windows_own_dialogs_over_it_leave_it_uncovered() {
    let desktop = HiddenDesktop::new();
    let target = desktop.window(VISIBLE, RED);
    desktop.styled_window(PixelRect::new(150, 150, 100, 100), BLUE, Style { owner: target, ..Style::default() });
    desktop.window(PixelRect::new(600, 100, 100, 100), BLUE);
    desktop.ready();
    assert_eq!(is_covered(target, VISIBLE, NOT_FUSE), Ok(false), "{:#?}", windows_above(target, NOT_FUSE));
}

#[test]
fn a_closed_window_fails_with_a_plain_message() {
    let gone = {
        let desktop = HiddenDesktop::new();
        let gone = desktop.window(VISIBLE, RED);
        desktop.ready();
        gone
    };
    assert!(message(take(gone)).contains("closed"));
}

#[test]
fn a_failed_capture_says_what_is_really_in_the_way() {
    let desktop = HiddenDesktop::new();
    let off_screen = desktop.window(PixelRect::new(-30000, -30000, 200, 200), RED);
    let hidden = desktop.window(VISIBLE, BLACK);
    desktop.hide(hidden);
    let blank = desktop.window(PixelRect::new(100, 500, 200, 200), BLACK);
    let covered = desktop.window(PixelRect::new(600, 500, 200, 200), BLACK);
    desktop.window(PixelRect::new(650, 550, 200, 200), BLUE);
    desktop.ready();

    // All but the first draw only black, which counts as a failed capture.
    assert!(message(take(off_screen)).contains("outside every screen"));
    assert!(message(take(hidden)).contains("hidden or on another virtual desktop"));
    assert!(message(take(blank)).contains("open what it shows in another window"));
    assert!(message(take(covered)).contains("Another window is over"));
}

/// Notifications, Start and search are not in Windows' ordinary list, so the walk that finds them must work on the real desktop.
#[test]
fn windows_that_are_not_listed_are_looked_for_in_front_of_the_target() {
    let mut listed = vec![];
    on_screen::each_window_beside(0, |w| {
        listed.push(w);
        true
    })
    .unwrap();
    let Some(last) = listed.last().copied() else { return };
    // With nothing known as listed, the walk must meet the ordinary windows too.
    let met = on_screen::unlisted_in_front(last, &[]).unwrap();
    assert!(listed.iter().filter(|w| met.contains(w)).count() * 2 > listed.len());
    let unlisted = on_screen::unlisted_in_front(last, &listed).unwrap();
    assert!(unlisted.len() < met.len() && unlisted.iter().all(|w| !listed.contains(w)));
    // A walk that never meets its target has not seen everything, and says so.
    let child = listed.iter().find_map(|w| {
        // SAFETY: a plain question; a window that closed meanwhile has no child.
        unsafe { GetWindow(HWND(std::ptr::without_provenance_mut(*w as usize)), GW_CHILD) }.ok()
    });
    if let Some(child) = child {
        assert_eq!(on_screen::unlisted_in_front(child.0 as WindowHandle, &listed), None);
    }
}
