//! Fuse's own small window layer: see-through windows, drawing, words, layout and input. Everything here lives on one thread.

mod clipboard;
mod element;
mod events;
mod geometry;
mod host;
mod input;
mod layout;
mod ordinary;
mod outline;
mod paint;
mod pictures;
mod text;
mod timing;
mod window;

pub use clipboard::*;
pub use element::*;
pub use events::*;
pub use geometry::*;
pub use host::*;
pub use input::*;
pub use layout::*;
pub use ordinary::*;
pub use paint::*;
pub use pictures::is_damaged;
pub use text::*;
pub use timing::*;
pub use window::*;

use std::sync::OnceLock;

type Log = Box<dyn Fn(&str) + Send + Sync>;
static LOG: OnceLock<Log> = OnceLock::new();

/// Where lines for the log go. Set once, by the app.
pub fn log_to(log: impl Fn(&str) + Send + Sync + 'static) {
    let _ = LOG.set(Box::new(log));
}

pub(crate) fn note(line: String) {
    if let Some(log) = LOG.get() {
        log(&line);
    }
}
