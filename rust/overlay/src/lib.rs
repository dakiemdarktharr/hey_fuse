//! Everything Fuse shows: the island, Tia, marks on the screen, panels and the page editors. Port of `src/Fuse.Overlay`.

mod away;
mod board;
mod drawing;
mod front;
mod fuse_overlay;
mod ideas;
mod island;
mod layer;
mod mockups;
mod panels;
mod placement;
mod screen;
mod settings;
mod sounds;
mod stage;
mod terms;
mod tutorial;
mod web;
mod windows;

pub use fuse_overlay::{FuseOverlay, OpenPage, Setup, copy_text, ideas_window, open_settings};
pub use settings::{DeleteLog, SettingsWindow};

/// A page open in a browser, taken apart into parts, and compared with how the user wanted it.
pub mod live {
    pub use crate::mockups::live_check::{Checked, compare, compare_with_labels, overtaken, overtaken_with_labels, remember_changes, remember_labels, requested_labels};
    pub use crate::mockups::live_page::build;
}
/// Pages Claude draws, as pictures, and Fuse's own artwork for them.
pub mod page_picture {
    pub use crate::drawing::page_picture::{logo, mascot, render};
}
