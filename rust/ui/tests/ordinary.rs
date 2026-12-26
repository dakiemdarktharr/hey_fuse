//! Ordinary windows, really made but never shown.

use std::cell::Cell;
use std::rc::Rc;

use fuse_contracts::PixelRect;
use fuse_ui::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn block(w: f64, h: f64) -> El {
    drawing(Size::new(w, h), |el, c| c.fill_rect(Rect::at(Point::default(), el.size()), Color::BLACK)).place(Place::Start, Place::Start)
}
fn ask(window: &Ordinary, message: u32, w: usize, l: isize) -> isize {
    // SAFETY: a window of this test; what `l` points at lives through the call.
    unsafe { SendMessageW(window.hwnd().unwrap(), message, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}
fn part(window: &Ordinary, x: i32, y: i32) -> u32 {
    let at = window.bounds().unwrap();
    ask(window, WM_NCHITTEST, 0, ((at.x + x) | ((at.y + y) << 16)) as isize) as u32
}

#[test]
fn its_edges_resize_it_its_top_moves_it_and_its_buttons_are_pressed() {
    let pressed = Rc::new(Cell::new(0));
    let count = pressed.clone();
    let button = block(20.0, 20.0).margin(edges(200.0, 20.0, 0.0, 0.0)).on_click(move || count.set(count.get() + 1));
    let frame = Frame { title: "Test".into(), caption: 50.0, border: Some(6.0), least: Size::new(200.0, 100.0) };
    let window = Ordinary::on_screen(layers([button]), frame).unwrap();
    window.place(PixelRect::new(100, 120, 600, 400), 2.0);
    assert_eq!(window.bounds(), Some(PixelRect::new(100, 120, 600, 400)));
    // All of it is Fuse's to draw on.
    assert_eq!(window.host().size(), Size::new(300.0, 200.0));

    assert_eq!(part(&window, 2, 2), HTTOPLEFT);
    assert_eq!(part(&window, 598, 200), HTRIGHT);
    assert_eq!(part(&window, 300, 397), HTBOTTOM);
    assert_eq!(part(&window, 100, 60), HTCAPTION);
    assert_eq!(part(&window, 410, 60), HTCLIENT, "a button in the bar is pressed, not dragged");
    assert_eq!(part(&window, 100, 200), HTCLIENT);

    let mut sizes = MINMAXINFO::default();
    ask(&window, WM_GETMINMAXINFO, 0, (&raw mut sizes) as isize);
    assert_eq!((sizes.ptMinTrackSize.x, sizes.ptMinTrackSize.y), (400, 200));

    ask(&window, WM_LBUTTONDOWN, 0, 410 | (60 << 16));
    ask(&window, WM_LBUTTONUP, 0, 410 | (60 << 16));
    assert_eq!(pressed.get(), 1);
}

#[test]
fn one_that_cannot_be_resized_has_no_edges_and_is_as_large_as_what_is_in_it() {
    let inside = block(300.0, 200.0);
    let window = Ordinary::on_screen(layers([inside.clone()]), Frame { caption: 40.0, ..Default::default() }).unwrap();
    window.place(PixelRect::new(50, 60, 10, 10), 1.5);
    window.keep_to_content();
    assert_eq!(window.bounds(), Some(PixelRect::new(50, 60, 450, 300)));
    assert_eq!(part(&window, 1, 200), HTCLIENT);
    inside.set_height(Some(220.0));
    window.host().lay_out();
    assert_eq!(window.bounds(), Some(PixelRect::new(50, 60, 450, 330)));
}

#[test]
fn on_a_screen_with_another_scale_it_keeps_its_size_in_units() {
    let window = Ordinary::on_screen(layers([]), Frame { border: Some(6.0), ..Default::default() }).unwrap();
    window.place(PixelRect::new(0, 0, 600, 400), 1.0);
    let there = RECT { left: 10, top: 20, right: 910, bottom: 620 };
    ask(&window, WM_DPICHANGED, 144 | (144 << 16), (&raw const there) as isize);
    assert_eq!((window.host().size(), window.scale()), (Size::new(600.0, 400.0), 1.5));
    assert_eq!(window.bounds(), Some(PixelRect::new(10, 20, 900, 600)));
}

#[test]
fn closing_is_told_once_and_the_window_may_go_with_it() {
    let window = Rc::new(std::cell::RefCell::new(None));
    let made = Ordinary::on_screen(layers([]), Frame::default()).unwrap();
    let hwnd = made.hwnd().unwrap();
    let (count, holder) = (Rc::new(Cell::new(0)), window.clone());
    let c = count.clone();
    made.on_closed(move || {
        c.set(c.get() + 1);
        holder.borrow_mut().take();
    });
    *window.borrow_mut() = Some(made);
    // From the taskbar or with Alt+F4.
    // SAFETY: a window of this test.
    unsafe {
        SendMessageW(hwnd, WM_CLOSE, None, None);
        assert!(!IsWindow(Some(hwnd)).as_bool());
    }
    assert_eq!(count.get(), 1);
}
