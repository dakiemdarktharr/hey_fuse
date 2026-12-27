//! Walks the user from no Claude Code to a signed-in one, one stage at a time in the overlay's panel. Every failure shows what went
//! wrong and a Retry; Later closes the panel and stops what was running.

use std::sync::{Arc, Mutex, Weak};

use fuse_brain::{ClaudeCodeSetup, ClaudeCodeStatus};
use fuse_contracts::{Cancel, ClaudeSetup, ClaudeSetupAction, ClaudeSetupStage, Fail, Outcome, Overlay};

use crate::jobs::Turn;
use crate::log::Say;
use crate::usage::Track;

/// What the panel needs from Claude Code: [`ClaudeCodeSetup`] in the app, a stand-in in tests.
pub trait Connect: Send + Sync {
    fn check(&self, cancel: &Cancel) -> Outcome<ClaudeCodeStatus>;
    fn install(&self, cancel: &Cancel, progress: &mut dyn FnMut(f64)) -> Outcome<ClaudeCodeStatus>;
    fn sign_in(&self, cancel: &Cancel) -> Outcome<ClaudeCodeStatus>;
}

impl Connect for ClaudeCodeSetup {
    fn check(&self, cancel: &Cancel) -> Outcome<ClaudeCodeStatus> {
        self.check(cancel)
    }
    fn install(&self, cancel: &Cancel, progress: &mut dyn FnMut(f64)) -> Outcome<ClaudeCodeStatus> {
        self.install(cancel, progress)
    }
    fn sign_in(&self, cancel: &Cancel) -> Outcome<ClaudeCodeStatus> {
        self.sign_in(cancel)
    }
}

/// What the rest of Fuse is told.
pub struct Outside {
    pub log: Say,
    pub track: Track,
    /// Claude Code is found and signed in.
    pub ready: Box<dyn Fn(&ClaudeCodeStatus) + Send + Sync>,
    /// The panel is done with: Claude Code is ready, or the user chose Later.
    pub finished: Box<dyn Fn() + Send + Sync>,
}

pub struct ClaudeConnection {
    me: Weak<Self>,
    overlay: Arc<dyn Overlay>,
    setup: Arc<dyn Connect>,
    outside: Outside,
    turn: Turn,
    status: Mutex<Option<ClaudeCodeStatus>>,
}

fn at(stage: ClaudeSetupStage) -> ClaudeSetup {
    ClaudeSetup { stage, done: None, problem: None, version: None }
}

impl ClaudeConnection {
    pub fn new(overlay: Arc<dyn Overlay>, setup: Arc<dyn Connect>, outside: Outside) -> Arc<Self> {
        Arc::new_cyclic(|me| Self { me: me.clone(), overlay, setup, outside, turn: Turn::default(), status: Mutex::default() })
    }

    /// The last status seen, for diagnostics; None before the first check.
    pub fn status(&self) -> Option<ClaudeCodeStatus> {
        self.status.lock().unwrap().clone()
    }

    /// Checks and shows the stage that needs doing; when nothing does and it is to be quiet, shows nothing.
    pub fn open(&self, quiet_if_ready: bool) {
        self.run(move |me, cancel| {
            if !quiet_if_ready {
                me.show(at(ClaudeSetupStage::Checking));
            }
            let status = me.setup.check(cancel)?;
            me.tell(status, quiet_if_ready);
            Ok(())
        });
    }

    /// A button in the panel.
    pub fn choose(&self, action: ClaudeSetupAction) {
        (self.outside.track)("claude_setup_action", &[("action", crate::usage::Fact::name(&action))]);
        match action {
            ClaudeSetupAction::Install => self.run(|me, cancel| {
                let installing = |done| ClaudeSetup { done: Some(done), ..at(ClaudeSetupStage::Installing) };
                me.show(installing(0.0));
                let status = me.setup.install(cancel, &mut |done| {
                    // The panel refuses any other share.
                    if (0.0..=1.0).contains(&done) {
                        me.show(installing(done));
                    }
                })?;
                me.tell(status, false);
                Ok(())
            }),
            ClaudeSetupAction::SignIn => self.run(|me, cancel| {
                me.show(at(ClaudeSetupStage::SigningIn));
                let status = me.setup.sign_in(cancel)?;
                me.tell(status, false);
                Ok(())
            }),
            ClaudeSetupAction::Retry => self.open(false),
            ClaudeSetupAction::Later => {
                self.turn.cancel();
                self.overlay.show_claude_setup(None);
                (self.outside.finished)();
            }
        }
    }

