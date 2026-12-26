//! Installs the hooks, puts them back when Windows drops them, and counts it.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

#[cfg(test)]
mod tests;

/// Input this much newer than the last event the hooks saw means Windows dropped them.
const SILENCE_MS: i32 = 1000;

/// How the keyboard and mouse hooks are doing, for the diagnostics panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivationHealth {
    /// False when Windows refused them or they were dropped and could not be put back.
    pub hooks_installed: bool,
    /// When the hooks last saw any key or mouse event; None before the first.
    pub last_event: Option<SystemTime>,
    /// How often the hooks had to be put back since Fuse started, because Windows had dropped them.
    pub reinstalls: u32,
    /// Why they are not installed, for the log; None when they are.
    pub problem: Option<String>,
    /// The window in front runs as administrator and Fuse does not, as of the last check (every 5 s). Windows then keeps its keys
    /// from Fuse, so the shortcuts do nothing until another window is in front. Nothing is broken.
    pub admin_window_in_front: bool,
}

/// What the hook thread writes and any thread may read. Ticks are milliseconds like `GetTickCount`, which wraps.
#[derive(Default)]
pub struct HookStatus {
    installed: AtomicBool,
    last_seen: AtomicU32,
    has_seen_any: AtomicBool,
    reinstalls: AtomicU32,
    admin_in_front: AtomicBool,
    problem: Mutex<Option<String>>,
}

impl HookStatus {
    /// Called by both hooks for every event. Kept tiny: hooks must answer fast.
    pub fn seen(&self, now: u32) {
        self.last_seen.store(now, Relaxed);
        self.has_seen_any.store(true, Relaxed);
    }

    pub fn health(&self, now: u32) -> ActivationHealth {
        let ago = Duration::from_millis(now.wrapping_sub(self.last_seen.load(Relaxed)).into());
        ActivationHealth {
            hooks_installed: self.installed.load(Relaxed),
            last_event: self.has_seen_any.load(Relaxed).then(|| SystemTime::now() - ago),
            reinstalls: self.reinstalls.load(Relaxed),
            problem: self.problem.lock().unwrap().clone(),
            admin_window_in_front: self.admin_in_front.load(Relaxed),
        }
    }

    fn set(&self, installed: bool, problem: Option<String>) {
        self.installed.store(installed, Relaxed);
        *self.problem.lock().unwrap() = problem;
    }
}

/// What the keeper needs from Windows and the hook thread.
pub trait HookHost {
    /// Installs both hooks. The error says why Windows refuses.
    fn install(&self) -> Result<(), String>;
    /// Removes whatever is installed.
    fn remove(&self);
    /// Forgets the state machine's keys, since events were missed.
    fn reset(&self);
    /// Tick of the user's last input as Windows saw it, or None when Windows does not say.
    fn last_input(&self) -> Option<u32>;
    fn now(&self) -> u32;
    /// Whether the window in front is one whose input Windows keeps from us.
    fn is_admin_in_front(&self) -> bool;
}

/// Runs on the hook thread only.
pub struct HookKeeper {
    status: Arc<HookStatus>,
    /// Input up to this tick went to an administrator's window, so not hearing it says nothing about the hooks.
    excused: Option<u32>,
}

impl HookKeeper {
    pub fn new(status: Arc<HookStatus>) -> Self {
        Self { status, excused: None }
    }

    /// When Windows refuses, the hooks are left marked as not installed.
    pub fn install(&self, host: &impl HookHost) -> Result<(), String> {
        let installed = host.install();
        match &installed {
            Ok(()) => {
                self.status.last_seen.store(host.now(), Relaxed);
                self.status.set(true, None);
            }
            Err(why) => self.remove(host, Some(why.clone())),
        }
        installed
    }

    /// `problem` says why, when it was not asked for.
    pub fn remove(&self, host: &impl HookHost, problem: Option<String>) {
        host.remove();
        self.status.set(false, problem);
    }

    /// The watchdog: puts the hooks back when the user typed or moved the mouse and they did not hear it.
    pub fn check_dropped(&mut self, host: &impl HookHost) {
        let is_in_front = host.is_admin_in_front();
        let was_in_front = self.status.admin_in_front.swap(is_in_front, Relaxed);
        if self.status.installed.load(Relaxed) {
            let input = host.last_input();
            if is_in_front {
                // Putting the hooks back would not help. Releases may be missed from here on, so nothing stays held.
                if !was_in_front {
                    host.reset();
                }
                self.excused = input;
                return;
            }
            let Some(input) = input else { return };
            if !is_long_after(input, self.status.last_seen.load(Relaxed)) {
                self.excused = None; // heard again; an old tick would look new once the counter wraps
                return;
            }
            if self.excused.is_some_and(|excused| !is_long_after(input, excused)) {
                return;
            }
            self.status.reinstalls.fetch_add(1, Relaxed);
        }
        // A refusal is kept in the status; the next watchdog tick tries again.
        let _ = self.restart(host);
    }

    /// Takes the hooks off and puts them back, as the diagnostics panel asks.
    pub fn restart(&self, host: &impl HookHost) -> Result<(), String> {
        host.remove();
        host.reset();
        self.install(host)
    }
}

/// The tick counter wraps every 49 days, so ticks are compared by their distance.
fn is_long_after(tick: u32, other: u32) -> bool {
    tick.wrapping_sub(other).cast_signed() >= SILENCE_MS
}
