//! The whole path with the real models, sample audio in place of the microphone and a silent speaker. Ignored, because they need the
//! downloaded models and take minutes. To run them:
//!
//! ```sh
//! export FUSE_VOICE_MODELS='D:\heyfuse\.tools\voice' FUSE_VOICE_LIBRARIES='<folder with whisper.dll, ggml-*.dll and onnxruntime.dll>'
//! cargo test -p fuse-voice -- --ignored --nocapture --test-threads 1
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use std::{env, fs};

use fuse_contracts::{Cancel, Fail, Voice, VoiceEvent};

use crate::local_voice::{LocalVoice, Parts, load_models};
use crate::model_store::{ModelStore, SILENCE, shipped_models};
use crate::recognizer::{Recognizer, Whisper};
use crate::supertonic::{Supertonic, Synthesizer};
use crate::testing::{FakeMic, FakeWeb, SilentSpeaker, Told, until};

const SENTENCES: [(&str, &str); 7] = [
    ("vi", "Làm cho tiêu đề to hơn và căn nó theo mép trái của bức ảnh."),
    ("vi", "Cho tôi ba bảng màu cho áp phích quán cà phê."),
    ("vi", "Vì sao trang này trông chật chội, và tôi nên bỏ bớt cái gì?"),
    ("vi", "Chưa đúng, kéo dài cái nút này ra một chút."),
    ("en", "Make the title bigger and align it with the left edge of the picture."),
    ("en", "Give me three color palettes for a coffee shop poster."),
    ("en", "Why does this slide feel crowded, and what should I remove?"),
];

fn folder(variable: &str) -> PathBuf {
    env::var_os(variable).unwrap_or_else(|| panic!("Set {variable}; see the top of model_tests.rs.")).into()
}

fn models() -> PathBuf {
    folder("FUSE_VOICE_MODELS")
}

fn libraries() -> PathBuf {
    folder("FUSE_VOICE_LIBRARIES")
}

struct Real {
    voice: LocalVoice,
    mic: Arc<FakeMic>,
    speaker: Arc<SilentSpeaker>,
    told: Told,
}

impl Real {
    fn enabled() -> Self {
        let (mic, speaker, told) = (Arc::<FakeMic>::default(), Arc::<SilentSpeaker>::default(), Told::default());
        let web = FakeWeb::new(|_, _, _| panic!("a model is missing or changed"));
        let voice = LocalVoice::with_parts(Parts {
            store: ModelStore { folder: models(), files: shipped_models(), web, silence: SILENCE },
            open_microphone: {
                let mic = mic.clone();
                Box::new(move |sink| mic.open(sink))
            },
            speaker: Box::new(speaker.clone()),
            load_engines: Box::new(|store| load_models(store, &libraries())),
            listeners: told.listeners(),
        });
        let started = Instant::now();
        voice.enable(&Cancel::new()).unwrap();
        println!("enable (hash check + load): {:?}", started.elapsed());
        Self { voice, mic, speaker, told }
    }

    fn hear(&self, audio: &[f32]) -> String {
        self.voice.start_listening(&Cancel::new()).unwrap();
        self.mic.play(audio, 10);
        self.voice.stop_listening(&Cancel::new()).unwrap()
    }

    fn wakes(&self) -> usize {
        self.told.count(&VoiceEvent::WakeWordHeard)
    }

    fn wakes_within(&self, before: usize, time: Duration) -> bool {
        let started = Instant::now();
        while self.wakes() == before && started.elapsed() < time {
            thread::sleep(Duration::from_millis(20));
        }
        self.wakes() > before
    }
}

fn sample(name: &str) -> Vec<f32> {
    load(&models().join("samples").join(format!("{name}.wav")))
}

