//! The microphone while the keys are held, and "Hey Fuse".

use super::*;

impl Rig {
    fn turn_voice_on(&self) {
        self.settings.change(|s| s.voice_enabled = true);
        self.fuse.ears.queue().join();
    }
    fn says(&self, words: &str) {
        self.voice.hears(words);
        self.hold_and_release();
        self.wait();
    }
    fn wake(&self) {
        self.fuse.on_voice(VoiceEvent::WakeWordHeard);
        until(|| self.voice.with(|m| m.has_listener));
    }
}

#[test]
fn with_voice_off_the_microphone_is_never_touched() {
    let rig = Rig::new();
    rig.brain.answer([text("done")]);
    rig.types("which font is this");
    rig.circle();
    assert!(rig.voice.calls().is_empty());
}

#[test]
fn speaking_while_holding_asks_and_the_answer_is_read_aloud_without_links() {
    let rig = Rig::new();
    rig.turn_voice_on();
    rig.brain.answer([text("Segoe UI. https://example.com/a")]);
    rig.says("which font is this");
    assert_eq!(rig.brain.only().text, "which font is this");
    assert_eq!(rig.voice.calls(), ["off", "on", "listen", "stop", "say Segoe UI."]);
}

#[test]
fn words_spoken_with_a_loop_are_about_that_area_and_silence_is_a_review() {
    let rig = Rig::new();
    rig.turn_voice_on();
    rig.voice.hears("font này là gì");
    rig.circle();
    rig.voice.hears("");
    rig.circle();
    let asked: Vec<_> = rig.brain.requests().iter().map(|r| (r.kind, r.region.unwrap())).collect();
    assert_eq!(asked, [(RequestKind::Question, CIRCLED), (RequestKind::RegionSuggestions, CIRCLED)]);
}

#[test]
fn saying_nothing_opens_the_text_box() {
    let rig = Rig::new();
    rig.turn_voice_on();
    rig.types("typed instead of said");
    assert_eq!(rig.brain.only().text, "typed instead of said");
}

#[test]
fn saying_review_over_a_large_loop_reviews_instead_of_opening_the_board() {
    let rig = Rig::new();
    rig.turn_voice_on();
    rig.voice.hears("nhận xét bản này");
    rig.draw(MONITOR);
    rig.wait();
    assert_eq!(rig.brain.only().region, Some(MONITOR));
    assert_eq!(rig.overlay.count("board"), 0);
}

#[test]
fn saying_a_command_exactly_runs_it_but_a_question_that_mentions_it_is_asked() {
    let rig = Rig::new();
    rig.brain.answer([two_steps()]);
    rig.types("raise the contrast of the title");
    rig.turn_voice_on();
    rig.says("Hoàn tác.");
    assert_eq!((rig.undone(), rig.asked()), (1, 1));

    rig.brain.answer([text("No.")]);
    rig.says("hoàn tác có làm mất màu không");
    assert_eq!((rig.undone(), rig.asked()), (1, 2));
}

#[test]
fn hey_fuse_listens_until_the_user_is_quiet() {
    let rig = Rig::new();
    rig.turn_voice_on();
    rig.voice.hears("read this line for me");
    rig.wake();
    rig.fuse.on_voice(VoiceEvent::PartialTranscript("read".into()));
    rig.fuse.on_voice(VoiceEvent::SpeechEnded);
    rig.wait();
    assert_eq!(rig.brain.only().text, "read this line for me");

    // Nobody speaks.
    rig.voice.hears("");
    rig.wake();
    rig.wait();
    assert_eq!(rig.asked(), 1);
    assert!(!rig.voice.with(|m| m.has_listener));
}

#[test]
fn someone_still_talking_is_not_cut_off_when_the_wait_for_a_first_word_is_over() {
    let rig = Rig::new();
    rig.turn_voice_on();
    rig.voice.hears("a long question");
    rig.wake();
    rig.fuse.on_voice(VoiceEvent::PartialTranscript("a".into()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rig.asked(), 0);
    rig.fuse.on_voice(VoiceEvent::SpeechEnded);
    rig.wait();
    assert_eq!(rig.asked(), 1);
}

#[test]
fn holding_the_keys_takes_over_from_hey_fuse() {
    let rig = Rig::new();
    rig.turn_voice_on();
    rig.wake();
    rig.says("asked with the keys");
    assert_eq!(rig.brain.only().text, "asked with the keys");
}

#[test]
fn when_voice_cannot_start_the_user_is_told_and_can_type() {
    let rig = Rig::new();
    rig.voice.with(|m| m.fails_to_enable = Some(Fail::new("No microphone.", "")));
    rig.turn_voice_on();
    assert_eq!(rig.overlay.take_error(), "No microphone.");
    rig.types("typing still works");
    assert_eq!((rig.asked(), rig.overlay.error()), (1, None));
}

#[test]
fn another_setting_leaves_voice_alone_and_turning_it_off_stops_it() {
    let rig = Rig::new();
    rig.turn_voice_on();
    rig.settings.change(|s| s.save_screenshots = true);
    rig.fuse.ears.queue().join();
    assert_eq!(rig.voice.calls(), ["off", "on"]);
    rig.settings.change(|s| s.voice_enabled = false);
    rig.fuse.ears.queue().join();
    assert_eq!(rig.voice.calls(), ["off", "on", "off"]);
    assert!(!rig.fuse.ears.is_ready());
}

#[test]
fn holding_to_talk_before_voice_is_ready_opens_the_text_box_and_says_why_once() {
    let rig = Rig::new();
    rig.voice.with(|m| m.is_loading = true);
    rig.settings.change(|s| s.voice_enabled = true);
    rig.types("typed then");
    assert!(rig.overlay.take_error().contains("Voice isn't ready"));
    assert_eq!(rig.brain.only().text, "typed then");
    rig.types("typed again");
    assert_eq!(rig.overlay.error(), None);
    // Ends the loading, which waits for it.
    rig.settings.change(|s| s.voice_enabled = false);
}