    pub fn close(&self) {
        self.turn.close();
    }

    #[cfg(test)]
    pub fn job(&self) -> crate::jobs::Job {
        self.turn.job()
    }

    fn show(&self, setup: ClaudeSetup) {
        self.overlay.show_claude_setup(Some(setup));
    }

    fn tell(&self, status: ClaudeCodeStatus, quiet_if_ready: bool) {
        *self.status.lock().unwrap() = Some(status.clone());
        let stage = match (status.found, status.signed_in) {
            (false, _) => "not_installed",
            (true, Some(true)) => "ready",
            (true, Some(false)) => "not_signed_in",
            (true, None) => "unknown",
        };
        (self.outside.track)("claude_setup", &[("stage", stage.into()), ("quiet", quiet_if_ready.into())]);
        match (status.found, status.signed_in) {
            (false, _) => self.show(at(ClaudeSetupStage::NotInstalled)),
            (true, None) => {
                // Claude Code did not answer in time. Asking someone who is signed in to sign in again would be wrong, and at start it
                // is no news.
                (self.outside.log)("Claude Code did not say whether it is signed in.");
                if !quiet_if_ready {
                    self.fail("Claude Code is slow to answer, so Fuse can't tell whether you're signed in. Press Retry.".into());
                }
            }
            (true, Some(false)) => self.show(ClaudeSetup { version: status.version, ..at(ClaudeSetupStage::NotSignedIn) }),
            (true, Some(true)) => {
                if !quiet_if_ready {
                    self.show(ClaudeSetup { version: status.version.clone(), ..at(ClaudeSetupStage::Ready) });
                }
                (self.outside.ready)(&status);
                (self.outside.finished)();
            }
        }
    }

    fn fail(&self, problem: String) {
        self.show(ClaudeSetup { problem: Some(problem), ..at(ClaudeSetupStage::Failed) });
    }

