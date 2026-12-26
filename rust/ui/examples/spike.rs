//! Shows a small see-through window for a few seconds, animates it, and says what it costs.
use fuse_contracts::PixelRect;
use fuse_ui::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Notch(Cell<f64>);
impl Handler for Notch {
    fn message(&self, _: &Rc<Window>, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        None
    }
    fn paint(&self, c: &mut Canvas) {
        let r = rect(10.0, 0.0, 180.0 + self.0.get() * 200.0, 34.0 + self.0.get() * 150.0);
        c.fill_rounded(r, 12.0, Color::BLACK);
        let t = TextLayout::new(&TextSpec {
            text: "Adjust page · Ask · Terminology — Nâng tương phản".into(),
            font: Font { family: "Segoe UI".into(), size: 14.0, weight: 600, italic: false },
            runs: vec![Run { range: 0..11, color: Some(Color::rgb(255, 92, 0)), ..Default::default() }],
            max_width: r.w - 20.0,
            align: Align::Left,
            wrap: true,
            line_height: None,
            max_lines: None,
        });
        c.text(pt(20.0, 8.0), &t, Color::WHITE);
    }
}

fn main() {
    let _ = unsafe {
        windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    };
    let w = Window::new(WS_EX_NOACTIVATE).unwrap();
    let notch = Rc::new(Notch(Cell::new(0.0)));
    w.set_handler(notch.clone());
    w.place(PixelRect::new(300, 300, 420, 220), 1.0);
    w.flush().unwrap();
    let _ = unsafe { ShowWindow(w.hwnd(), SW_SHOWNOACTIVATE) };
    let started = Instant::now();
    let mut spent = Duration::ZERO;
    let mut frames = 0;
    while started.elapsed() < Duration::from_secs(4) {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        let t = started.elapsed().as_secs_f64();
        if t < 2.0 {
            notch.0.set((t * 3.0).sin().abs());
            let a = Instant::now();
            w.invalidate_all();
            w.flush().unwrap();
            spent += a.elapsed();
            frames += 1;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    println!("{frames} frames, {:.2} ms each", spent.as_secs_f64() * 1000.0 / frames as f64);
    println!("pid {}", std::process::id());
    std::thread::sleep(Duration::from_secs(3));
}
