//! Connecting Fuse to Claude Code, one stage at a time: one sentence, the fuse cord while something runs, one main action and, where
//! leaving makes sense, a quiet "Later". Never more than two actions, never a title.

use std::rc::Rc;

use fuse_contracts::{ClaudeSetup, ClaudeSetupAction, ClaudeSetupStage};
use fuse_ui::*;

use super::controls::{Look, PaperButton, spec};
use super::cord::Cord;
use super::view::{Act, PanelView};
use super::words;
use crate::drawing::ink;

/// The action the stage offers, if any, and whether it may be put off.
pub fn actions(stage: ClaudeSetupStage) -> (Option<ClaudeSetupAction>, bool) {
    use ClaudeSetupStage::*;
    match stage {
        NotInstalled => (Some(ClaudeSetupAction::Install), true),
        NotSignedIn => (Some(ClaudeSetupAction::SignIn), true),
        Failed => (Some(ClaudeSetupAction::Retry), true),
        // The browser is open; someone who gives up there can still say so here.
        SigningIn => (None, true),
        Checking | Installing | Ready => (None, false),
    }
}

/// Something runs while the stage is shown, so the cord burns.
pub fn waits(stage: ClaudeSetupStage) -> bool {
    matches!(stage, ClaudeSetupStage::Checking | ClaudeSetupStage::Installing | ClaudeSetupStage::SigningIn)
}

pub fn sentence(setup: &ClaudeSetup) -> String {
    let given = |text: &Option<String>| text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    match setup.stage {
        ClaudeSetupStage::Ready => given(&setup.version).map(|v| words::fill("SetupReadyVersion", &[&v])),
        // Every failure says what went wrong; one without words is a bug in the caller, shown as plainly as possible.
        ClaudeSetupStage::Failed => given(&setup.problem),
        _ => None,
    }
    .unwrap_or_else(|| words::get(&format!("Setup{:?}", setup.stage)).to_owned())
}

/// `cord`: burning along the island's bottom edge while the stage waits. `choose` is called with the action of the button pressed, Later
/// included. `dismiss` puts the panel away without a word to the app. `notice`: a quiet line under the sentence once connected, such as
/// that usage stats are on.
pub fn build(
    setup: &ClaudeSetup,
    cord: Option<Rc<Cord>>,
    choose: impl Fn(ClaudeSetupAction) + 'static,
    dismiss: Act,
    notice: Option<&str>,
) -> PanelView {
    let choose = Rc::new(choose);
    let act = |action: ClaudeSetupAction| {
        let choose = choose.clone();
        move || choose(action)
    };
    let said = sentence(setup);
    let line = |said: &str, font: Font| fuse_ui::text(spec(said, font, true)).max_width(320.0);
    let mut all = vec![line(&said, Font { weight: 600, ..ink::body(14.0) }).role(Role::Status).name(&said).id("SetupText")];
    if let Some(notice) = notice.filter(|_| setup.stage == ClaudeSetupStage::Ready) {
        all.push(line(notice, ink::body(12.0)).ink(Some(ink::SOFT)).margin(edges(0.0, 6.0, 0.0, 0.0)).id("UsageNotice"));
    }
    let (main, may_wait) = actions(setup.stage);
    let first = main.map(|action| {
        let name = format!("Setup{action:?}");
        PaperButton::new(Look::Main, words::get(&name), act(action)).id(&name).margin(0.0, 0.0, 14.0, 0.0).el
    });
    let later = may_wait.then(|| PaperButton::new(Look::Quiet, words::get("SetupLater"), act(ClaudeSetupAction::Later)));
    let later = later.map(|b| b.id("SetupLater").down(Place::Center).el);
    if first.is_some() || later.is_some() {
        all.push(wrap(Size::default(), first.iter().cloned().chain(later)).margin(edges(0.0, 12.0, 0.0, 0.0)));
    }
    // The fuse burns under the words, not through them.
    let content = column(0.0, all).margin(edges(0.0, 0.0, 0.0, if cord.is_some() { 14.0 } else { 0.0 }));
    // Esc is "Later" only where Later is offered. While Fuse checks or installs it does nothing, so a stray key cannot stop the work; once
    // connected it puts the panel away.
    let escape: Act = match setup.stage {
        _ if may_wait => Rc::new(act(ClaudeSetupAction::Later)),
        ClaudeSetupStage::Ready => dismiss,
        _ => Rc::new(|| {}),
    };
    let mut panel = PanelView::bare(&said, content, escape).at_least(300.0);
    panel.first_focus = first;
    if let Some(cord) = cord { panel.burning(cord) } else { panel }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn at(stage: ClaudeSetupStage) -> ClaudeSetup {
        ClaudeSetup { stage, done: None, problem: None, version: None }
    }

    #[test]
    fn a_stage_says_what_is_known_and_never_nothing() {
        use ClaudeSetupStage::*;
        for stage in [Checking, NotInstalled, Installing, NotSignedIn, SigningIn, Ready, Failed] {
            assert!(!sentence(&at(stage)).is_empty());
        }
        assert_eq!(sentence(&ClaudeSetup { version: Some(" 2.1.4 ".into()), ..at(Ready) }), "Connected to Claude Code 2.1.4.");
        assert_eq!(sentence(&ClaudeSetup { problem: Some("No internet.".into()), ..at(Failed) }), "No internet.");
    }

    #[test]
    fn escape_is_later_only_where_later_is_offered() {
        use ClaudeSetupStage::*;
        let done: Rc<RefCell<Vec<String>>> = Rc::default();
        for stage in [Checking, Installing, SigningIn, NotInstalled, NotSignedIn, Failed, Ready] {
            let (chosen, dismissed) = (done.clone(), done.clone());
            let dismiss: Act = Rc::new(move || dismissed.borrow_mut().push("dismiss".into()));
            build(&at(stage), None, move |a| chosen.borrow_mut().push(format!("{a:?}")), dismiss, None).close();
        }
        assert_eq!(*done.borrow(), ["Later", "Later", "Later", "Later", "dismiss"]);
    }
}
