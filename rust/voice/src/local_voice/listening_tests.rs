use std::sync::atomic::Ordering::SeqCst;

use super::*;
use crate::testing::{Door, FakeMic, FakeRecognizer, FakeWeb, Mute, SilentSpeaker, TempFolder, Told, message, no_models, until, voice};

fn engines(accurate: impl Recognizer + 'static, quick: impl Recognizer + 'static) -> Engines {
    Engines { accurate: Box::new(accurate), quick: Box::new(quick), voice: Box::new(Mute) }
}

fn enabled(accurate: Arc<impl Recognizer + 'static>, quick: &Arc<FakeRecognizer>, mic: &Arc<FakeMic>, told: &Told) -> LocalVoice {
    let quick = quick.clone();
    let voice = voice(no_models(), mic, &Arc::default(), told, move || Ok(engines(accurate.clone(), quick.clone())));
    voice.enable(&Cancel::new()).unwrap();
    voice
}

/// What is said around the wake phrase.
struct Wake {
    mic: Arc<FakeMic>,
    accurate: Arc<FakeRecognizer>,
    quick: Arc<FakeRecognizer>,
    told: Told,
    voice: LocalVoice,
}

impl Wake {
    fn new() -> Self {
        let (mic, told) = (Arc::default(), Told::default());
        let (accurate, quick) = (FakeRecognizer::hearing(""), FakeRecognizer::hearing("Hey Fuse."));
        let voice = enabled(accurate.clone(), &quick, &mic, &told);
        Self { mic, accurate, quick, told, voice }
    }
    fn say_wake_phrase(&self, seconds: f64) {
        let before = self.told.count(&VoiceEvent::WakeWordHeard);
        self.mic.feed(0.2, seconds);
        self.mic.feed(0.0, 0.6);
        until(|| self.told.count(&VoiceEvent::WakeWordHeard) > before);
    }
    fn start(&self) {
        self.voice.start_listening(&Cancel::new()).unwrap();
    }
    fn stop(&self) -> String {
        self.voice.stop_listening(&Cancel::new()).unwrap()
    }
    fn ends(&self) -> usize {
        self.told.count(&VoiceEvent::SpeechEnded)
    }
}

#[test]
fn holding_the_key_starts_empty() {
    let wake = Wake::new();
    wake.quick.say("something else");
    wake.mic.feed(0.2, 0.8);
    wake.mic.feed(0.0, 0.6);
    until(|| wake.quick.calls() == 1);
    thread::sleep(Duration::from_millis(50));
    wake.start();
    assert_eq!(wake.stop(), "");
    assert_eq!(wake.accurate.calls(), 0);
}

#[test]
fn a_late_start_after_the_wake_phrase_starts_empty() {
    let wake = Wake::new();
    wake.say_wake_phrase(0.8);
    wake.mic.feed(0.0, 2.0);
    wake.start();
    assert_eq!(wake.stop(), "");
    assert_eq!(wake.accurate.calls(), 0);
}

#[test]
fn the_wake_phrase_is_left_out_of_the_transcript() {
    for (heard, expected) in [("Hey Fuse, make this blue.", "make this blue."), ("Hey Fuse.", ""), ("Hey Fuse. Hey Fuse!", "")] {
        let wake = Wake::new();
        wake.accurate.say(heard);
        wake.say_wake_phrase(0.8);
        wake.start();
        assert_eq!(wake.stop(), expected);
        assert!(wake.accurate.lengths.lock().unwrap()[0] > 16000, "the words said before listening started were not kept");
    }
}

#[test]
fn the_wake_phrase_alone_does_not_end_the_request() {
    let wake = Wake::new();
    wake.accurate.say("Hey Fuse.");
    wake.say_wake_phrase(0.8);
    wake.start();
    wake.mic.feed(0.0, 3.0);
    until(|| wake.accurate.calls() == 1);
    thread::sleep(Duration::from_millis(100));
    wake.mic.feed(0.0, 1.0);
    assert_eq!((wake.ends(), wake.accurate.calls()), (0, 1));

    wake.accurate.say("Hey Fuse. Make it blue.");
    wake.mic.feed(0.2, 1.0);
    wake.mic.feed(0.0, 1.5);
    until(|| wake.ends() == 1);
    assert_eq!(wake.stop(), "Make it blue.");
}

#[test]
fn speech_finished_before_listening_started_still_ends() {
    let wake = Wake::new();
    wake.accurate.say("Hey Fuse, make this blue.");
    wake.say_wake_phrase(1.8);
    wake.mic.feed(0.0, 0.8);
    wake.start();
    wake.mic.feed(0.0, 0.3);
    until(|| wake.ends() == 1);
    assert_eq!(wake.stop(), "make this blue.");
    assert_eq!(wake.accurate.calls(), 1);
}

#[test]
fn a_held_key_hears_the_end_of_speech_and_partial_words_only_when_wanted() {
    let wake = Wake::new();
    wake.accurate.say("make this");
    wake.start();
    wake.mic.feed(0.2, 2.5);
    assert_eq!(wake.accurate.calls(), 0);
    wake.voice.want_partials(true);
    wake.mic.feed(0.2, 0.1);
    until(|| wake.told.count(&VoiceEvent::PartialTranscript("make this".into())) == 1);
    wake.mic.feed(0.0, 1.5);
    assert_eq!(wake.ends(), 1);
}