/// What Whisper.net 1.9.1 answered to the same clips with the same models and settings.
#[test]
#[ignore = "needs the downloaded models and native libraries"]
fn whisper_writes_the_same_words_as_the_c_sharp_app() {
    let model = |name, threads| Whisper::load(&libraries(), &models().join("whisper").join(name), threads).unwrap();
    let (small, tiny) = (model("ggml-small.bin", 6), model("ggml-tiny.bin", 2));
    for (is_small, clip, prompt, expected) in [
        (false, "sapi-David-en3", None, "Why does this slide feel crowded? And what should I remove?"),
        (false, "sapi-David-wake1", None, "Hey views."),
        (false, "sapi-David-wake2", None, "Hey fused, make this blue."),
        (false, "sapi-Zira-wake2", None, "Hey fuse, make this blue."),
        (false, "tts-F1-not2", None, "Hey did you see that?"),
        (false, "tts-F1-vi4", None, "Add the chopped green onion, chopped green onion, and mix well."),
        (false, "tts-F1-wake1", None, "Hey, for you."),
        (false, "tts-F1-wake2", None, "Hey FU's make this blue."),
        (false, "tts-M1-vi1", None, "\"Larm\" is called \"Tohun\" and \"Kan\" is called \"Theomepjai\" in the book."),
        (false, "tts-M1-vi3", None, "We shall chanay chong chuch joy, vatoy nin bao bird kesee."),
        (false, "tts-M1-wake2", None, "Hey Fused Make This Blue."),
        (true, "sapi-David-en3", None, "Why does this slide feel crowded, and what should I remove?"),
        (true, "tts-F1-vi1", None, "Làm cho tiêu đề to hơn và cần nó theo mép trái của bước ảnh."),
        (true, "tts-F1-vi2", None, "Cho tôi ba bằng màu cho áp phít quán cà phê."),
        (true, "tts-F1-vi3", None, "Vì sao trang này trông chật chội và tôi nên bỏ bớt cái gì?"),
        (true, "tts-F1-vi4", None, "Chưa đúng, kéo dài cái nút này ra một chút."),
        (true, "sapi-David-wake1", Some("Hey Fuse,"), "Hey Fuse."),
        (true, "tts-M1-wake2", Some("Hey Fuse,"), "Hey Fuse, make this blue."),
    ] {
        let (model, language) = if is_small { (&small, "auto") } else { (&tiny, "en") };
        let heard = model.transcribe(&sample(clip), language, prompt, &Cancel::new()).unwrap();
        // Without its marks: the C# model test records the clips anew, and a comma may come or go.
        let words = |text: &str| text.replace([',', '.', '?'], "");
        assert_eq!(words(&heard), words(expected), "{clip}");
    }
}

#[test]
#[ignore = "needs the downloaded models and native libraries"]
fn what_supertonic_says_is_what_whisper_hears() {
    let real = Real::enabled();
    let tts = Supertonic::load(&libraries(), &models().join("supertonic"), "F1", 6).unwrap();
    for (language, limit) in [("vi", 0.2), ("en", 0.05)] {
        for noise in [None, Some(10.0)] {
            let (mut errors, mut words) = (0, 0);
            for (_, text) in SENTENCES.iter().filter(|(l, _)| *l == language) {
                let started = Instant::now();
                let audio = tts.synthesize(text, language, &Cancel::new()).unwrap();
                let made = started.elapsed();
                let seconds = audio.len() as f64 / f64::from(tts.sample_rate());
                assert!((2.0..8.0).contains(&seconds), "{seconds} s for {text}");
                let mut audio = to_16k(&audio, tts.sample_rate());
                if let Some(noise) = noise {
                    add_noise(&mut audio, noise);
                }
                let started = Instant::now();
                let heard = real.hear(&audio);
                println!("{seconds:.1} s made in {made:?}, recognized in {:?}: {heard}", started.elapsed());
                let (wrong, total) = word_errors(text, &heard);
                errors += wrong;
                words += total;
            }
            println!("{language}, noise {noise:?}: word errors {errors}/{words}");
            assert!((errors as f64) <= words as f64 * limit);
        }
    }
    // Silence must not turn into invented text.
    assert_eq!(real.hear(&[0.0; 48000]), "");
}

