//! FreeStyle: Fuse works in the user's design app with the real mouse and keyboard, one look at the screen at a time.
//! Port of the C# module `src/Fuse.FreeStyle`.

mod address;
mod controls;
mod eyes;
mod gate;
mod hand;
mod keys;
mod lines;
mod runner;
mod takeover;
mod text;
mod win;

pub use runner::{Ask, FreeStyleEnd, FreeStyleJob, FreeStyleResult, FreeStyleRunner, Say};
