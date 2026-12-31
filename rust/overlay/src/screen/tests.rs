//! Real windows, placed far outside every monitor so nothing appears in front of the user.

use fuse_ui::{HitTest, Key, Rect, Size, drawing, layers, message_window};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_UNAWARE, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::*;

const LAYERS: [Layer; 5] = [Layer::Canvas, Layer::Board, Layer::Glow, Layer::Tia, Layer::Panel];

fn aware(of: DPI_AWARENESS_CONTEXT) {
    // SAFETY: changes only this test's own thread.
    unsafe { SetThreadDpiAwarenessContext(of) };
}

fn stage() -> (Rc<WindowStage>, Rc<RefCell<Vec<String>>>, Watch) {
    aware(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let stage = WindowStage::new().unwrap();
    let notes: Rc<RefCell<Vec<String>>> = Rc::default();
    let to = notes.clone();
    let hearing = stage.on_event(Rc::new(move |e| {
        if let StageEvent::Noted(line) = e {
            to.borrow_mut().push(line.clone());
        }
    }));
    (stage, notes, hearing)
}

/// Black all over, so every point of it takes clicks.
fn black() -> El {
    drawing(Size::default(), |el, canvas| {
        let all = Rect::at(Default::default(), el.size());
        canvas.fill_rounded(all, 0.0, fuse_ui::Color::BLACK);
    })
    .hit(HitTest::All)
}

const fn away(x: i32, y: i32, width: i32, height: i32) -> PixelRect {
    PixelRect::new(-20000 + x, -20000 + y, width, height)
}

/// Lets real time pass, with timers and messages.
fn pump(ms: u64) {
    let _end = fuse_ui::after(Duration::from_millis(ms), fuse_ui::quit);
    fuse_ui::run();
}

fn place(surface: &ScreenSurface) -> PixelRect {
    native::place_of(surface.hwnd()).unwrap()
}

#[test]
fn windows_land_on_exact_pixels_without_taking_focus() {
    let (stage, notes, _hearing) = stage();
    assert!(!stage.monitors().is_empty() && stage.monitors().iter().all(|m| (1.0..=5.0).contains(&m.scale)));
    for layer in LAYERS {
        let surface = stage.make(layers([]), layer).unwrap();
        for bounds in [away(0, 0, 173, 91), away(-1003, -7, 500, 333)] {
            surface.show(bounds);
            pump(1);
            assert_eq!(place(&surface), bounds);
        }
        // SAFETY: a plain question.
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(surface.hwnd(), GWL_EXSTYLE) } as u32);
        assert!(style.contains(WS_EX_TOOLWINDOW));
        // Drawings let clicks through; panels and Tia take them.
        assert_eq!(style.contains(WS_EX_TRANSPARENT), matches!(layer, Layer::Canvas | Layer::Glow));
        assert!(!surface.is_active() && native::in_front() != Some(surface.hwnd()));
        surface.hide();
        assert!(!surface.is_visible());
        surface.show(away(0, 0, 10, 10));
        assert!(surface.is_visible());
    }
    assert_eq!(*notes.borrow(), [""; 0]);
}

fn refused(_: HWND, _: Option<HWND>, _: PixelRect) -> Result<(), Error> {
    Err(windows::Win32::Foundation::ERROR_ACCESS_DENIED.to_hresult().into())
}

#[test]
fn a_window_windows_will_not_place_is_logged_once_and_tried_again_without_an_error() {
    let (stage, notes, _hearing) = stage();
    let surface = stage.make(layers([]), Layer::Tia).unwrap();
    let asked = Rc::new(Cell::new(0));
    let counted = asked.clone();
    *stage.mover.borrow_mut() = Rc::new(move |w, a, r| {
        counted.set(counted.get() + 1);
        refused(w, a, r)
    });
    (0..10).for_each(|i| surface.show(away(i, 0, 50, 50)));
    assert!(notes.borrow().len() == 1 && notes.borrow()[0].contains("Tia"));
    let before = asked.get();
    pump(1300);
    assert!(asked.get() > before, "It is not tried again.");
    // The trouble is over: it goes where it was last wanted, and later trouble is said again.
    *stage.mover.borrow_mut() = Rc::new(native::put);
    pump(1300);
    assert_eq!(place(&surface), away(9, 0, 50, 50));
    assert!(surface.retry.borrow().is_none());
    assert_eq!(notes.borrow().len(), 1);
    *stage.mover.borrow_mut() = Rc::new(refused);
    surface.show(away(0, 0, 60, 50));
    assert_eq!(notes.borrow().len(), 2);
}

