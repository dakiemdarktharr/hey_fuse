#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod brand_memory;
mod claude_connection;
mod commands;
mod conductor;
mod crash;
mod diagnostics;
mod ears;
mod edition;
#[cfg(test)]
mod fakes;
mod health;
mod jobs;
mod launch_conductor;
mod log;
mod page_adjuster;
mod page_studio;
mod sample;
mod skill_log;
mod start;
#[cfg(test)]
mod testing;
mod updater;
mod usage;
mod voice_models;
mod win;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use fuse_contracts::Fail;
use velopack::VelopackApp;

use crate::log::{Log, Say};
use crate::win::single::{Instance, is_another_running};

/// A second Fuse signals the first one by this name. The C# version has the same.
const INSTANCE: &str = "Fuse.Designer.Open";

fn main() {
    let log = Arc::new(Log::new(win::data_folder().join("log.txt")));
    let say: Say = {
        let log = log.clone();
        Arc::new(move |line| log.write(line))
    };
    crash::log_to(say.clone());
    updater::log_to(say.clone());
    // Before anything else: when the installer or the updater starts Fuse to run a hook, this does it and exits.
    VelopackApp::build().on_before_uninstall_fast_callback(|_| drop(win::registry::do_not_start_with_windows())).run();
    let ui = say.clone();
    fuse_ui::log_to(move |line| ui(line));

    let blocked = |why: &str| {
        say(why);
        win::message("Another program is keeping Fuse from starting. Restart Windows, then open Fuse again.");
    };
    let name = if win::trial_folder().is_some() { format!("{INSTANCE}.Trial") } else { INSTANCE.into() };
    let instance = match Instance::new(&name) {
        Ok(instance) => instance,
        Err(e) => return blocked(&format!("Fuse did not start: its start signal could not be made: {e}")),
    };
    if !instance.is_first {
        instance.call_first();
        if !is_another_running() {
            blocked("Fuse did not start: another program holds its start signal.");
        }
        return;
    }
    // What it was is in the log by then.
    let ran = catch_unwind(AssertUnwindSafe(|| app::run(log, say.clone(), &instance)));
    match ran {
        Ok(Ok(usage)) => {
            // Sending can take a second, and a Fuse opened meanwhile has to start instead of calling this one.
            instance.give_up();
            usage.close();
        }
        Ok(Err(e)) => {
            say(&format!("Fuse did not start: {e}"));
            let message = if let Fail::Because { message, .. } = &e { message } else { "Fuse did not start. Open it again." };
            win::message(message);
        }
        Err(_) => win::message("Fuse stopped because of a mistake in it. Open it again; if this keeps happening, send its log."),
    }
    win::leave();
}