/// The first recognition waits until the test lets it go, like Whisper on a busy PC.
#[derive(Default)]
struct Slow {
    release: Door,
    lengths: Mutex<Vec<usize>>,
}

impl Slow {
    /// How long each recognized clip was, in tenths of a second.
    fn tenths(&self) -> Vec<usize> {
        self.lengths.lock().unwrap().iter().map(|length| (length + 800) / 1600).collect()
    }
}

impl Recognizer for Slow {
    fn transcribe(&self, samples: &[f32], _: &str, _: Option<&str>, cancel: &Cancel) -> Outcome<String> {
        let call = {
            let mut lengths = self.lengths.lock().unwrap();
            lengths.push(samples.len());
            lengths.len()
        };
        if call > 1 {
            return Ok("second question".into());
        }
        self.release.wait_or_cancel(cancel)?;
        Ok("first question".into())
    }
}

#[test]
fn the_second_hold_keeps_every_word_while_the_first_is_still_being_recognized() {
    let (mic, slow) = (Arc::default(), Arc::new(Slow::default()));
    let voice = enabled(slow.clone(), &Arc::default(), &mic, &Told::default());
    let cancel = Cancel::new();
    voice.start_listening(&cancel).unwrap();
    mic.feed(0.2, 0.9);
    let first = voice.end_listening().unwrap();
    until(|| !slow.lengths.lock().unwrap().is_empty());

    // The recognition of the first is stuck. Starting again must not wait for it.
    voice.start_listening(&cancel).unwrap();
    mic.feed(0.2, 1.2);
    let second = voice.end_listening().unwrap();
    slow.release.open();
    assert_eq!(first.wait(&cancel).unwrap(), "first question");
    assert_eq!(second.wait(&cancel).unwrap(), "second question");

    // Each recognition got exactly the audio fed during its own hold: no frame lost, none shared.
    assert_eq!(slow.tenths(), [9, 12]);
}

#[test]
fn the_audio_is_taken_when_the_listen_ends_not_when_its_words_are_waited_for() {
    let (mic, slow) = (Arc::default(), Arc::new(Slow::default()));
    let voice = enabled(slow.clone(), &Arc::default(), &mic, &Told::default());
    let cancel = Cancel::new();
    voice.start_listening(&cancel).unwrap();
    mic.feed(0.2, 0.9);
    let first = voice.end_listening().unwrap(); // not waited for: the next hold starts at once
    voice.start_listening(&cancel).unwrap();
    mic.feed(0.2, 1.2);
    slow.release.open();
    first.wait(&cancel).unwrap();
    assert_eq!(slow.tenths()[0], 9);
    assert_eq!(voice.stop_listening(&cancel).unwrap(), "second question");
}

/// A recognition that lasts until the test ends it, and knows whether its model was freed too early.
#[derive(Default)]
struct Model {
    honors_cancel: bool,
    started: Door,
    finish: Door,
    is_running: AtomicBool,
    is_freed: AtomicBool,
    was_freed_while_running: AtomicBool,
}

struct Loaded(Arc<Model>);

impl Recognizer for Loaded {
    fn transcribe(&self, _: &[f32], _: &str, _: Option<&str>, cancel: &Cancel) -> Outcome<String> {
        let model = &self.0;
        model.is_running.store(true, SeqCst);
        model.started.open();
        let never = Cancel::new();
        let waited = model.finish.wait_or_cancel(if model.honors_cancel { cancel } else { &never });
        model.is_running.store(false, SeqCst);
        waited.map(|()| "heard".into())
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        self.0.was_freed_while_running.store(self.0.is_running.load(SeqCst), SeqCst);
        self.0.is_freed.store(true, SeqCst);
    }
}

fn stop_while_recognizing(model: &Arc<Model>) -> (LocalVoice, Recognition) {
    let (mic, loaded) = (Arc::default(), model.clone());
    let load = move || Ok(engines(Loaded(loaded.clone()), Arc::<FakeRecognizer>::default()));
    let voice = voice(no_models(), &mic, &Arc::default(), &Told::default(), load);
    voice.enable(&Cancel::new()).unwrap();
    voice.start_listening(&Cancel::new()).unwrap();
    mic.feed(0.2, 1.0);
    let words = voice.end_listening().unwrap();
    until(|| model.started.is_open());
    (voice, words)
}

#[test]
fn a_recognition_that_honors_cancellation_is_cut_and_the_model_freed_afterwards() {
    let model = Arc::new(Model { honors_cancel: true, ..Default::default() });
    let (voice, words) = stop_while_recognizing(&model);
    voice.disable();
    assert_eq!(words.wait(&Cancel::new()), Err(Fail::Cancelled));
    assert!(model.is_freed.load(SeqCst) && !model.was_freed_while_running.load(SeqCst));
}