/// The panel's window reaches above the screen's edge and down to its bottom, which is more than Windows lets a window have by itself.
#[test]
fn a_window_may_be_larger_than_every_screen_and_its_content_fills_it() {
    let (stage, notes, _hearing) = stage();
    let all = stage.monitors();
    let width = all.iter().map(|m| m.bounds.right()).max().unwrap() - all.iter().map(|m| m.bounds.x).min().unwrap() + 700;
    let height = all.iter().map(|m| m.bounds.bottom()).max().unwrap() - all.iter().map(|m| m.bounds.y).min().unwrap() + 500;
    for layer in LAYERS {
        let content = layers([]);
        let surface = stage.make(content.clone(), layer).unwrap();
        for bounds in [away(0, 0, 401, height), away(0, 0, width, height + 1)] {
            surface.show(bounds);
            pump(1);
            assert_eq!(place(&surface), bounds);
            let scale = surface.host().scale();
            assert_eq!(
                ((content.size().w * scale).round(), (content.size().h * scale).round()),
                (bounds.width as f64, bounds.height as f64)
            );
        }
    }
    assert_eq!(*notes.borrow(), [""; 0]);
}

#[test]
fn a_place_windows_keeps_changing_is_left_after_a_second_try() {
    let (stage, notes, _hearing) = stage();
    let surface = stage.make(layers([]), Layer::Panel).unwrap();
    let asked = Rc::new(Cell::new(0));
    let counted = asked.clone();
    // Taken without an error, and cut to 100 high.
    *stage.mover.borrow_mut() = Rc::new(move |w, a, r| {
        counted.set(counted.get() + 1);
        native::put(w, a, PixelRect { height: r.height.min(100), ..r })
    });
    let tall = away(0, 0, 50, 300);
    surface.show(tall);
    assert!(notes.borrow().len() == 1 && notes.borrow()[0].contains("Panel"));
    pump(1300);
    assert_eq!(notes.borrow().len(), 2);
    let settled = asked.get();
    pump(1300);
    surface.show(tall);
    assert_eq!((asked.get(), notes.borrow().len()), (settled, 2));
    // Another place is another matter.
    surface.show(PixelRect { height: 80, ..tall });
    assert_eq!(place(&surface), PixelRect { height: 80, ..tall });
    assert_eq!(notes.borrow().len(), 2);
}

/// Made minimized and never shown, so the user sees nothing of it.
#[test]
fn a_minimized_window_is_nowhere_on_the_screens() {
    let new = |style| {
        // SAFETY: a hidden window of a class Windows has, destroyed below.
        unsafe {
            let class = windows::core::w!("Static");
            CreateWindowExW(WS_EX_TOOLWINDOW, class, None, style, 0, 0, 0, 0, None, None, None, None).unwrap()
        }
    };
    let (minimized, here) = (new(WS_MINIMIZE), new(WINDOW_STYLE(0)));
    assert!(native::is_away(minimized) && !native::is_away(here));
    // SAFETY: made just now on this thread.
    unsafe {
        DestroyWindow(minimized).unwrap();
        DestroyWindow(here).unwrap();
    }
}

#[test]
fn a_thread_without_per_monitor_scaling_is_refused_with_the_reason() {
    aware(DPI_AWARENESS_CONTEXT_UNAWARE);
    let refused = WindowStage::new().err().unwrap();
    assert!(refused.to_string().contains("PerMonitorV2"));
}

