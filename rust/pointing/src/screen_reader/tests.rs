use std::sync::Mutex;

use super::*;
use crate::win::sample_window::SampleWindow;

const ANYWHERE: PixelRect = PixelRect::new(-40000, -40000, 80000, 80000);

struct Reading {
    app: ForegroundApp,
    elements: Vec<UiElement>,
    said: Vec<String>,
}

fn read(sample: &SampleWindow, budget_ms: u64) -> Reading {
    let said = Arc::new(Mutex::new(vec![]));
    let log = said.clone();
    let reader = AutomationReader::new(Arc::new(move |text| log.lock().unwrap().push(text)));
    let window = sample.described.clone();
    let stack = WindowStack::new(vec![window.clone()], |_| 0);
    let (app, elements) =
        reader.read_window(stack, &window, ANYWHERE, window.bounds.center(), Duration::from_millis(budget_ms), &Cancel::new()).unwrap();
    let said = said.lock().unwrap().clone();
    Reading { app, elements, said }
}

#[test]
fn lists_named_controls_once_without_what_was_typed() {
    let sample = SampleWindow::open();
    let Reading { app, elements, said } = read(&sample, 10_000);
    assert_eq!(app.window, sample.described.handle, "{said:?}");
    let count = |kind: &str, name: &str| elements.iter().filter(|e| e.kind == kind && e.name == name).count();
    assert_eq!(count("Button", "Save"), 1, "{elements:?} {said:?}");
    assert_eq!(count("Text", "Save"), 0);
    assert_eq!(count("Edit", "Notes"), 1, "{elements:?}");
    assert_eq!(count("Tab", "Insert"), 1, "{elements:?}");
    assert!(elements.iter().all(|e| !e.name.is_empty() && e.name != "Hidden" && !e.name.contains("secret")), "{elements:?}");
    let window = sample.described.bounds;
    assert!(elements.iter().all(|e| e.bounds.intersect(window) == Some(e.bounds)), "{elements:?}");
}

#[test]
fn an_app_that_hangs_does_not_stall_the_answer() {
    let sample = SampleWindow::open();
    let thaw = sample.freeze();
    let started = Instant::now();
    let Reading { app, said, .. } = read(&sample, 300);
    let took = started.elapsed();
    // Left frozen, the window's thread never ends and a failure here hangs the whole run.
    drop(thaw);
    assert!(took < Duration::from_millis(1500), "{took:?}");
    assert_eq!(app.window, sample.described.handle);
    assert!(said.iter().any(|s| s.contains("stopped after ")), "{said:?}");
}

#[test]
fn cancelling_ends_a_read_before_and_while_it_waits() {
    let reader = AutomationReader::new(Arc::new(|_| {}));
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(reader.read(PixelPoint::new(0, 0), Duration::from_secs(1), &cancel), Err(Fail::Cancelled));

    let sample = SampleWindow::open();
    let thaw = sample.freeze();
    let (cancel, window) = (Cancel::new(), sample.described.clone());
    let other = cancel.clone();
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        other.cancel();
    });
    let started = Instant::now();
    let stack = WindowStack::new(vec![window.clone()], |_| 0);
    // Windows goes on with a read nobody waits for until its time is up, and other tests in this process would wait for that.
    let end = reader.read_window(stack, &window, ANYWHERE, PixelPoint::new(0, 0), Duration::from_secs(3), &cancel);
    drop(thaw);
    canceller.join().unwrap();
    assert_eq!(end, Err(Fail::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn no_time_at_all_is_a_mistake_of_the_caller() {
    let reader = AutomationReader::new(Arc::new(|_| {}));
    let end = reader.read(PixelPoint::new(0, 0), Duration::ZERO, &Cancel::new());
    assert!(matches!(end, Err(Fail::Because { .. })));
}

#[test]
fn menus_come_first_then_controls_by_distance_then_text() {
    let control = |window, kind, name: &str, x, y| FoundControl { window, kind, name: name.into(), bounds: PixelRect::new(x, y, 10, 10) };
    let found = vec![
        control(1, "Text", "Title", 100, 100),
        control(1, "Button", "Far", 900, 900),
        control(1, "Button", "Near", 110, 110),
        control(0, "MenuItem", "Copy", 1500, 900),
    ];
    let ordered = order(found, PixelPoint::new(100, 100));
    let listed: Vec<_> = ordered.iter().map(|e| (e.id, e.name.as_str())).collect();
    assert_eq!(listed, [(1, "Copy"), (2, "Near"), (3, "Far"), (4, "Title")]);
}
