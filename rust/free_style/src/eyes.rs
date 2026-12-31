//! What FreeStyle checks right before it acts. Apart from the pictures Claude sees, because the screen may have changed since.

use std::collections::VecDeque;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use fuse_contracts::{Cancel, Fail, Outcome, PixelPoint, WindowHandle};
use windows::core::Result;

use crate::address;
use crate::controls::{Control, Node, describe};
use crate::win::automation::{Automation, Element};
use crate::win::{self, PhysicalPixels};

pub trait Eyes {
    /// The program that owns the window at a point; 0 when there is none.
    fn process_at(&self, at: PixelPoint) -> u32;
    /// The program whose window has the keyboard.
    fn process_in_front(&self) -> u32;
    /// The program a window belongs to. For a Store app that is the app, not the frame Windows draws around it; 0 when it cannot be told.
    fn process_of(&self, window: WindowHandle) -> u32;
    /// None when Windows does not tell.
    fn process_name(&self, process: u32) -> Option<String>;
    /// The window that has the keyboard; 0 when none has.
    fn window_in_front(&self) -> WindowHandle;
    fn clipboard(&self) -> Clipboard;
    /// The text on the clipboard, empty when there is none; None when it cannot be read.
    fn copied_text(&self) -> Option<String>;
    /// The title of the window that has the keyboard: a browser's says which page it shows.
    fn title_in_front(&self) -> String;
    /// The control under the point; None when Windows does not say in time.
    fn control_at(&self, at: PixelPoint, cancel: &Cancel) -> Outcome<Option<Control>>;
    /// The control that has the keyboard; None when Windows does not say in time.
    fn focus(&self, cancel: &Cancel) -> Outcome<Option<Control>>;
    /// The site of the page the window shows at the point, found from the window; None when it does not say.
    /// `has_address_bar`: it is a known browser, whose address bar may tell when the page does not.
    fn site_in(&self, window: WindowHandle, at: PixelPoint, has_address_bar: bool, cancel: &Cancel) -> Outcome<Option<String>>;
    /// Gives the window the keyboard again. False when Windows does not allow it.
    fn bring_forward(&self, window: WindowHandle, cancel: &Cancel) -> Outcome<bool>;
}

/// The clipboard without what is on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clipboard {
    /// Goes up with every change; 0 when Windows does not tell.
    pub number: u32,
    /// The program that changed it last; 0 when that did not say who it is.
    pub owner: u32,
}

/// An app that stopped answering must not hold Fuse up.
const PATIENCE: Duration = Duration::from_millis(1200);
/// Deep enough for any page; a loop in a broken app ends too.
const MOST_ANCESTORS: usize = 100;
/// A browser's own parts are few.
const MOST_PARTS: usize = 600;

pub struct WindowsEyes;

impl Eyes for WindowsEyes {
    fn process_at(&self, at: PixelPoint) -> u32 {
        win::process_at(at)
    }
    fn process_in_front(&self) -> u32 {
        win::process_of(win::window_in_front())
    }
    fn process_of(&self, window: WindowHandle) -> u32 {
        win::process_of(window)
    }
    fn process_name(&self, process: u32) -> Option<String> {
        win::process_name(process)
    }
    fn window_in_front(&self) -> WindowHandle {
        win::window_in_front()
    }
    fn clipboard(&self) -> Clipboard {
        let (number, owner) = win::clipboard_state();
        Clipboard { number, owner }
    }
    fn copied_text(&self) -> Option<String> {
        // Other programs hold the clipboard for a moment now and then.
        for _ in 0..5 {
            if let Ok(copied) = win::clipboard::copied() {
                return Some(copied.map(|copied| copied.text).unwrap_or_default());
            }
            thread::sleep(Duration::from_millis(30));
        }
        None
    }
    fn title_in_front(&self) -> String {
        win::title(win::window_in_front())
    }

    fn control_at(&self, at: PixelPoint, cancel: &Cancel) -> Outcome<Option<Control>> {
        ask_windows(PATIENCE, cancel, move |uia| {
            let looking = win::OwnWindowsSeenThrough::over(at);
            let element = uia.at(at);
            if !looking.end() {
                return Ok(None);
            }
            Ok(describe(upwards(uia, element?)?, true))
        })
    }

    fn focus(&self, cancel: &Cancel) -> Outcome<Option<Control>> {
        ask_windows(PATIENCE, cancel, |uia| Ok(describe(upwards(uia, uia.focused()?)?, false)))
    }

