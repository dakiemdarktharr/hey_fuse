//! What happens when Fuse itself makes a mistake: it is written to the log, the user is told, and Fuse goes on.

use std::panic::{self, PanicHookInfo};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::log::Say;

/// Tells the user, from the UI thread. Set once there is something to tell them with.
type Tell = Box<dyn Fn() + Send + Sync>;
static TELL: OnceLock<(fuse_ui::Poster, Tell)> = OnceLock::new();

const SPAN: Duration = Duration::from_secs(10);

/// Showing the message can fail the same way as what it reports; then it must not feed itself.
#[derive(Default)]
struct Crashes(Vec<Instant>);

#[derive(Debug, PartialEq)]
enum What {
    Show,
    /// The first one that is not shown.
    LogFirst,
    /// So a different error among them is not lost.
    Log,
    Nothing,
}

impl Crashes {
    fn add(&mut self, now: Instant) -> What {
        self.0.retain(|at| now.duration_since(*at) <= SPAN);
        self.0.push(now);
        match self.0.len() {
            ..=3 => What::Show,
            4 => What::LogFirst,
            5..=20 => What::Log,
            _ => What::Nothing,
        }
    }
}

/// From now on every mistake is logged.
pub fn log_to(log: Say) {
    let crashes = Mutex::new(Crashes::default());
    panic::set_hook(Box::new(move |info| {
        let line = describe(info);
        let is_here = TELL.get().is_some_and(|(ui, _)| ui.is_here());
        // Jobs on other threads tell the user in their own words.
        if !is_here {
            return log(&line);
        }
        let what = crashes.lock().unwrap_or_else(|e| e.into_inner()).add(Instant::now());
        if what == What::LogFirst {
            log("Repeated errors; no longer showing them for 10 s.");
        }
        if what != What::Nothing {
            log(&line);
        }
        if what == What::Show
            && let Some((ui, tell)) = TELL.get()
        {
            // Later: whatever failed may be holding what telling needs.
            ui.post(tell);
        }
    }));
}

/// From now on the user is told too. Called on the UI thread.
pub fn tell_with(tell: impl Fn() + Send + Sync + 'static) {
    let _ = TELL.set((fuse_ui::Poster::here(), Box::new(tell)));
}

fn describe(info: &PanicHookInfo) -> String {
    let thread = std::thread::current();
    let place = info.location().map(ToString::to_string).unwrap_or_default();
    format!(
        "A mistake in Fuse, on {} at {place}: {}",
        thread.name().unwrap_or("a thread"),
        without_words(info.payload_as_str().unwrap_or("?"))
    )
}

/// What a panic says can end with the text it was about, and words from the screen stay out of the log.
fn without_words(said: &str) -> &str {
    said.split(['`', '"', '\n']).next().unwrap_or_default().trim_end()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_storm_of_errors_is_shown_three_times_and_logged_twenty() {
        let (start, mut crashes) = (Instant::now(), Crashes::default());
        let first: Vec<_> = (0..5).map(|_| crashes.add(start)).collect();
        assert_eq!(first, [What::Show, What::Show, What::Show, What::LogFirst, What::Log]);
        for _ in 5..20 {
            assert_eq!(crashes.add(start), What::Log);
        }
        assert_eq!(crashes.add(start), What::Nothing);
        assert_eq!(crashes.add(start + SPAN + Duration::from_millis(1)), What::Show);
    }

    #[test]
    fn the_log_gets_no_words_from_the_screen() {
        let said = "byte index 1 is not a char boundary; it is inside 'ế' (bytes 0..3) of `Tên khách hàng`";
        let kept = without_words(said);
        assert!(kept.starts_with("byte index 1") && !kept.contains("khách"), "{kept}");
        assert_eq!(
            without_words("index out of bounds: the len is 1 but the index is 2"),
            "index out of bounds: the len is 1 but the index is 2"
        );
        assert_eq!(without_words("bad value\n left: 1"), "bad value");
    }
}
