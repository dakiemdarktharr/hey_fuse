use std::fs;
use std::io;
use std::time::Instant;

use super::*;
use crate::testing::{Door, FakeMic, FakeRecognizer, FakeWeb, Mute, TempFolder, Told, file, message, reply, until, voice};

fn small() -> Vec<u8> {
    (0..3000).map(|i| i as u8).collect()
}

fn large() -> Vec<u8> {
    (0..9000).map(|i| (i * 7) as u8).collect()
}

/// Serves the small file; the large one hangs until released, or fails.
#[derive(Default)]
struct Server {
    release: Door,
    asked: Door,
    fails: bool,
}

struct Setup {
    folder: TempFolder,
    server: Arc<Server>,
    mic: Arc<FakeMic>,
    told: Told,
}

impl Setup {
    fn new(server: Server, mic: FakeMic) -> Self {
        Self { folder: TempFolder::new(), server: Arc::new(server), mic: Arc::new(mic), told: Told::default() }
    }

    fn voice(&self, before_load: impl Fn() + Send + Sync + 'static) -> LocalVoice {
        let server = self.server.clone();
        let web = FakeWeb::new(move |url, _, cancel| {
            if url.ends_with("small.bin") {
                return reply(200, small());
            }
            if server.fails {
                return reply(404, vec![]);
            }
            server.asked.open();
            server.release.wait_or_cancel(cancel).map_err(io::Error::other)?;
            reply(200, large())
        });
        let files = vec![file("small.bin", &small()), file("large.bin", &large())];
        let store = ModelStore { folder: self.folder.path().into(), files, web, silence: SILENCE };
        voice(store, &self.mic, &Arc::default(), &self.told, move || {
            before_load();
            let deaf = || Box::new(FakeRecognizer::hearing(""));
            Ok(Engines { accurate: deaf(), quick: deaf(), voice: Box::new(Mute) })
        })
    }
}

#[test]
fn goes_from_off_through_downloading_and_loading_to_ready_and_back_to_off() {
    let setup = Setup::new(Server::default(), FakeMic::default());
    let (loading, load) = (Arc::new(Door::default()), Arc::new(Door::default()));
    let voice = {
        let (loading, load) = (loading.clone(), load.clone());
        setup.voice(move || {
            loading.open();
            load.wait();
        })
    };
    assert_eq!(voice.status(), VoiceState::Off.into());

    thread::scope(|scope| {
        let enabling = scope.spawn(|| voice.enable(&Cancel::new()));
        until(|| setup.server.asked.is_open());
        let downloading = voice.status();
        setup.server.release.open();
        until(|| loading.is_open());
        let while_loading = voice.status();
        load.open();
        enabling.join().unwrap().unwrap();
        assert_eq!(downloading.state, VoiceState::Downloading);
        // The small file is done, the large one is still coming.
        assert!((downloading.percent.unwrap() - 25.0).abs() < 0.001);
        assert_eq!(while_loading.state, VoiceState::Loading);
    });
    assert_eq!(voice.status(), VoiceState::Ready.into());
    assert!(setup.mic.is_open());

    voice.disable();
    assert_eq!(voice.status().state, VoiceState::Off);
    assert!(!setup.mic.is_open());
}

#[test]
fn turned_off_while_loading_it_never_opens_the_microphone() {
    let setup = Setup::new(Server::default(), FakeMic::default());
    setup.server.release.open();
    let off = Cancel::new();
    let voice = {
        let off = off.clone();
        setup.voice(move || off.cancel())
    };
    assert_eq!(voice.enable(&off), Err(Fail::Cancelled));
    assert!(setup.mic.sink.lock().unwrap().is_none());
    assert_eq!(voice.status(), VoiceState::Off.into());
    // Turned on again, it listens.
    voice.enable(&Cancel::new()).unwrap();
    assert!(setup.mic.is_open());
}

#[test]
fn a_failed_download_is_reported_with_the_users_message() {
    let setup = Setup::new(Server { fails: true, ..Default::default() }, FakeMic::default());
    let voice = setup.voice(|| {});
    let fail = voice.enable(&Cancel::new()).unwrap_err();
    let status = voice.status();
    assert_eq!(status.state, VoiceState::Failed);
    assert_eq!(status.problem.as_deref(), Some(message(&fail)));
    assert!(message(&fail).contains("large.bin"));
}

#[test]
fn cancelling_the_download_leaves_voice_off() {
    let setup = Setup::new(Server::default(), FakeMic::default());
    let voice = setup.voice(|| {});
    let cancel = Cancel::new();
    thread::scope(|scope| {
        let enabling = scope.spawn(|| voice.enable(&cancel));
        until(|| setup.server.asked.is_open());
        cancel.cancel();
        assert_eq!(enabling.join().unwrap(), Err(Fail::Cancelled));
    });
    assert_eq!(voice.status().state, VoiceState::Off);
}