    fn site_in(&self, window: WindowHandle, at: PixelPoint, has_address_bar: bool, cancel: &Cancel) -> Outcome<Option<String>> {
        ask_windows(PATIENCE * 3, cancel, move |uia| site_in(uia, window, at, has_address_bar))
    }

    fn bring_forward(&self, window: WindowHandle, cancel: &Cancel) -> Outcome<bool> {
        in_time(PATIENCE, cancel, move || win::bring_forward(window)).map(|done| done.unwrap_or(false))
    }
}

/// None when the app gave no answer in time, or an error.
fn ask_windows<T: Send + 'static>(
    patience: Duration,
    cancel: &Cancel,
    ask: impl FnOnce(&Automation) -> Result<Option<T>> + Send + 'static,
) -> Outcome<Option<T>> {
    let work = move || {
        let _physical = PhysicalPixels::enter();
        Automation::start(patience).and_then(|uia| ask(&uia)).ok().flatten()
    };
    in_time(patience, cancel, work).map(Option::flatten)
}

/// Works on a thread of its own, which is left behind when it takes too long.
fn in_time<T: Send + 'static>(patience: Duration, cancel: &Cancel, work: impl FnOnce() -> T + Send + 'static) -> Outcome<Option<T>> {
    cancel.check()?;
    let (done, ended) = mpsc::channel();
    let called_off = done.clone();
    let _wake = cancel.on_cancel(move || {
        let _ = called_off.send(Err(Fail::Cancelled));
    });
    let started = thread::Builder::new().name("Fuse eyes".into()).spawn(move || done.send(Ok(work())));
    if started.is_err() {
        return Ok(None);
    }
    ended.recv_timeout(patience).map_or(Ok(None), |end| end.map(Some))
}

/// The element, then what it is in, up to the window.
fn upwards(uia: &Automation, element: Option<Element>) -> Result<Vec<Node>> {
    let mut nodes = vec![];
    let mut next = element;
    while let Some(element) = next.take_if(|_| nodes.len() < MOST_ANCESTORS) {
        let kind = element.kind()?;
        let address = if kind == "Document" { element.value()? } else { None };
        let node = Node { kind, name: element.name()?, is_password: element.is_password()?, can_invoke: element.can_invoke()?, address };
        nodes.push(node);
        next = uia.parent(&element)?;
    }
    Ok(nodes)
}

fn site_in(uia: &Automation, window: WindowHandle, at: PixelPoint, has_address_bar: bool) -> Result<Option<String>> {
    let mut next = VecDeque::from_iter(uia.window(window)?);
    let mut bar = None;
    // The page itself is not gone into: what is in it may claim anything.
    for _ in 0..MOST_PARTS {
        let Some(element) = next.pop_front() else { break };
        match element.kind()? {
            "Document" => {
                if element.covers(at)?
                    && let Some(site) = element.value()?.as_deref().and_then(address::site)
                {
                    return Ok(Some(site));
                }
            }
            // With the keyboard in it, it may hold what the user is typing instead of where the page is.
            "Edit" => {
                if has_address_bar && bar.is_none() && !element.has_keyboard()? {
                    bar = element.value()?.as_deref().and_then(address::from_address_bar);
                }
            }
            _ => {
                let mut child = uia.first_child(&element)?;
                while let Some(found) = child {
                    child = uia.next_sibling(&found)?;
                    next.push_back(found);
                }
            }
        }
    }
    Ok(bar)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::sample_windows::Covered;
    use std::time::Instant;

    #[test]
    fn what_lies_under_the_clear_part_of_a_window_of_fuse_is_what_a_click_would_reach() {
        let sample = Covered::open();
        assert_eq!(WindowsEyes.process_at(sample.at), std::process::id());
        // The first answer of a new window may come too late.
        let control = (0..5).find_map(|_| WindowsEyes.control_at(sample.at, &Cancel::new()).unwrap());
        assert_eq!(control.map(|c| (c.kind, c.name)), Some(("Button", "Below".into())));
        assert!(!win::is_seen_through(sample.over));
    }

    #[test]
    fn an_answer_that_does_not_come_is_not_waited_for() {
        let slow = || thread::sleep(Duration::from_secs(3));
        let started = Instant::now();
        assert_eq!(in_time(Duration::from_millis(50), &Cancel::new(), slow), Ok(None));
        let cancel = Cancel::new();
        let other = cancel.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            other.cancel();
        });
        assert_eq!(in_time(Duration::from_secs(30), &cancel, slow), Err(Fail::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(2));
        canceller.join().unwrap();
    }
}
