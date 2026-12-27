use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fuse_contracts::*;
use fuse_overlay::live::{self, Checked};

use crate::jobs::both;
use crate::log::Say;
use crate::usage::Track;

pub const SAYS_NOTHING: &str = "This window doesn't tell Windows what is in it, so Fuse can't take it apart.";
const MOST_COPIED: usize = 8;
/// Longer than for a question: here every part counts, and nothing else is waited for.
const PAGE_BUDGET: Duration = Duration::from_millis(1500);

/// What the user copied for their own AI: the page before, and as they want it.
struct Copied {
    before: Mockup,
    wanted: Mockup,
}

pub struct Setup {
    pub overlay: Arc<dyn Overlay>,
    pub reader: Arc<dyn ScreenReader>,
    pub capture: Arc<dyn ScreenCapture>,
    /// The window the user works in, 0 when there is none.
    pub window: Arc<dyn Fn() -> WindowHandle + Send + Sync>,
    pub bounds: Arc<dyn Fn() -> Option<PixelRect> + Send + Sync>,
    pub log: Say,
    pub track: Track,
    /// Said of a window that cannot be taken apart: why, and what to do instead.
    pub no_parts: String,
}

/// The page in front, at once as parts to drag, without any AI. When the user copied changes of this same page before, it also says which
/// of them their AI has made, with what is left pinned on the page.
pub struct PageAdjuster {
    with: Setup,
    /// Not yet seen done.
    copied: Mutex<Vec<Arc<Copied>>>,
}

impl PageAdjuster {
    pub fn new(with: Setup) -> Self {
        Self { with, copied: Mutex::default() }
    }

    /// The user copied changes in the editor.
    pub fn copied(&self, before: Mockup, wanted: Mockup) {
        let mut copied = self.copied.lock().unwrap();
        // The same editor copied again: the newer wish counts.
        copied.retain(|c| c.before != before);
        copied.push(Arc::new(Copied { before, wanted }));
        if copied.len() > MOST_COPIED {
            copied.remove(0);
        }
    }

    pub fn adjust(&self, cancel: &Cancel) -> Outcome<()> {
        let window = (self.with.window)();
        let Some(bounds) = (self.with.bounds)() else {
            self.with.overlay.show_error("No window is open to adjust. Open your page, then try again.");
            return Ok(());
        };
        let started = Instant::now();
        let mut parts = 0;
        let end = self.take_apart(window, bounds, started, &mut parts, cancel);
        let outcome = match &end {
            Ok(outcome) => outcome,
            Err(Fail::Cancelled) => "cancelled",
            Err(_) => "failed",
        };
        (self.with.track)("adjust", &[("parts", parts.into()), ("ms", started.into()), ("outcome", outcome.into())]);
        end.map(|_| ())
    }

    fn take_apart(
        &self,
        window: WindowHandle,
        bounds: PixelRect,
        started: Instant,
        parts: &mut usize,
        cancel: &Cancel,
    ) -> Outcome<&'static str> {
        let with = &self.with;
        let (shot, read) = both(|| with.capture.capture_window(window, cancel), || with.reader.read(bounds.center(), PAGE_BUDGET, cancel));
        let (shot, (app, elements)) = (shot?, read?);
        if window != 0 && app.window != window {
            with.overlay.show_error("Another window lies over your page. Move it away, then try again.");
            return Ok("covered");
        }
        let page = live::build(&shot, &app, &elements).map_err(|e| Fail::new("Fuse couldn't take the page apart. Try again.", e))?;
        let Some(page) = page else {
            with.overlay.show_error(&with.no_parts);
            return Ok("no_parts");
        };
        *parts = page.elements.len();
        let copied = self.copied.lock().unwrap().clone();
        let checks: Vec<(Arc<Copied>, Checked)> =
            copied.into_iter().filter_map(|c| live::compare(&c.before, &c.wanted, &page).map(|result| (c, result))).collect();
        cancel.check()?;
        let landed: usize = checks.iter().map(|(_, c)| c.landed).sum();
        let wanted: usize = checks.iter().map(|(_, c)| c.wanted).sum();
        // Notes are judged by the user, once; what is measured stays until it is there.
        let is_done = |c: &Checked| c.landed == c.wanted && c.left.iter().all(|l| l.severity != FlawSeverity::Critical);
        self.copied.lock().unwrap().retain(|c| !checks.iter().any(|(done, result)| Arc::ptr_eq(c, done) && is_done(result)));
        let is_checked = !checks.is_empty();
        let left: Vec<DesignFlaw> = checks.into_iter().flat_map(|(_, c)| c.left).collect();
        let say = match is_checked {
            false => None,
            true if landed == wanted && left.is_empty() => Some("Every change is there.".to_owned()),
            true => Some(format!("{landed} of {wanted} changes are there.")),
        };
        with.overlay.show_mockup(page, left, say.as_deref());
        let landed = if is_checked { format!(", {landed} of {wanted} changes landed") } else { String::new() };
        (with.log)(&format!("Page taken apart: {parts} parts in {} ms{landed}.", started.elapsed().as_millis()));
        Ok("ok")
    }
}

/// What was done in an editor that closed, as counts.
pub fn count_session(track: &Track, m: &MockupSession) {
    track(
        "editor_closed",
        &[
            ("moves", m.moves.into()),
            ("resizes", m.resizes.into()),
            ("retypes", m.retypes.into()),
            ("motions", m.motions_set.into()),
            ("notes", m.notes.into()),
            ("pins_done", m.pins_done.into()),
            ("copies_for_ai", m.copies.into()),
            ("open_s", (m.open.as_secs() as u32).into()),
        ],
    );
}
