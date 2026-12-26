//! Changes the user's open design in PowerPoint, Blender or Figma, one visible step at a time, and takes it all back.
//! Port of the C# module `src/Fuse.Editing`.

mod actions;
mod app_setup;
mod blender;
mod bridged;
mod figma;
mod picture_shelf;
mod power_point;
mod turns;
mod win;

#[cfg(test)]
mod testing;

pub use app_setup::{AppSetup, SetupGuide, show_in_folder};
pub use blender::BlenderEditor;
pub use figma::FigmaEditor;
pub use picture_shelf::PictureShelf;
pub use power_point::PowerPointEditor;