#[test]
fn only_a_window_without_a_frame_is_taken_for_a_game() {
    for (style, framed) in [
        (0x14CF0000, true),  // an ordinary window
        (0x15C70000, true),  // Claude, maximized
        (0x15070000, true),  // Codex, maximized: no caption, but a sizing frame
        (0x94000000, false), // a borderless popup, as games and videos are
        (0x95000000, false), // the same, maximized
    ] {
        assert_eq!(has_frame(WINDOW_STYLE(style)), framed, "{style:x}");
    }
}

#[test]
fn a_click_on_the_island_or_the_menu_does_not_bring_fuse_to_the_front() {
    let (stage, ..) = stage();
    let click = |s: &ScreenSurface| {
        // SAFETY: a window of ours, on this thread.
        unsafe { SendMessageW(s.hwnd(), WM_MOUSEACTIVATE, None, Some(LPARAM((HTCLIENT | WM_LBUTTONDOWN << 16) as isize))) }.0
    };
    let (panel, tia) = (stage.make(black(), Layer::Panel).unwrap(), stage.make(black(), Layer::Tia).unwrap());
    assert_eq!(click(&tia), MA_NOACTIVATE as isize);
    assert_ne!(click(&panel), MA_NOACTIVATE as isize);
    panel.keep_app_in_front(true);
    assert_eq!(click(&panel), MA_NOACTIVATE as isize);
}

#[test]
fn borrowed_keys_are_given_back_and_a_taken_key_is_left_alone() {
    let (stage, ..) = stage();
    // F24 is on no keyboard, so nothing the user types is caught.
    let f24 = Key(VK_F24.0);
    let (none, both) = (HOT_KEY_MODIFIERS(0), MOD_CONTROL | MOD_ALT);
    let is_free = |held| {
        // SAFETY: given back at once.
        unsafe { RegisterHotKey(None, 1, held, f24.0 as u32).and_then(|()| UnregisterHotKey(None, 1)) }.is_ok()
    };
    let pressed = Rc::new(Cell::new(0));
    let watch = |also_held, taken: &mut dyn FnMut(Key, HOT_KEY_MODIFIERS)| {
        let pressed = pressed.clone();
        stage.watch_keys(KeyWatch { keys: &[f24], also_held, pressed: Rc::new(move |_| pressed.set(pressed.get() + 1)), taken }).unwrap()
    };
    let first = watch(none, &mut |_, _| panic!("nobody has it"));
    let mut taken = vec![];
    drop(watch(none, &mut |k, h| taken.push((k, h))));
    assert_eq!(taken, [(f24, none)]);
    assert!(!is_free(none));
    // SAFETY: what Windows posts for a hot key, to our own window.
    unsafe { SendMessageW(message_window(), WM_HOTKEY, Some(WPARAM(1)), None) };
    assert_eq!(pressed.get(), 1);
    drop(first);
    assert!(is_free(none));
    // With keys held to call Fuse: borrowed alone and with them, and both given back.
    let held = watch(both, &mut |_, _| panic!("nobody has it"));
    assert!(!is_free(none) && !is_free(both));
    drop(held);
    assert!(is_free(none) && is_free(both));
    drop(stage.watch_clicks_elsewhere(Rc::new(|| ())));
}

/// Two windows of one layer, of which the hindmost counts, and every layer there is.
#[test]
fn every_layer_stays_in_its_place_whichever_is_activated() {
    let (stage, ..) = stage();
    let all: Vec<_> = LAYERS.iter().chain(&LAYERS).map(|l| stage.make(black(), *l).unwrap()).collect();
    all.iter().for_each(|s| s.show(away(0, 0, 60, 60)));
    let check = || {
        for (front, back) in all.iter().flat_map(|f| all.iter().map(move |b| (f, b))).filter(|(f, b)| b.layer < f.layer) {
            assert!(native::is_in_front(front.hwnd(), back.hwnd()), "{:?} is in front of {:?}", back.layer, front.layer);
        }
    };
    check();
    for surface in &all {
        // SAFETY: only this thread's own active window changes; the user's keyboard stays where it is.
        unsafe { SetActiveWindow(surface.hwnd()) }.ok();
        check();
        pump(30);
        check();
    }
}