#[test]
fn a_recognition_that_cannot_be_cut_is_waited_for_before_the_model_is_freed() {
    let model = Arc::new(Model::default());
    let (voice, _words) = stop_while_recognizing(&model);
    thread::scope(|scope| {
        let disabling = scope.spawn(|| voice.disable());
        thread::sleep(Duration::from_millis(200));
        let is_early = disabling.is_finished() || model.is_freed.load(SeqCst);
        model.finish.open();
        assert!(!is_early);
    });
    assert!(model.is_freed.load(SeqCst) && !model.was_freed_while_running.load(SeqCst));
}

#[test]
fn the_caller_can_call_off_the_wait_for_the_words() {
    let model = Arc::new(Model { honors_cancel: true, ..Default::default() });
    let (_voice, words) = stop_while_recognizing(&model);
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(words.wait(&cancel), Err(Fail::Cancelled));
}

#[test]
fn listening_after_voice_is_off_says_so_plainly() {
    let model = Arc::new(Model { honors_cancel: true, ..Default::default() });
    let (voice, _words) = stop_while_recognizing(&model);
    voice.disable();
    let fail = voice.start_listening(&Cancel::new()).unwrap_err();
    assert!(message(&fail).starts_with("Voice is off."));
}

#[test]
fn nothing_is_downloaded_opened_or_loaded_while_off() {
    let folder = TempFolder::new();
    let mic: Arc<FakeMic> = Arc::default();
    let store = ModelStore {
        folder: folder.path().into(),
        files: shipped_models(),
        web: FakeWeb::new(|_, _, _| panic!("a download while voice is off")),
        silence: SILENCE,
    };
    let voice = voice(store, &mic, &Arc::default(), &Told::default(), || panic!("models loaded while voice is off"));
    let cancel = Cancel::new();
    assert!(message(&voice.start_listening(&cancel).unwrap_err()).starts_with("Voice is off."));
    assert!(message(&voice.stop_listening(&cancel).unwrap_err()).starts_with("Voice is off."));
    assert!(message(&voice.speak("hello", &cancel).unwrap_err()).starts_with("Voice is off."));
    voice.disable();
    assert_eq!(mic.opened.load(SeqCst), 0);
    assert!(!folder.path().exists());
}

/// One sample for each character, at once.
struct Reader;

impl Synthesizer for Reader {
    fn sample_rate(&self) -> u32 {
        16000
    }
    fn synthesize(&self, chunk: &str, _: &str, cancel: &Cancel) -> Outcome<Vec<f32>> {
        cancel.check()?;
        if chunk.contains("unreadable") {
            return Err(Fail::new("no", "the model tripped"));
        }
        Ok(vec![0.1; chunk.len()])
    }
}

fn speaking() -> (LocalVoice, Arc<SilentSpeaker>, Arc<FakeMic>) {
    let (speaker, mic) = (Arc::<SilentSpeaker>::default(), Arc::default());
    let load = || Ok(Engines { voice: Box::new(Reader), ..engines(Arc::<FakeRecognizer>::default(), Arc::<FakeRecognizer>::default()) });
    let voice = voice(no_models(), &mic, &speaker, &Told::default(), load);
    voice.enable(&Cancel::new()).unwrap();
    (voice, speaker, mic)
}

#[test]
fn an_answer_is_spoken_sentence_by_sentence() {
    let (voice, speaker, _) = speaking();
    voice.speak("One. Two two. Three!", &Cancel::new()).unwrap();
    assert_eq!(*speaker.played.lock().unwrap(), [4, 8, 6]);
    let fail = voice.speak("One. This is unreadable.", &Cancel::new()).unwrap_err();
    assert!(message(&fail).contains("the full text is on screen") && fail.to_string().contains("the model tripped"));
    // The user has the floor.
    voice.start_listening(&Cancel::new()).unwrap();
    voice.speak("Not now.", &Cancel::new()).unwrap();
    assert_eq!(speaker.played.lock().unwrap().len(), 4);
}

#[test]
fn speech_ends_when_the_user_starts_talking_or_voice_is_turned_off_or_the_caller_cancels() {
    let (voice, speaker, _) = speaking();
    *speaker.holds.lock().unwrap() = true;
    let cancel = Cancel::new();
    let interrupts: [(&dyn Fn(), Outcome<()>); 3] = [
        (&|| voice.start_listening(&Cancel::new()).unwrap(), Ok(())),
        (&|| cancel.cancel(), Err(Fail::Cancelled)),
        (&|| voice.disable(), Ok(())),
    ];
    for (interrupt, expected) in interrupts {
        speaker.played.lock().unwrap().clear();
        let own = if expected.is_err() { cancel.clone() } else { Cancel::new() };
        thread::scope(|scope| {
            let speaking = scope.spawn(|| voice.speak("Interrupted. Never heard.", &own));
            until(|| !speaker.played.lock().unwrap().is_empty());
            interrupt();
            assert_eq!(speaking.join().unwrap(), expected);
        });
        assert_eq!(speaker.played.lock().unwrap().len(), 1);
        let _ = voice.end_listening();
    }
}
