//! What a new user meets: the welcome, connecting Claude Code, the practice and the hello. And the edition that only adjusts pages.

use super::*;
use crate::placement::MonitorArea;

fn welcome(desk: &Desk, problems: &[&str]) {
    desk.front.show_welcome(&problems.iter().map(|p| p.to_string()).collect::<Vec<_>>());
    desk.settle();
}

#[test]
fn the_welcome_shows_the_keys_and_problems_and_makes_way_for_anything_the_user_does() {
    let desk = Desk::new("welcome");
    welcome(&desk, &["Claude Code chưa đăng nhập.", " "]);
    desk.says("Claude Code chưa đăng nhập.");
    let named: Vec<_> = desk.all().iter().map(|el| el.get_name().to_string()).chain(desk.texts()).collect();
    for key in ["Ctrl", "Win", "Alt", "Menu"] {
        assert!(named.iter().any(|name| name == key), "{key}: {named:?}");
    }
    desk.front.set_cursor_glow(true);
    desk.front.set_cursor_glow(false);
    assert!(desk.is_clear());
    welcome(&desk, &[]);
    desk.click_panel();
    assert!(desk.is_clear());
    welcome(&desk, &[]);
    let asked = desk.asks_text();
    desk.press("Close");
    assert!(asked.answer().is_none() && desk.is_clear() && desk.log().is_empty());
}

#[test]
fn the_welcome_gives_back_what_it_covered_and_news_takes_its_place_for_good() {
    let desk = Desk::new("welcome-over");
    desk.front.begin_reply();
    desk.front.show_review(three(), region());
    welcome(&desk, &[]);
    assert!(!desk.shows("Fix"));
    desk.press("Close");
    assert!(desk.shows("Fix"));
    welcome(&desk, &[]);
    desk.front.begin_reply();
    desk.front.append_reply("Tin mới.");
    desk.says("Tin mới.");
    desk.press("Close");
    assert!(desk.is_clear());
}

// ---- Connecting Claude Code

fn at(stage: ClaudeSetupStage) -> ClaudeSetup {
    ClaudeSetup { stage, done: None, problem: None, version: None }
}
fn set_up(desk: &Desk, setup: ClaudeSetup) {
    desk.front.show_claude_setup(Some(setup));
    desk.settle();
}

#[test]
fn setup_shows_one_stage_at_a_time_with_at_most_one_action_and_later() {
    use ClaudeSetupStage::*;
    let desk = Desk::new("setup");
    let stages: [(_, &[&str], bool); 7] = [
        (Checking, &[], true),
        (NotInstalled, &["SetupInstall", "SetupLater"], false),
        (Installing, &[], true),
        (NotSignedIn, &["SetupSignIn", "SetupLater"], false),
        (SigningIn, &["SetupLater"], true),
        (Failed, &["SetupRetry", "SetupLater"], false),
        (Ready, &[], false),
    ];
    for (stage, actions, is_burning) in stages {
        set_up(&desk, ClaudeSetup { problem: Some("Không có mạng.".into()), ..at(stage) });
        assert_eq!(desk.actions(), actions, "{stage:?}");
        assert_eq!(desk.panel().unwrap().cord.is_some(), is_burning, "{stage:?}");
        for id in actions.iter().filter(|id| **id != "SetupLater") {
            desk.press(id);
            assert_eq!(desk.log(), [format!("setup {}", &id[5..])]);
        }
        // Esc is Later, only where Later is offered.
        desk.esc();
        let may_wait = actions.contains(&"SetupLater");
        assert_eq!(desk.log(), if may_wait { vec!["setup Later"] } else { vec![] }, "{stage:?}");
        assert_eq!(desk.is_clear(), may_wait || stage == Ready, "{stage:?}");
    }
}

#[test]
fn an_install_moving_on_keeps_its_panel_and_moves_its_spark() {
    let desk = Desk::new("install");
    let install = |done| set_up(&desk, ClaudeSetup { done: Some(done), ..at(ClaudeSetupStage::Installing) });
    install(0.1);
    let panel = desk.panel().unwrap();
    let burnt = || panel.cord.as_ref().unwrap().burnt();
    assert!((burnt() - 0.1).abs() < 1e-3);
    for done in [0.4, 0.8] {
        install(done);
        assert!(Rc::ptr_eq(&panel, &desk.panel().unwrap()) && (burnt() - done).abs() < 1e-3);
    }
    desk.front.show_claude_setup(None);
    assert!(desk.is_clear());
}

#[test]
fn connected_says_the_version_then_closes_itself() {
    let desk = Desk::new("ready");
    set_up(&desk, ClaudeSetup { version: Some("2.1.4".into()), ..at(ClaudeSetupStage::Ready) });
    desk.says("2.1.4");
    desk.wait(SETUP_READY_STAYS.as_secs_f64() - 0.5);
    assert!(!desk.is_clear());
    desk.wait(1.0);
    assert!(desk.is_clear() && desk.log().is_empty());
}

#[test]
fn a_setup_wait_ends_with_a_pop_only_when_it_went_well() {
    use ClaudeSetupStage::*;
    for (wait, next, end) in [
        (Checking, Ready, CordEnd::Pop),
        (Installing, NotSignedIn, CordEnd::Pop),
        (SigningIn, Ready, CordEnd::Pop),
        (Checking, NotInstalled, CordEnd::Fizzle),
        (Checking, NotSignedIn, CordEnd::Fizzle),
        (Installing, Failed, CordEnd::Fizzle),
        (SigningIn, Failed, CordEnd::Fizzle),
    ] {
        let desk = Desk::new("setup-end");
        desk.stage.motion.set(true);
        set_up(&desk, at(wait));
        set_up(&desk, at(next));
        assert_eq!(desk.front.host.ending(), Some(end), "{wait:?} {next:?}");
    }
}

