//! Conversations with a real child process that speaks Claude Code's protocol.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;

use super::*;
use crate::prompts;

/// Asks and cancels at the first event.
fn leave_early(asker: &Asker, request: &str) {
    let cancel = Cancel::new();
    let end = asker.brain.ask(&ask(request), &cancel, &mut |_| cancel.cancel());
    assert_eq!(end, Err(Fail::Cancelled));
}

#[test]
fn one_process_serves_the_whole_conversation_and_closes_with_it() {
    let asker = asker();
    asker.brain.warm_up(&Cancel::new()).unwrap();
    let (first, second) = (asker.who(), asker.who());
    assert_eq!((first.0, 1, 2), (second.0, first.1, second.1));
    let program = win::open(first.0).unwrap();
    drop(asker);
    assert!(ends(&program));
}

#[test]
fn the_process_gets_no_settings_or_tools_that_write() {
    let asker = asker();
    let start: Value = serde_json::from_slice(&BASE64_STANDARD.decode(asker.say("start")).unwrap()).unwrap();
    let list = |name: &str| -> Vec<String> { serde_json::from_value(start[name].clone()).unwrap() };
    // Which variables are left out is tested where they are; here, that the rule reaches the program.
    let names = list("env");
    assert!(names.iter().any(|name| name.eq_ignore_ascii_case("USERPROFILE"))); // the sign-in lives there
    assert!(!names.iter().any(|name| crate::programs::is_removed(name)), "{names:?}");
    let args = list("args");
    let after = |name: &str| args[args.iter().position(|arg| arg == name).unwrap() + 1].as_str();
    assert_eq!(after("--model"), "claude-sonnet-5-5");
    assert_eq!(after("--tools"), "WebSearch");
    assert_eq!(after("--setting-sources"), "");
    assert!(!args.iter().any(|arg| arg == "--allowedTools")); // every search has to ask
    assert!(args.iter().any(|arg| arg == "--strict-mcp-config"));
    assert_eq!(after("--system-prompt"), prompts::system(DESIGN_GUIDE)); // quotes and line breaks survive the command line
    assert_eq!(fs::canonicalize(start["cwd"].as_str().unwrap()).unwrap(), fs::canonicalize(&*asker.folder).unwrap());
}

#[test]
fn vietnamese_tags_and_chunks_survive_the_round_trip() {
    let request = ask_about(RequestKind::Question, "say Bấm [POINT:10,20:Nút]nút “Lưu” ở đây", screen());
    let events = asker().all(&request);
    assert_eq!(text(&events), "Bấm nút “Lưu” ở đây");
    assert_eq!(points(&events).iter().map(|point| point.image_point).collect::<Vec<_>>(), [PixelPoint::new(10, 20)]);
    assert!(is_completed(&events));
}

#[test]
fn text_after_a_web_search_starts_on_its_own_line() {
    assert_eq!(asker().say("search"), "Để mình tra.\nXong.");
}

#[test]
fn half_a_character_from_claude_does_not_end_the_answer() {
    let events = asker().all(&ask("raw"));
    assert_eq!(text(&events), "half \u{fffd} done");
    assert!(is_completed(&events));
}

#[test]
fn cancelling_stops_the_answer_but_keeps_the_process_and_conversation() {
    let asker = asker();
    let before = asker.who();
    leave_early(&asker, "endless");
    assert_eq!(asker.who(), (before.0, 3)); // and no leftover text from the cancelled turn
}

#[test]
fn a_question_already_cancelled_is_not_asked() {
    let asker = asker();
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(asker.brain.ask(&ask("who"), &cancel, &mut |_| panic!()), Err(Fail::Cancelled));
    assert_eq!(asker.who().1, 1);
}

#[test]
fn a_process_that_ignores_cancelling_is_killed_and_replaced_with_a_recap() {
    let asker = asker_with(|o| o.interrupt_timeout = Duration::from_millis(300));
    let before = asker.who();
    let program = win::open(before.0).unwrap();
    leave_early(&asker, "stubborn");
    let prompt = asker.say("prompt").replace("\r\n", "\n");
    assert!(prompt.contains(&format!("User: who\nFuse: {}/1", before.0)), "{prompt}");
    assert_ne!(asker.who().0, before.0);
    assert!(ends(&program));
}

#[test]
fn failures_arrive_as_one_clear_event_and_the_next_question_works() {
    for (request, expected) in [
        ("crash", "stopped unexpectedly"),
        ("garbage", "stopped unexpectedly"),
        ("stop refusal", "declined"),
        ("stop max_tokens", "cut off"),
        ("error authentication_failed no_credential", "isn't signed in"),
        ("error rate_limit x", "usage limit"),
        ("error server_error connection_failed", "Couldn't reach"),
        ("error unknown x", "reported an error"),
    ] {
        let asker = asker();
        let events = asker.all(&ask(request));
        let (message, _) = failure(&events);
        assert!(message.contains(expected), "{request}: {message}");
        assert_eq!(asker.who().1, 1, "{request}");
    }
}

#[test]
fn silence_ends_the_wait_even_when_claude_code_says_it_is_trying_again() {
    for request in ["silent", "offline"] {
        let events = asker_with(|o| o.silence_timeout = Duration::from_secs(3)).all(&ask(request));
        assert!(only_failure(&events).0.contains("isn't responding"), "{request}");
    }
}

#[test]
fn claude_that_cannot_start_is_a_failure_the_user_can_act_on() {
    let asker = asker_with(|o| o.claude_path = Some(o.working_directory.join("nowhere").join("claude.exe")));
    assert!(only_failure(&asker.all(&ask("who"))).0.contains("Reinstall it"));
}

#[test]
fn questions_asked_together_are_answered_one_after_another() {
    let asker = asker();
    let mut answers = thread::scope(|scope| {
        let asking: Vec<_> = (0..4).map(|_| scope.spawn(|| asker.who())).collect();
        asking.into_iter().map(|asked| asked.join().unwrap()).collect::<Vec<_>>()
    });
    answers.sort_unstable_by_key(|(_, turn)| *turn);
    let id = answers[0].0;
    assert_eq!(answers, [(id, 1), (id, 2), (id, 3), (id, 4)]);
}

#[test]
fn a_full_conversation_starts_over_with_a_recap() {
    let asker = asker();
    let full = parts(&asker.say("full"));
    assert!(asker.say("prompt").contains("User: full"));
    assert_ne!(asker.who().0, full.0);
}

#[test]
fn an_idle_process_is_closed_and_comes_back_when_asked() {
    // Long enough to open the program by its number while it still runs.
    let asker = asker_with(|o| o.idle_timeout = Duration::from_millis(1500));
    let program = win::open(asker.who().0).unwrap();
    assert!(ends(&program));
    assert_eq!(asker.who().1, 1);
}

#[test]
fn closing_during_an_answer_nobody_waits_for_ends_the_process() {
    let asker = asker();
    let program = win::open(asker.who().0).unwrap();
    leave_early(&asker, "endless");
    drop(asker);
    assert!(ends(&program));
}

#[test]
fn closing_right_after_an_answer_never_hangs() {
    for _ in 0..10 {
        let asker = asker();
        assert_eq!(asker.say("ok"), "ok");
        let started = std::time::Instant::now();
        drop(asker);
        assert!(started.elapsed() < Duration::from_secs(20));
    }
}

#[test]
fn a_reset_forgets_the_conversation() {
    let asker = asker();
    let before = asker.who();
    asker.brain.reset();
    assert!(!asker.say("prompt").contains("User: who"));
    assert_ne!(asker.who().0, before.0);
}
