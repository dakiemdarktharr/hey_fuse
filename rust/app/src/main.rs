#![cfg_attr(not(test), windows_subsystem = "windows")]

mod brand_memory;
mod claude_connection;
mod commands;
mod conductor;
mod diagnostics;
mod ears;
mod edition;
#[cfg(test)]
mod fakes;
mod jobs;
mod launch_conductor;
mod log;
mod page_adjuster;
mod page_studio;
mod sample;
mod skill_log;
#[cfg(test)]
mod testing;
mod updater;
mod usage;
mod voice_models;
mod win;

fn main() {}
