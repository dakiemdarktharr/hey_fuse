use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use fuse_contracts::*;

use crate::jobs::{End, Job, Turn, attempt};
use crate::log::Say;
use crate::page_adjuster::{self, PageAdjuster, count_session};
use crate::usage::Track;

const WARM_UP: Duration = Duration::from_millis(800);

pub struct Setup {
    pub overlay: Arc<dyn Overlay>,
    pub reader: Arc<dyn ScreenReader>,
    pub adjuster: PageAdjuster,
    /// The editor is open.
    pub is_editing: Box<dyn Fn() -> bool + Send + Sync>,
    pub log: Say,
    pub track: Track,
}

/// Said of a window that cannot be taken apart.
pub fn no_parts() -> String {
    format!("{} Open the page in a browser such as Chrome or Edge, then try again.", page_adjuster::SAYS_NOTHING)
}

/// All the launch edition does: a click on the island, or the summon keys held and let go, takes the page in front apart to adjust it.
/// One page at a time; asking again starts over, and while the editor is open asking does nothing.
pub struct LaunchConductor {
    me: Weak<Self>,
    with: Setup,
    turn: Turn,
}

impl LaunchConductor {
    pub fn new(with: Setup) -> Arc<Self> {
        Arc::new_cyclic(|me| Self { me: me.clone(), with, turn: Turn::default() })
    }

    /// The newest job.
    pub fn job(&self) -> Job {
        self.turn.job()
    }

    pub fn close(&self) {
        self.turn.close();
    }

    pub fn on_keys(&self, event: ActivationEvent) {
        match event {
            ActivationEvent::Started(at) => {
                (self.with.track)("summoned", &[]);
                self.with.overlay.set_mood(MascotMood::Listening);
                self.warm_up(at);
            }
            ActivationEvent::Ended(ActivationEnd::Cancelled) => {
                self.with.overlay.set_mood(if self.job().is_done() { MascotMood::Idle } else { MascotMood::Thinking });
            }
            ActivationEvent::Ended(_) => self.adjust(),
            ActivationEvent::Drawing(_) | ActivationEvent::LassoCompleted(_) => {}
        }
    }

    pub fn on_overlay(&self, event: OverlayEvent) {
        match event {
            OverlayEvent::MenuChosen(MenuChoice::Adjust) => self.adjust(),
            OverlayEvent::MockupCopied { original, wanted } => self.with.adjuster.copied(*original, *wanted),
            OverlayEvent::MockupClosed(session) => count_session(&self.with.track, &session),
            _ => {}
        }
    }

    /// Browsers list their page only once somebody has asked, so the asking starts while the keys are still held.
    fn warm_up(&self, at: PixelPoint) {
        let (reader, log) = (self.with.reader.clone(), self.with.log.clone());
        thread::spawn(move || {
            if let Err(e) = reader.read(at, WARM_UP, &Cancel::new()) {
                // Adjusting runs into the same problem and tells the user.
                log(&format!("Preparing failed: {e}"));
            }
        });
    }

