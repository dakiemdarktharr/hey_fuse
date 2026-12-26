use std::cell::{Cell, RefCell};

use super::*;
use crate::testing::{ALT, CTRL, FakeWindows, WIN};

/// Hooks that are only counted, and a clock and user that do as told.
struct Fake {
    windows: RefCell<FakeWindows>,
    now: Cell<u32>,
    installs: Cell<u32>,
    removes: Cell<u32>,
    last_input: Cell<Option<u32>>,
    refuses: Cell<bool>,
    is_admin_in_front: Cell<bool>,
}

impl HookHost for Fake {
    fn install(&self) -> Result<(), String> {
        self.installs.update(|n| n + 1);
        if self.refuses.get() { Err("Access is denied.".into()) } else { Ok(()) }
    }
    fn remove(&self) {
        self.removes.update(|n| n + 1);
    }
    fn reset(&self) {
        self.windows.borrow_mut().reset();
    }
    fn last_input(&self) -> Option<u32> {
        self.last_input.get()
    }
    fn now(&self) -> u32 {
        self.now.get()
    }
    fn is_admin_in_front(&self) -> bool {
        self.is_admin_in_front.get()
    }
}

/// A keeper with its hooks in place.
struct Kept {
    host: Fake,
    keeper: HookKeeper,
}

impl Kept {
    fn at(now: u32) -> Self {
        let host = Fake {
            windows: RefCell::new(FakeWindows::new()),
            now: Cell::new(now),
            installs: Cell::default(),
            removes: Cell::default(),
            last_input: Cell::default(),
            refuses: Cell::default(),
            is_admin_in_front: Cell::default(),
        };
        let keeper = HookKeeper::new(Arc::default());
        assert!(!keeper.status.health(now).hooks_installed);
        assert_eq!(keeper.install(&host), Ok(()));
        Self { host, keeper }
    }
    fn new() -> Self {
        Self::at(10_000)
    }

    fn health(&self) -> ActivationHealth {
        self.keeper.status.health(self.host.now.get())
    }
    fn counts(&self) -> (u32, u32, u32) {
        (self.host.installs.get(), self.host.removes.get(), self.health().reinstalls)
    }
    fn seen(&self) {
        self.keeper.status.seen(self.host.now.get());
    }
    fn wait(&self, ms: u32) {
        self.host.now.update(|now| now.wrapping_add(ms));
    }
    /// The user did something just now.
    fn user_acts(&self) {
        self.host.last_input.set(Some(self.host.now.get().wrapping_sub(100)));
    }
    fn check(&mut self) {
        self.keeper.check_dropped(&self.host);
    }
    fn hold(&self) {
        self.host.windows.borrow_mut().press(&[CTRL, WIN, ALT]);
        assert!(self.is_active());
    }
    fn is_active(&self) -> bool {
        self.host.windows.borrow().machine.is_active()
    }
}

#[test]
fn an_administrators_window_in_front_is_reported_and_the_hooks_are_left_alone() {
    let mut kept = Kept::new();
    kept.hold();
    kept.seen();
    kept.host.is_admin_in_front.set(true);
    for _ in 0..3 {
        kept.wait(5000);
        kept.user_acts();
        kept.check();
    }
    assert_eq!(kept.counts(), (1, 0, 0));
    assert!(kept.health().hooks_installed && kept.health().admin_window_in_front);
    kept.host.windows.borrow().assert_events(&["Started", "Cancelled"]); // its releases may never reach us

    // Back to a normal window without any new input: what was typed before still says nothing about the hooks.
    kept.host.is_admin_in_front.set(false);
    kept.wait(5000);
    kept.check();
    assert!(!kept.health().admin_window_in_front);
    assert_eq!(kept.counts(), (1, 0, 0));

    // New input the hooks do not hear there does.
    kept.wait(5000);
    kept.user_acts();
    kept.check();
    assert_eq!(kept.counts(), (2, 1, 1));
}

#[test]
fn installed_hooks_report_when_they_last_heard_something() {
    let kept = Kept::new();
    let fresh = ActivationHealth { hooks_installed: true, last_event: None, reinstalls: 0, problem: None, admin_window_in_front: false };
    assert_eq!(kept.health(), fresh);
    kept.seen();
    kept.wait(3000);
    let ago = kept.health().last_event.unwrap().elapsed().unwrap().as_millis();
    assert!((2900..3500).contains(&ago), "{ago}");
}

#[test]
fn a_hook_dropped_while_the_user_kept_typing_is_put_back_and_counted() {
    let mut kept = Kept::new();
    kept.hold();
    // The hooks heard the user until now; then 5 s of input reached Windows but not them.
    kept.seen();
    kept.wait(5000);
    kept.host.last_input.set(Some(kept.host.now.get()));
    kept.check();

    assert_eq!(kept.counts(), (2, 1, 1));
    assert!(kept.health().hooks_installed);
    // The hold whose release may have been missed is over.
    assert!(!kept.is_active());
    kept.host.windows.borrow().assert_events(&["Started", "Cancelled"]);
}

#[test]
fn quiet_hooks_with_a_quiet_user_are_left_alone() {
    let mut kept = Kept::new();
    kept.seen();
    kept.host.last_input.set(Some(kept.host.now.get() + 500)); // within the margin: the same input on its way
    kept.wait(60_000);
    kept.check();
    kept.host.last_input.set(None); // Windows did not say
    kept.check();
    assert_eq!(kept.counts(), (1, 0, 0));
}

#[test]
fn the_tick_counter_may_wrap() {
    let mut kept = Kept::at(u32::MAX - 200);
    kept.seen();
    kept.wait(400);
    let ago = kept.health().last_event.unwrap().elapsed().unwrap().as_millis();
    assert!((300..900).contains(&ago), "{ago}");
    kept.host.last_input.set(Some(kept.host.now.get()));
    kept.check();
    assert_eq!(kept.counts(), (1, 0, 0));
    kept.wait(5000);
    kept.user_acts();
    kept.check();
    assert_eq!(kept.counts(), (2, 1, 1));
}

#[test]
fn restart_puts_the_hooks_back_and_leaves_the_machine_idle() {
    let kept = Kept::new();
    kept.hold();
    assert_eq!(kept.keeper.restart(&kept.host), Ok(()));
    assert!(!kept.is_active());
    assert!(kept.health().hooks_installed);
    assert_eq!(kept.health().reinstalls, 0); // asked for, not dropped

    // The keys still down are a fresh start once released.
    kept.host.windows.borrow_mut().release(&[ALT, WIN, CTRL]);
    kept.hold();
}

#[test]
fn a_refusal_is_reported_and_tried_again_by_the_watchdog() {
    let mut kept = Kept::new();
    kept.host.refuses.set(true);
    assert_eq!(kept.keeper.restart(&kept.host), Err("Access is denied.".into()));
    assert!(!kept.health().hooks_installed);
    assert_eq!(kept.health().problem.as_deref(), Some("Access is denied."));
    kept.check(); // still refused
    assert!(!kept.health().hooks_installed);

    kept.host.refuses.set(false);
    kept.check();
    assert!(kept.health().hooks_installed);
    assert_eq!(kept.health().problem, None);
}