    fn run(&self, step: impl FnOnce(&Self, &Cancel) -> Outcome<()> + Send + 'static) {
        let Some(me) = self.me.upgrade() else { return };
        self.turn.start(move |cancel| {
            // Called off by Later, or by a newer step.
            let Err(Fail::Because { message, detail }) = cancel.check().and_then(|()| step(&me, cancel)) else { return };
            (me.outside.log)(&format!("Connecting Claude Code failed: {detail}"));
            (me.outside.track)("claude_setup", &[("stage", "failed".into())]);
            me.fail(message);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeOverlay;
    use crate::testing::{Shared, until};
    use std::time::Duration;

    #[derive(Default)]
    struct Fake {
        status: ClaudeCodeStatus,
        after_install: ClaudeCodeStatus,
        install_fails: bool,
        sign_in_waits: bool,
        sign_ins: u32,
        sign_in_was_stopped: bool,
    }

    impl Connect for Shared<Fake> {
        fn check(&self, _: &Cancel) -> Outcome<ClaudeCodeStatus> {
            Ok(self.with(|f| f.status.clone()))
        }
        fn install(&self, _: &Cancel, progress: &mut dyn FnMut(f64)) -> Outcome<ClaudeCodeStatus> {
            if self.with(|f| f.install_fails) {
                return Err(Fail::new("The disk is full. Free some space, then press Retry.", "disk full"));
            }
            progress(0.5);
            Ok(self.with(|f| {
                f.status = f.after_install.clone();
                f.status.clone()
            }))
        }
        fn sign_in(&self, cancel: &Cancel) -> Outcome<ClaudeCodeStatus> {
            let waits = self.with(|f| {
                f.sign_ins += 1;
                f.sign_in_waits
            });
            if waits && let Err(e) = cancel.sleep(Duration::from_secs(60)) {
                self.with(|f| f.sign_in_was_stopped = true);
                return Err(e);
            }
            Ok(self.with(|f| {
                f.status.signed_in = Some(true);
                f.status.clone()
            }))
        }
    }

    fn found(signed_in: Option<bool>) -> ClaudeCodeStatus {
        ClaudeCodeStatus { found: true, version: Some("2.3.0".into()), signed_in, problem: None }
    }

    struct Rig {
        overlay: Arc<FakeOverlay>,
        setup: Arc<Shared<Fake>>,
        /// How often it said it was finished.
        finished: Arc<Shared<u32>>,
        connection: Arc<ClaudeConnection>,
    }

    impl Rig {
        fn new(status: ClaudeCodeStatus) -> Self {
            let (overlay, finished) = (Arc::<FakeOverlay>::default(), Arc::<Shared<u32>>::default());
            let setup = Arc::new(Shared::new(Fake { status, ..Default::default() }));
            let count = finished.clone();
            let outside = Outside {
                log: Arc::new(|_| {}),
                track: Arc::new(|_, _| {}),
                ready: Box::new(|_| {}),
                finished: Box::new(move || count.with(|c| *c += 1)),
            };
            Self { connection: ClaudeConnection::new(overlay.clone(), setup.clone(), outside), overlay, setup, finished }
        }
        fn open(&self, quiet_if_ready: bool) {
            self.connection.open(quiet_if_ready);
            self.connection.job().join();
        }
        fn choose(&self, action: ClaudeSetupAction) {
            self.connection.choose(action);
            self.connection.job().join();
        }
        fn shown(&self) -> Option<ClaudeSetup> {
            self.overlay.with(|o| o.setup.clone())
        }
        fn stage(&self) -> Option<ClaudeSetupStage> {
            self.shown().map(|setup| setup.stage)
        }
    }

    #[test]
    fn connecting_installs_then_signs_in_then_says_ready() {
        let rig = Rig::new(ClaudeCodeStatus::default());
        rig.open(false);
        assert_eq!(rig.stage(), Some(ClaudeSetupStage::NotInstalled));

        rig.setup.with(|f| f.after_install = found(Some(false)));
        rig.choose(ClaudeSetupAction::Install);
        assert_eq!(rig.overlay.count("setup Installing"), 2);
        assert_eq!(rig.stage(), Some(ClaudeSetupStage::NotSignedIn));

        rig.choose(ClaudeSetupAction::SignIn);
        assert_eq!(rig.shown(), Some(ClaudeSetup { version: Some("2.3.0".into()), ..at(ClaudeSetupStage::Ready) }));
        assert_eq!(rig.finished.with(|f| *f), 1);
    }

    #[test]
    fn a_failed_step_shows_what_to_do_and_retry_checks_again() {
        let rig = Rig::new(ClaudeCodeStatus::default());
        rig.setup.with(|f| f.install_fails = true);
        rig.open(false);
        rig.choose(ClaudeSetupAction::Install);
        let problem = Some("The disk is full. Free some space, then press Retry.".into());
        assert_eq!(rig.shown(), Some(ClaudeSetup { problem, ..at(ClaudeSetupStage::Failed) }));

        rig.setup.with(|f| f.status = found(Some(true)));
        rig.choose(ClaudeSetupAction::Retry);
        assert_eq!(rig.stage(), Some(ClaudeSetupStage::Ready));
    }

    #[test]
    fn a_quiet_check_shows_nothing_when_ready_and_later_stops_a_sign_in() {
        let rig = Rig::new(found(Some(true)));
        rig.open(true);
        assert!(rig.overlay.with(|o| o.calls.is_empty()));

        rig.setup.with(|f| (f.status, f.sign_in_waits) = (found(Some(false)), true));
        rig.connection.choose(ClaudeSetupAction::SignIn);
        until(|| rig.setup.with(|f| f.sign_ins) == 1);
        let waiting = rig.connection.job();
        rig.choose(ClaudeSetupAction::Later);
        waiting.join();
        assert_eq!(rig.shown(), None);
        assert!(rig.setup.with(|f| f.sign_in_was_stopped));
    }

    #[test]
    fn a_slow_sign_in_check_never_asks_to_sign_in_again() {
        let rig = Rig::new(found(None));
        rig.open(true);
        assert_eq!(rig.shown(), None);
        rig.open(false);
        let shown = rig.shown().unwrap();
        assert_eq!(shown.stage, ClaudeSetupStage::Failed);
        assert!(shown.problem.unwrap().contains("Retry"));
    }
}