// ---- The practice

fn practice(desk: &Desk) -> Rc<TutorialCard> {
    desk.front.tutorial().expect("the practice is open")
}
fn press_in_practice(desk: &Desk, id: &str) {
    practice(desk).el.find(id).unwrap().press();
    desk.settle();
}

#[test]
fn skipping_the_practice_is_told_and_finishing_it_is_not() {
    let desk = Desk::new("practice");
    desk.front.show_tutorial(Some(TutorialStep::HoldKeys));
    desk.front.show_tutorial(Some(TutorialStep::Circle));
    assert!(practice(&desk).step() == TutorialStep::Circle && practice(&desk).shows_target());
    press_in_practice(&desk, "TutorialSkip");
    assert!(desk.front.tutorial().is_none() && desk.stage.visible(Layer::Board).is_none());
    assert_eq!(desk.log(), ["skipped"]);
    desk.front.show_tutorial(Some(TutorialStep::Done));
    press_in_practice(&desk, "TutorialFinish");
    assert!(desk.front.tutorial().is_none() && desk.log().is_empty());
    desk.front.show_tutorial(Some(TutorialStep::HoldKeys));
    desk.front.show_tutorial(None);
    assert!(desk.front.tutorial().is_none() && desk.log().is_empty());
}

#[test]
fn the_practice_lies_above_the_taskbar_and_clear_of_the_island_on_every_screen() {
    let desk = Desk::new("practice-place");
    desk.front.show_tutorial(Some(TutorialStep::Circle));
    for (w, h, scale) in [(1920, 1080, 1.0), (1366, 768, 1.25), (1920, 1080, 1.75), (1366, 768, 1.5)] {
        let monitor: MonitorArea = screen(w, h, scale, 0, 0);
        // It follows the display it is on.
        desk.stage.change_display(&[monitor]);
        desk.settle();
        let (sheet, card) = (desk.stage.visible(Layer::Board).unwrap(), practice(&desk));
        sheet.host().lay_out();
        let bounds = sheet.bounds();
        assert!(bounds.y >= monitor.work.y && bounds.bottom() <= monitor.work.bottom(), "{w}x{h} at {scale}: {bounds:?}");
        let foot = place(&card.poster);
        assert!((foot.y + foot.h) * scale <= bounds.height as f64, "{w}x{h} at {scale}: {foot:?} in {bounds:?}");
        assert!(!overlap(bounds, desk.front.layer.tia_body()), "{w}x{h} at {scale}");
    }
}

#[test]
fn a_new_user_reads_that_usage_stats_are_on_and_nothing_says_so_when_they_are_off() {
    for is_on in [true, false] {
        let desk = Desk::new("usage");
        desk.change(|now| now.share_usage = is_on);
        desk.front.show_tutorial(Some(TutorialStep::Done));
        assert_eq!(practice(&desk).el.find("UsageNotice").unwrap().is_shown(), is_on);
        set_up(&desk, at(ClaudeSetupStage::Ready));
        assert_eq!(desk.shows("UsageNotice"), is_on);
    }
}

// ---- Hello

#[test]
fn hello_is_one_line_on_the_island_then_goes() {
    let desk = Desk::new("hello");
    desk.front.show_hello(" Fuse is here. ", HELLO_STAYS);
    assert_eq!(desk.texts(), ["Fuse is here."]);
    assert!(desk.actions().is_empty() && desk.island().state() == IslandState::Panel);
    assert_eq!(desk.front.host.placed().y, desk.front.layer.tia_body().y);
    assert!(!desk.sheet().is_active());
    desk.wait(HELLO_STAYS.as_secs_f64() - 0.5);
    assert!(!desk.is_clear());
    desk.wait(1.0);
    assert!(desk.is_clear() && desk.log().is_empty());
}

#[test]
fn hello_never_covers_what_the_user_is_doing() {
    let desk = Desk::new("hello-over");
    desk.front.show_error("Hỏng.");
    desk.front.show_hello("Fuse is here.", HELLO_STAYS);
    desk.says("Hỏng.");
    desk.says_not("Fuse is here.");
    assert!(desk.notes().iter().any(|line| line.contains("hello was not shown")));
    desk.press("Close");
    desk.front.show_hello("Fuse is here.", HELLO_STAYS);
    desk.front.begin_reply();
    desk.says_not("Fuse is here.");
}

// ---- Only adjusting pages

#[test]
fn with_adjust_only_a_click_on_the_island_or_the_hello_adjusts_at_once() {
    let desk = Desk::on("adjust", Desktop::plain(), true);
    desk.click_island();
    assert_eq!(desk.log(), ["menu Adjust"]);
    assert_ne!(desk.island().state(), IslandState::Menu);
    desk.front.show_hello("Click here on a web page.", HELLO_STAYS);
    desk.click(&desk.find("Hello"));
    assert!(desk.is_clear());
    assert_eq!(desk.log(), ["menu Adjust"]);
}

#[test]
fn with_adjust_only_an_opened_page_takes_away_the_error_of_an_earlier_try() {
    let desk = Desk::on("adjust-error", Desktop::plain(), true);
    desk.front.show_error("Mở một trang web trước.");
    assert!(!desk.is_clear());
    desk.front.show_mockup(crate::mockups::samples::pricing(), &[], None);
    assert!(desk.is_clear() && desk.front.is_editing().load(Ordering::Acquire));
}