#[test]
fn a_wrong_order_is_put_right_at_once() {
    let (stage, ..) = stage();
    let (panel, tia) = (stage.make(black(), Layer::Panel).unwrap(), stage.make(black(), Layer::Tia).unwrap());
    [&panel, &tia].iter().for_each(|s| s.show(away(0, 0, 60, 60)));
    let raise = |w: HWND, after: HWND, quietly: bool| {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if quietly { SWP_NOSENDCHANGING } else { SWP_NOZORDER & SWP_NOMOVE };
        // SAFETY: windows of ours.
        unsafe { SetWindowPos(w, Some(after), 0, 0, 0, 0, flags) }.unwrap();
    };
    let is_right = || native::is_in_front(panel.hwnd(), tia.hwnd());
    // As becoming active does, and as a program that puts itself on top does.
    for after in [HWND_TOP, HWND_TOPMOST] {
        raise(tia.hwnd(), after, false);
        assert!(is_right());
    }
    // The panel sent behind the island: the island itself is told nothing.
    raise(panel.hwnd(), tia.hwnd(), false);
    assert!(!is_right());
    pump(30);
    assert!(is_right());
    // Raised without being asked first, which the island cannot refuse.
    raise(tia.hwnd(), HWND_TOPMOST, true);
    assert!(!is_right());
    pump(30);
    assert!(is_right());
}

#[test]
fn a_click_belongs_to_what_is_drawn_and_goes_through_what_is_not() {
    let (stage, ..) = stage();
    // Where no other test has a window.
    let (panel, tia) = (stage.make(black(), Layer::Panel).unwrap(), stage.make(black(), Layer::Tia).unwrap());
    let half = black().width(30.0).place(fuse_ui::Place::Start, fuse_ui::Place::Stretch);
    let clear = stage.make(layers([half]), Layer::Panel).unwrap();
    let scale = monitor_at(&stage.monitors(), away(3000, 3000, 1, 1).center()).scale;
    tia.show(away(3000, 3000, 200, 60));
    panel.show(away(3100, 3000, 100, 60));
    clear.show(away(3000, 3000, 80, 60));
    pump(30);
    let at = |x: f64| native::window_at(PixelPoint::new(-17000 + x as i32, -16970));
    assert_eq!(at(10.0 * scale), clear.hwnd());
    // Its clear half lets the click through to the island behind.
    assert_eq!(at(70.0), tia.hwnd());
    assert_eq!((at(90.0), at(150.0)), (tia.hwnd(), panel.hwnd()));
}

#[test]
fn closing_a_panel_from_the_keyboard_only_puts_it_away_and_leaving_it_is_told() {
    let (stage, ..) = stage();
    let panel = stage.make(black(), Layer::Panel).unwrap();
    let (left, put_away) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let count = left.clone();
    panel.on_deactivated(Rc::new(move || count.set(count.get() + 1)));
    let count = put_away.clone();
    panel.on_put_away(Rc::new(move || count.set(count.get() + 1)));
    panel.show(away(0, 0, 60, 60));
    // SAFETY: only this thread's own active window changes.
    unsafe { SetActiveWindow(panel.hwnd()) }.unwrap_or_default();
    assert!(panel.is_active() && panel.host().is_active());
    // SAFETY: a window of ours.
    unsafe { SendMessageW(panel.hwnd(), WM_CLOSE, None, None) };
    pump(1);
    assert!(!panel.is_visible() && !panel.is_active() && left.get() == 1 && put_away.get() == 1);
    // Hidden by Fuse itself, it was not put away.
    panel.show(away(0, 0, 60, 60));
    panel.hide();
    assert_eq!(put_away.get(), 1);
    panel.show(away(0, 0, 60, 60));
    assert!(panel.is_visible());
}
