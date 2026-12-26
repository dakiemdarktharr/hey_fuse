use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use fuse_contracts::FuseSettings;

use super::*;
use crate::testing::FixedSettings;

type Start = fn(&HookedActivation) -> Result<(), Fail>;

/// Fails before any hook is installed, so nothing listens on the user's desktop.
#[test]
fn any_failed_start_gives_a_plain_message_and_can_be_tried_again() {
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = tries.clone();
    let mut source = HookedActivation::new(Arc::new(FixedSettings(FuseSettings::default())), Arc::new(|_| {}));
    source.prepare = Arc::new(move || Err(format!("No luck {}.", counted.fetch_add(1, SeqCst) + 1)));
    assert_eq!(source.health().problem.as_deref(), Some("Not started."));

    let starts: [Start; 3] = [ActivationSource::start, ActivationSource::start, HookedActivation::restart_hooks];
    for start in starts {
        let Err(Fail::Because { message, detail }) = start(&source) else { panic!("It started.") };
        let why = format!("No luck {}.", tries.load(SeqCst));
        assert!(message.contains("could not listen"), "{message}");
        assert_eq!(detail, why);
        let health = source.health();
        assert_eq!((health.hooks_installed, health.problem), (false, Some(why)));
    }
    assert_eq!(tries.load(SeqCst), 3);
}

#[test]
fn asking_to_draw_before_the_start_does_nothing() {
    let source = HookedActivation::new(Arc::new(FixedSettings(FuseSettings::default())), Arc::new(|_| panic!("Nothing started.")));
    source.start_drawing();
}

#[test]
fn the_hold_time_is_long_enough_for_a_tap_and_short_enough_to_feel_quick() {
    // A typed Caps Lock tap is about 100 ms; the Menu key has used 350 ms since 0.1 without complaints.
    const { assert!(HOLD_MS >= 250 && HOLD_MS <= 500) };
}
