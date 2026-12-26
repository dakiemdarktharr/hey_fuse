//! What Fuse's modules say to each other. The same contracts as `src/Fuse.Contracts`, with three rules of their own:
//!
//! * Nothing here is async. Work that takes time runs on a thread of the caller's and takes a [`Cancel`]; answers that come in parts
//!   go to a callback as they arrive.
//! * Every failure is a [`Fail`]: cancelled, or a sentence for the user with a detail for the log.
//! * What a module tells the app unasked goes to one [`Sink`] of an event type, given to it when it is made.

mod activation;
mod brain;
mod cancel;
mod design;
mod editing;
mod free_style;
mod geometry;
mod mockup;
mod overlay;
mod page_design;
mod screen;
mod settings;
mod voice;

pub use activation::*;
pub use brain::*;
pub use cancel::*;
pub use design::*;
pub use editing::*;
pub use free_style::*;
pub use geometry::*;
pub use mockup::*;
pub use overlay::*;
pub use page_design::*;
pub use screen::*;
pub use settings::*;
pub use voice::*;

use std::sync::Arc;

/// Where a module's events go. It may be called on any thread and returns quickly.
pub type Sink<T> = Arc<dyn Fn(T) + Send + Sync>;

/// The bytes of a PNG file, shared and never copied.
pub type Png = Arc<[u8]>;