#[test]
fn a_microphone_that_will_not_open_leaves_voice_failed_and_off() {
    let setup = Setup::new(Server::default(), FakeMic { refuses: true, ..Default::default() });
    setup.server.release.open();
    let voice = setup.voice(|| {});
    assert!(message(&voice.enable(&Cancel::new()).unwrap_err()).contains("microphone"));
    assert_eq!(voice.status().state, VoiceState::Failed);
    assert!(voice.start_listening(&Cancel::new()).is_err());
}

#[test]
fn testing_the_microphone_with_voice_off_opens_it_only_for_the_test() {
    let setup = Setup::new(Server::default(), FakeMic { at_start: Some((0.25, 3)), ..Default::default() });
    let voice = setup.voice(|| {});
    let live = Arc::new(Mutex::new(vec![]));
    let sink: Sink<f32> = {
        let live = live.clone();
        Arc::new(move |level| live.lock().unwrap().push(level))
    };
    let level = voice.mic_level(Duration::from_millis(50), Some(sink), &Cancel::new()).unwrap();
    assert!((level - 0.25).abs() < 0.0001 && level > SPEECH_LEVEL);
    assert_eq!(live.lock().unwrap().len(), 3);
    assert!(setup.mic.opened.load(Relaxed) == 1 && !setup.mic.is_open());
    // Nothing was downloaded or loaded for the test.
    assert!(!setup.folder.path().exists());
    assert_eq!(voice.status().state, VoiceState::Off);
}

#[test]
fn testing_the_microphone_does_not_wait_for_the_download() {
    let setup = Setup::new(Server::default(), FakeMic { at_start: Some((0.25, 3)), ..Default::default() });
    let voice = setup.voice(|| {});
    let cancel = Cancel::new();
    thread::scope(|scope| {
        let enabling = scope.spawn(|| voice.enable(&cancel));
        until(|| setup.server.asked.is_open());
        let testing = scope.spawn(|| voice.mic_level(Duration::from_millis(50), None, &Cancel::new()));
        let started = Instant::now();
        while !testing.is_finished() && started.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(5));
        }
        let (is_done, state) = (testing.is_finished(), voice.status().state);
        // Before anything is asserted, or a failure would wait for the download for ever.
        cancel.cancel();
        assert_eq!(enabling.join().unwrap(), Err(Fail::Cancelled));
        assert!(is_done);
        assert_eq!(state, VoiceState::Downloading);
        assert!((testing.join().unwrap().unwrap() - 0.25).abs() < 0.0001);
    });
}

#[test]
fn the_level_of_silence_is_below_speech() {
    let setup = Setup::new(Server::default(), FakeMic { at_start: Some((0.002, 3)), ..Default::default() });
    let level = setup.voice(|| {}).mic_level(Duration::from_millis(20), None, &Cancel::new()).unwrap();
    assert!(level > 0.0 && level < SPEECH_LEVEL);
}

#[test]
fn testing_the_microphone_with_voice_on_listens_to_the_open_one_and_leaves_it_open() {
    let setup = Setup::new(Server::default(), FakeMic::default());
    setup.server.release.open();
    let voice = setup.voice(|| {});
    voice.enable(&Cancel::new()).unwrap();
    thread::scope(|scope| {
        let testing = scope.spawn(|| voice.mic_level(Duration::from_millis(300), None, &Cancel::new()));
        thread::sleep(Duration::from_millis(50));
        setup.mic.send(0.5, 2);
        assert!((testing.join().unwrap().unwrap() - 0.5).abs() < 0.0001);
    });
    assert!(setup.mic.opened.load(Relaxed) == 1 && setup.mic.is_open());
    assert_eq!(voice.status().state, VoiceState::Ready);
}

#[test]
fn testing_a_microphone_that_will_not_open_fails_with_a_plain_message() {
    let setup = Setup::new(Server::default(), FakeMic { refuses: true, ..Default::default() });
    let fail = setup.voice(|| {}).mic_level(Duration::from_secs(2), None, &Cancel::new()).unwrap_err();
    assert!(message(&fail).contains("microphone"));
}

#[test]
fn a_microphone_that_breaks_during_the_test_fails_at_once() {
    let setup = Setup::new(Server::default(), FakeMic { at_start: Some((0.1, 3)), ..Default::default() });
    let voice = setup.voice(|| {});
    thread::scope(|scope| {
        let testing = scope.spawn(|| voice.mic_level(Duration::from_secs(30), None, &Cancel::new()));
        until(|| setup.mic.is_open());
        setup.mic.unplug();
        until(|| testing.is_finished());
        assert!(message(&testing.join().unwrap().unwrap_err()).contains("microphone"));
    });
    assert!(!setup.mic.is_open());
}

#[test]
fn a_microphone_that_breaks_while_voice_is_on_is_reported_once_and_voice_stays_on() {
    let setup = Setup::new(Server::default(), FakeMic::default());
    setup.server.release.open();
    let voice = setup.voice(|| {});
    voice.enable(&Cancel::new()).unwrap();
    setup.mic.unplug();
    assert!(message(&setup.told.failures.lock().unwrap()[0]).contains("microphone"));
    assert_eq!(voice.status().state, VoiceState::Ready);
    assert!(fs::exists(setup.folder.path().join("large.bin")).unwrap());
}