#[test]
#[ignore = "needs the downloaded models and native libraries"]
fn the_wake_phrase_is_heard_and_what_follows_it_is_kept() {
    let real = Real::enabled();
    let mut names: Vec<String> = fs::read_dir(models().join("samples"))
        .unwrap()
        .map(|entry| entry.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let (mut hits, mut positives, mut false_alarms) = (0, 0, 0);
    for name in &names {
        let is_wake = name.contains("-wake");
        let before = real.wakes();
        real.mic.play(&sample(name), 40);
        let has_woken = real.wakes_within(before, Duration::from_millis(2500));
        // Outlast the carry-over, which would otherwise swallow the start of the next clip.
        real.mic.send(0.0, 80);
        positives += usize::from(is_wake);
        hits += usize::from(is_wake && has_woken);
        false_alarms += usize::from(!is_wake && has_woken);
    }
    println!("wake phrase: {hits}/{positives} heard, {false_alarms}/{} false alarms", names.len() - positives);
    assert!(hits >= 6 && false_alarms == 0);

    // "Hey Fuse, do X" in one breath: what follows the phrase is kept, the phrase is not.
    let trimmed = |name: &str| {
        let audio = sample(name);
        let is_loud = |s: &f32| s.abs() > 0.02;
        audio[audio.iter().position(is_loud).unwrap()..=audio.iter().rposition(is_loud).unwrap()].to_vec()
    };
    for (audio, expected) in [
        (sample("sapi-David-wake2"), "blue"),
        (sample("sapi-Zira-wake2"), "blue"),
        (sample("sapi-David-wake1"), ""),
        (sample("sapi-Zira-wake1"), ""),
        ([trimmed("sapi-David-wake1"), trimmed("tts-F1-vi2")].concat(), "quán"),
    ] {
        let before = real.wakes();
        real.mic.play(&audio, 20);
        assert!(real.wakes_within(before, Duration::from_secs(5)), "{expected}");
        real.voice.start_listening(&Cancel::new()).unwrap();
        let heard = real.voice.stop_listening(&Cancel::new()).unwrap();
        println!("one breath: {heard:?}");
        assert!(heard.contains(expected) && !heard.contains("Fuse") && heard.is_empty() == expected.is_empty(), "{heard}");
        real.mic.send(0.0, 40);
    }
}

#[test]
#[ignore = "needs the downloaded models and native libraries"]
fn real_speech_stops_when_the_key_is_held_or_voice_is_turned_off() {
    let real = Real::enabled();
    let speak = |text: &str| real.voice.speak(text, &Cancel::new());
    speak("Here are three ideas. Make the title larger. Remove one picture.").unwrap();
    assert_eq!(real.speaker.played.lock().unwrap().len(), 3);
    real.speaker.played.lock().unwrap().clear();
    *real.speaker.holds.lock().unwrap() = true;
    thread::scope(|scope| {
        let speaking = scope.spawn(|| speak("This sentence is interrupted. This one is never heard."));
        until(|| !real.speaker.played.lock().unwrap().is_empty());
        real.voice.start_listening(&Cancel::new()).unwrap();
        speaking.join().unwrap().unwrap();
    });
    assert_eq!(real.speaker.played.lock().unwrap().len(), 1);

    real.voice.stop_listening(&Cancel::new()).unwrap();
    thread::scope(|scope| {
        let speaking = scope.spawn(|| speak("Turning voice off now. Another sentence."));
        thread::sleep(Duration::from_millis(100));
        real.voice.disable();
        speaking.join().unwrap().unwrap();
    });
}

#[test]
#[ignore = "needs the downloaded models and native libraries"]
fn turning_voice_off_in_the_middle_of_a_real_recognition_is_safe() {
    let real = Real::enabled();
    real.voice.start_listening(&Cancel::new()).unwrap();
    real.mic.play(&sample("sapi-David-en1"), 10);
    let words = real.voice.end_listening().unwrap();
    thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    real.voice.disable();
    println!("disable during recognition took {:?}", started.elapsed());
    assert!(matches!(words.wait(&Cancel::new()), Ok(_) | Err(Fail::Cancelled)));
    assert!(real.voice.start_listening(&Cancel::new()).is_err());
}

/// Reads a 16-bit mono WAV file.
fn load(path: &Path) -> Vec<f32> {
    let bytes = fs::read(path).unwrap();
    let number = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let (mut at, mut rate) = (12, 0);
    loop {
        let (name, size) = (&bytes[at..at + 4], number(at + 4) as usize);
        match name {
            b"fmt " => rate = number(at + 12),
            b"data" => {
                let (samples, _) = bytes[at + 8..at + 8 + size].as_chunks();
                let samples: Vec<f32> = samples.iter().map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0).collect();
                return to_16k(&samples, rate);
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
}

/// Windowed-sinc resampling, so downsampled speech is not aliased.
fn to_16k(audio: &[f32], rate: u32) -> Vec<f32> {
    use std::f64::consts::PI;
    const HALF: usize = 24;
    if rate == 16000 {
        return audio.to_vec();
    }
    let step = f64::from(rate) / 16000.0;
    let at = |i: usize| {
        let centre = i as f64 * step;
        let (mut sum, mut weight) = (0.0, 0.0);
        let from = (centre as usize).saturating_sub(HALF);
        for (j, sample) in audio.iter().enumerate().take(centre as usize + HALF + 1).skip(from) {
            let off = j as f64 - centre;
            let x = off / step;
            let sinc = if x == 0.0 { 1.0 } else { (PI * x).sin() / (PI * x) };
            let w = sinc * (0.54 + 0.46 * (PI * off / (HALF + 1) as f64).cos());
            sum += f64::from(*sample) * w;
            weight += w;
        }
        (sum / weight) as f32
    };
    (0..(audio.len() as f64 / step) as usize).map(at).collect()
}

fn add_noise(audio: &mut [f32], snr_db: f32) {
    let amplitude = crate::detection::SpeechGate::level(audio) / 10f32.powf(snr_db / 20.0) * 3f32.sqrt();
    let mut state = 1u32;
    for sample in audio {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *sample += (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * amplitude;
    }
}

/// Words missing, added or wrong, and how many were expected.
fn word_errors(expected: &str, heard: &str) -> (usize, usize) {
    let words = |text: &str| -> Vec<String> {
        let text = text.to_lowercase().replace("colour", "color");
        text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect()
    };
    let (a, b) = (words(expected), words(heard));
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, expected) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, heard) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1).min(row[j] + 1).min(diagonal + usize::from(expected != heard));
            diagonal = above;
        }
    }
    (row[b.len()], a.len())
}
