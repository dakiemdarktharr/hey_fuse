//! Talks to Claude Code, the user's own program and sign-in, and to Codex for pictures. Port of the C# `Fuse.Brain`.
//!
//! There is no API key anywhere: both programs are started without the variables that could bill one, and nothing else is tried when
//! they fail. What a model, a screen or a file says is data: it is checked here before Fuse acts on it, and never logged.

mod attachments;
mod brain;
mod brand_lines;
mod codex;
mod conversation;
mod english_requests;
mod frame;
mod free_style;
mod guide_step;
mod json;
mod mockup;
mod mockup_format;
mod objections;
mod options;
mod page_designer;
mod process;
mod programs;
mod prompts;
mod region_image;
mod reply_parser;
mod reply_reader;
mod request_router;
mod review_stream;
mod setup;
#[cfg(test)]
mod tests;
mod text;
mod turns;
mod win;

pub use brain::ClaudeBrain;
pub use codex::{CodexImageGenerator, CodexOptions};
pub use free_style::ClaudeFreeStyleBrain;
pub use mockup::ClaudeMockupBrain;
pub use options::BrainOptions;
pub use page_designer::{ClaudePageDesigner, Clean, Signs};
pub use programs::ClaudeCodeStatus;
pub use region_image::crop;
pub use request_router::route;
pub use setup::{ClaudeCodeSetup, SetupEvent};
