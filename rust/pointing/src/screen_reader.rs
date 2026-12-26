//! Reads the app under the point through UI Automation. Only names and places are read, never what is typed into a field.

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use fuse_contracts::{Cancel, Fail, ForegroundApp, Outcome, PixelPoint, PixelRect, ScreenReader, Sink, UiElement, is_browser};

use crate::app_identity::{active_tool, identify};
use crate::tree_walk::{FoundControl, TreeWalk, is_read_only};
use crate::win::{self, PhysicalPixels};
use crate::window_stack::{TopWindow, WindowStack};
use crate::{distance, win::automation::explain};

#[cfg(test)]
mod tests;

/// Reads end sooner when everything is read. The first read of a heavy page can need more, so read once when the user starts holding
/// the keys.
pub const RECOMMENDED_BUDGET: Duration = Duration::from_millis(800);

const COULD_NOT_READ: &str = "Fuse couldn't read the window here. Try again.";

pub struct AutomationReader {
    /// Reads that came back incomplete, and why. For the log.
    diagnostic: Sink<String>,
}

impl AutomationReader {
    pub fn new(diagnostic: Sink<String>) -> Self {
        Self { diagnostic }
    }

    /// Reads one window of the stack, with the dialogs and menus that belong to it.
    fn read_window(
        &self,
        stack: WindowStack,
        window: &TopWindow,
        monitor: PixelRect,
        at: PixelPoint,
        budget: Duration,
        cancel: &Cancel,
    ) -> Outcome<(ForegroundApp, Vec<UiElement>)> {
        let main = stack.main_of(window).clone();
        let process = win::process_name(main.process);
        let family = stack.family(&main, monitor);
        let hosts_page = is_browser(&process) || main.class.starts_with("Chrome_WidgetWin");
        let walk = Arc::new(TreeWalk::new(stack, family, monitor, hosts_page));
        if !budget.is_zero() && !finishes_in(budget, cancel, &walk)? {
            (self.diagnostic)(format!("Reading {process} stopped after {} ms with part of its controls.", budget.as_millis()));
        }

        let found = walk.snapshot();
        for problem in &found.problems {
            (self.diagnostic)(format!("Reading {process}: {problem}"));
        }
        let app = identify(&process, &main.title, found.url.as_deref());
        let foreground = ForegroundApp {
            window: main.handle,
            process_name: process,
            window_title: main.title,
            app,
            active_tool: active_tool(app, &found.switched_on),
            page: found.web_page(),
        };
        Ok((foreground, order(found.controls, at)))
    }
}

impl ScreenReader for AutomationReader {
    fn read(&self, at: PixelPoint, budget: Duration, cancel: &Cancel) -> Outcome<(ForegroundApp, Vec<UiElement>)> {
        if budget.is_zero() {
            return Err(Fail::new(COULD_NOT_READ, "The time to read the screen in must be more than nothing"));
        }
        cancel.check()?;
        let started = Instant::now();
        let (stack, monitor) = {
            let _physical = PhysicalPixels::enter().map_err(|why| Fail::new(COULD_NOT_READ, why))?;
            let monitor = win::monitor_at(at)
                .ok_or_else(|| Fail::new(COULD_NOT_READ, format!("Windows did not report a monitor at {},{}", at.x, at.y)))?;
            (WindowStack::read(std::process::id()), monitor)
        };
        let Some(window) = stack.at(at).cloned() else { return Ok(Default::default()) };
        self.read_window(stack, &window, monitor, at, budget.saturating_sub(started.elapsed()), cancel)
    }
}

/// Walks on a thread of its own: an app that stopped responding can hold it until UI Automation's own timeout. False when the time was
/// up first; the walk then ends by itself, and what it found until now can be used.
fn finishes_in(budget: Duration, cancel: &Cancel, walk: &Arc<TreeWalk>) -> Outcome<bool> {
    let (done, ended) = mpsc::channel();
    let stop = cancel.child();
    let called_off = done.clone();
    let _wake = cancel.on_cancel(move || {
        let _ = called_off.send(Err(Fail::Cancelled));
    });
    let (walk, stop_walking) = (walk.clone(), stop.clone());
    let work = move || {
        let _physical = PhysicalPixels::enter()?;
        walk.run(budget, &stop_walking).map_err(|e| explain(&e))
    };
    let thread = thread::Builder::new().name("Fuse screen reader".into());
    let started = thread.spawn(move || done.send(work().map_err(|why| Fail::new(COULD_NOT_READ, why))));
    started.map_err(|e| Fail::new(COULD_NOT_READ, e.to_string()))?;
    let end = ended.recv_timeout(budget);
    stop.cancel();
    // The channel only closes without a word when the walk broke down.
    end.map_or(Ok(false), |end| end.map(|()| true))
}

/// What matters most comes first, because the model is given only the start of a long list: open menus and dialogs, then controls near
/// the pointer, then text.
fn order(mut controls: Vec<FoundControl>, at: PixelPoint) -> Vec<UiElement> {
    controls.sort_by(|a, b| {
        let place = |c: &FoundControl| (is_read_only(c.kind), c.window);
        place(a).cmp(&place(b)).then_with(|| distance(a.bounds, at).total_cmp(&distance(b.bounds, at)))
    });
    let numbered = (1..).zip(controls);
    numbered.map(|(id, c)| UiElement { id, kind: c.kind.into(), name: c.name, bounds: c.bounds }).collect()
}
