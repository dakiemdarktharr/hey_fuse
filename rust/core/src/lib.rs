//! The part of Fuse that touches Windows directly: the keys that call it, captures of the screen, and the settings file.
//! Port of the C# module `src/Fuse.Core`.

mod activation;
mod activation_machine;
mod hook_keeper;
mod image_sizing;
mod input_watch;
mod keys;
mod lasso;
mod restart_request;
mod screen_capture;
mod settings_file;
mod win;
mod window_capture;

#[cfg(test)]
mod testing;

pub use activation::HookedActivation;
pub use hook_keeper::ActivationHealth;
pub use screen_capture::DesktopCapture;
pub use settings_file::SettingsFile;