    fn adjust(&self) {
        // Fuse's own editor lies over the page: there is nothing new to take apart until it is closed.
        if (self.with.is_editing)() {
            self.with.overlay.set_mood(MascotMood::Idle);
            return;
        }
        let Some(me) = self.me.upgrade() else { return };
        self.turn.start(move |cancel| {
            let Setup { overlay, adjuster, log, track, .. } = &me.with;
            let mut has_begun = false;
            let end = attempt(cancel, "Something went wrong and Fuse couldn't take the page apart. Try again.", || {
                has_begun = true;
                overlay.set_mood(MascotMood::Thinking);
                adjuster.adjust(cancel)
            });
            if !has_begun {
                // Called off before its turn: it only counts itself.
                let _ = adjuster.adjust(cancel);
            }
            let mut mood = MascotMood::Idle;
            if let End::Failed { said, log: why } = end {
                log(&why);
                track("error_shown", &[("in", "adjust".into())]);
                overlay.show_error(&said);
                mood = MascotMood::Confused;
            }
            overlay.set_mood(mood);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::*;
    use crate::testing::{Shared, held};
    use crate::usage::Fact;

    type Facts = Vec<(String, Fact)>;

    struct Rig {
        overlay: Arc<FakeOverlay>,
        screen: Arc<FakeScreen>,
        window: Arc<Shared<Option<PixelRect>>>,
        is_editing: Arc<Shared<bool>>,
        /// The facts of every "adjust" event.
        adjusts: Arc<Shared<Vec<Facts>>>,
        fuse: Arc<LaunchConductor>,
    }

    impl Rig {
        fn new() -> Self {
            let (overlay, screen) = (Arc::<FakeOverlay>::default(), screen(DesignApp::Unknown));
            screen.with(|s| (s.window, s.elements) = (42, page_parts()));
            let (window, is_editing) = (Arc::new(Shared::new(Some(MONITOR))), Arc::<Shared<bool>>::default());
            let (bounds, editing) = (window.clone(), is_editing.clone());
            let adjusts = Arc::<Shared<Vec<Facts>>>::default();
            let counted = adjusts.clone();
            let track: Track = Arc::new(move |name, facts| {
                if name == "adjust" {
                    let facts = facts.iter().map(|(key, fact)| (key.to_string(), fact.clone())).collect();
                    counted.with(|c| c.push(facts));
                }
            });
            let log: Say = Arc::new(|_| {});
            let adjuster = PageAdjuster::new(page_adjuster::Setup {
                overlay: overlay.clone(),
                reader: screen.clone(),
                capture: screen.clone(),
                window: Arc::new(|| 42),
                bounds: Arc::new(move || bounds.with(|w| *w)),
                main_window: Arc::new(|window| window),
                log: log.clone(),
                track: track.clone(),
                no_parts: no_parts(),
            });
            let is_open = Box::new(move || editing.with(|e| *e));
            let setup = Setup { overlay: overlay.clone(), reader: screen.clone(), adjuster, is_editing: is_open, log, track };
            Self { fuse: LaunchConductor::new(setup), overlay, screen, window, is_editing, adjusts }
        }

        /// This fact of every "adjust" event.
        fn counted(&self, key: &str) -> Vec<Fact> {
            let of = |facts: &Facts| facts.iter().find(|(name, _)| name == key).unwrap().1.clone();
            self.adjusts.with(|a| a.iter().map(of).collect())
        }

        fn menu(&self, choice: MenuChoice) {
            self.fuse.on_overlay(OverlayEvent::MenuChosen(choice));
        }
        fn hold(&self, end: ActivationEnd) {
            self.fuse.on_keys(ActivationEvent::Started(PixelPoint::new(5, 5)));
            assert_eq!(self.overlay.mood(), MascotMood::Listening);
            self.fuse.on_keys(ActivationEvent::Ended(end));
            self.fuse.job().join();
        }
        fn opened(&self) -> usize {
            self.overlay.count("mockup")
        }
        fn told(&self) -> String {
            self.menu(MenuChoice::Adjust);
            self.fuse.job().join();
            let told = self.overlay.take_error();
            assert!(!told.contains("Claude") && !told.contains("ype \""), "{told}");
            told
        }
    }

    #[test]
    fn a_click_or_the_keys_take_the_page_apart() {
        let rig = Rig::new();
        rig.menu(MenuChoice::Adjust);
        rig.fuse.job().join();
        assert!(rig.overlay.with(|o| o.mockup.as_ref().unwrap().is_live));
        assert_eq!((rig.opened(), rig.overlay.mood()), (1, MascotMood::Idle));

        // Held and let go; a loop drawn meanwhile makes no difference.
        for end in [ActivationEnd::ReleasedWithoutDrawing, ActivationEnd::LassoCompleted, ActivationEnd::MissedLoop] {
            rig.hold(end);
        }
        assert_eq!(rig.opened(), 4);

        // Another key or Esc took it back.
        rig.hold(ActivationEnd::Cancelled);
        assert_eq!((rig.opened(), rig.overlay.mood()), (4, MascotMood::Idle));
        assert_eq!(rig.overlay.error(), None);
    }

    #[test]
    fn it_knows_no_other_choice() {
        for choice in [MenuChoice::Ask, MenuChoice::Review, MenuChoice::Region, MenuChoice::Terms] {
            let rig = Rig::new();
            rig.menu(choice);
            rig.fuse.job().join();
            assert!(rig.overlay.with(|o| o.calls.is_empty()));
            assert_eq!(rig.screen.with(|s| s.captures), 0);
        }
    }

    #[test]
    fn while_the_editor_is_open_calling_again_changes_nothing() {
        let rig = Rig::new();
        rig.is_editing.with(|e| *e = true);
        rig.hold(ActivationEnd::ReleasedWithoutDrawing);
        rig.menu(MenuChoice::Adjust);
        rig.fuse.job().join();
        assert_eq!((rig.opened(), rig.overlay.mood()), (0, MascotMood::Idle));
    }

    #[test]
    fn asking_again_starts_over_and_opens_one_page() {
        let rig = Rig::new();
        let (slow, go) = held();
        rig.screen.with(|s| s.slow = Some(slow));
        rig.menu(MenuChoice::Adjust);
        rig.menu(MenuChoice::Adjust);
        drop(go);
        rig.fuse.job().join();
        assert_eq!((rig.opened(), rig.overlay.error()), (1, None));
    }

    #[test]
    fn every_attempt_is_counted_once_also_one_that_never_had_its_turn() {
        let rig = Rig::new();
        let (slow, go) = held();
        rig.screen.with(|s| s.slow = Some(slow));
        (0..3).for_each(|_| rig.menu(MenuChoice::Adjust));
        drop(go);
        rig.fuse.job().join();
        assert_eq!(rig.counted("outcome"), ["cancelled", "cancelled", "success"].map(Fact::from));

        let rig = Rig::new();
        rig.window.with(|w| *w = None);
        rig.menu(MenuChoice::Adjust);
        rig.fuse.job().join();
        assert_eq!((rig.counted("outcome"), rig.counted("counting")), (vec![Fact::from("no_window")], vec![Fact::Count(2)]));

        // Nobody called this one off, so it is a mistake in Fuse, and the user reads so.
        let rig = Rig::new();
        rig.screen.with(|s| s.window_fails = Some(Fail::Cancelled));
        assert!(rig.told().contains("Try again"));
        assert_eq!(rig.counted("outcome"), [Fact::from("error")]);
    }

    #[test]
    fn what_goes_wrong_is_said_without_naming_what_the_launch_edition_lacks() {
        let rig = Rig::new();
        rig.screen.with(|s| s.elements.clear());
        assert!(rig.told().contains("browser"));
        rig.screen.with(|s| s.window_fails = Some(Fail::new("The window is covered.", "secret detail")));
        assert_eq!(rig.told(), "The window is covered.");
        assert_eq!(rig.overlay.mood(), MascotMood::Confused);
        rig.window.with(|w| *w = None);
        assert!(rig.told().contains("No window"));
        assert_eq!(rig.opened(), 0);
    }

    #[test]
    fn once_closed_it_does_nothing() {
        let rig = Rig::new();
        rig.fuse.close();
        rig.menu(MenuChoice::Adjust);
        rig.fuse.on_keys(ActivationEvent::Ended(ActivationEnd::ReleasedWithoutDrawing));
        rig.fuse.job().join();
        assert!(rig.overlay.with(|o| o.calls.is_empty()));
    }
}
