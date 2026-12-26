//! What several tests share.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use fuse_contracts::{Cancel, Fail, Outcome, Sink, VoiceEvent};

use crate::local_voice::{Engines, Listeners, LocalVoice, Parts, Speaker};
use crate::model_store::{ModelFile, ModelStore, SILENCE};
use crate::recognizer::Recognizer;
use crate::supertonic::Synthesizer;
use crate::win::microphone::MicEvent;
use crate::win::sha256::Sha256;
use crate::win::web::{Reply, Web};

/// The sentence the user reads.
#[track_caller]
pub fn message(fail: &Fail) -> &str {
    match fail {
        Fail::Because { message, .. } => message,
        Fail::Cancelled => panic!("cancelled, not failed"),
    }
}

#[track_caller]
pub fn until(is_done: impl Fn() -> bool) {
    let started = Instant::now();
    while !is_done() {
        assert!(started.elapsed() < Duration::from_secs(5), "waited too long");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Opens once and stays open.
#[derive(Default)]
pub struct Door(Mutex<bool>, Condvar);

impl Door {
    pub fn open(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }
    pub fn is_open(&self) -> bool {
        *self.0.lock().unwrap()
    }
    pub fn wait(&self) {
        drop(self.1.wait_while(self.0.lock().unwrap(), |is_open| !*is_open).unwrap());
    }
    pub fn wait_or_cancel(&self, cancel: &Cancel) -> Outcome<()> {
        while !self.is_open() {
            cancel.sleep(Duration::from_millis(5))?;
        }
        Ok(())
    }
}

/// A folder of the test's own, not yet made, deleted with everything in it when dropped.
pub struct TempFolder(PathBuf);

impl TempFolder {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        Self(env::temp_dir().join(format!("fuse-voice-tests-{}-{}", process::id(), NEXT.fetch_add(1, Relaxed))))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn file(name: &str, content: &[u8]) -> ModelFile {
    let mut hash = Sha256::new().unwrap();
    hash.add(content).unwrap();
    let url = format!("https://example.test/{name}");
    ModelFile { path: name.into(), url, size: content.len() as u64, sha256: hash.finish().unwrap() }
}

type Answer = dyn Fn(&str, Option<u64>, &Cancel) -> io::Result<Reply> + Send + Sync;

/// Answers every request with a function of the test's.
pub struct FakeWeb(Box<Answer>);

impl FakeWeb {
    pub fn new(answer: impl Fn(&str, Option<u64>, &Cancel) -> io::Result<Reply> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self(Box::new(answer)))
    }
}

impl Web for FakeWeb {
    fn get(&self, url: &str, from: Option<u64>, cancel: &Cancel) -> io::Result<Reply> {
        self.0(url, from, cancel)
    }
}

pub fn reply(status: u16, content: Vec<u8>) -> io::Result<Reply> {
    Ok(Reply { status, body: Box::new(io::Cursor::new(content)) })
}

/// A body that never ends: after its bytes it waits to be cancelled.
pub struct Bytes(io::Cursor<Vec<u8>>, Cancel);

impl Bytes {
    pub fn then_silence(bytes: Vec<u8>, cancel: &Cancel) -> Self {
        Self(io::Cursor::new(bytes), cancel.clone())
    }
}

impl Read for Bytes {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buffer)? {
            0 => {
                let _ = self.1.sleep(Duration::from_secs(60));
                Err(io::Error::other("cancelled"))
            }
            read => Ok(read),
        }
    }
}

/// Stands in for the microphone: the test says what it hears.
#[derive(Default)]
pub struct FakeMic {
    pub sink: Mutex<Option<Sink<MicEvent>>>,
    /// Frames of this level are sent as soon as it opens.
    pub at_start: Option<(f32, usize)>,
    pub refuses: bool,
    pub opened: AtomicU32,
    pub closed: AtomicU32,
}

struct Open(Arc<FakeMic>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.closed.fetch_add(1, Relaxed);
    }
}

impl FakeMic {
    pub fn open(self: &Arc<Self>, sink: Sink<MicEvent>) -> Result<Box<dyn Send>, String> {
        if self.refuses {
            return Err("No device.".into());
        }
        *self.sink.lock().unwrap() = Some(sink);
        self.opened.fetch_add(1, Relaxed);
        if let Some((level, frames)) = self.at_start {
            self.send(level, frames);
        }
        Ok(Box::new(Open(self.clone())))
    }
    pub fn is_open(&self) -> bool {
        self.opened.load(Relaxed) > self.closed.load(Relaxed)
    }
    fn tell(&self, event: MicEvent) {
        let sink = self.sink.lock().unwrap().clone();
        sink.expect("the microphone was never opened")(event);
    }
    pub fn send(&self, level: f32, frames: usize) {
        for _ in 0..frames {
            self.tell(MicEvent::Frame(vec![level; 480]));
        }
    }
    pub fn feed(&self, level: f32, seconds: f64) {
        self.send(level, (seconds * 16000.0 / 480.0) as usize);
    }
    /// Samples as they are, then silence.
    pub fn play(&self, samples: &[f32], silent_frames: usize) {
        for frame in samples.chunks(480) {
            self.tell(MicEvent::Frame(frame.to_vec()));
        }
        self.send(0.0, silent_frames);
    }
    pub fn unplug(&self) {
        self.tell(MicEvent::Broke("Unplugged.".into()));
    }
}

/// Hears whatever the test says, and remembers how long each clip was.
#[derive(Default)]
pub struct FakeRecognizer {
    pub text: Mutex<String>,
    pub lengths: Mutex<Vec<usize>>,
}

impl FakeRecognizer {
    pub fn hearing(text: &str) -> Arc<Self> {
        let fake = Self::default();
        fake.say(text);
        Arc::new(fake)
    }
    pub fn say(&self, text: &str) {
        *self.text.lock().unwrap() = text.into();
    }
    pub fn calls(&self) -> usize {
        self.lengths.lock().unwrap().len()
    }
}

impl Recognizer for FakeRecognizer {
    fn transcribe(&self, samples: &[f32], _: &str, _: Option<&str>, _: &Cancel) -> Outcome<String> {
        self.lengths.lock().unwrap().push(samples.len());
        Ok(self.text.lock().unwrap().clone())
    }
}

impl<T: Recognizer + ?Sized> Recognizer for Arc<T> {
    fn transcribe(&self, samples: &[f32], language: &str, prompt: Option<&str>, cancel: &Cancel) -> Outcome<String> {
        (**self).transcribe(samples, language, prompt, cancel)
    }
}

pub struct Mute;

impl Synthesizer for Mute {
    fn sample_rate(&self) -> u32 {
        16000
    }
    fn synthesize(&self, _: &str, _: &str, _: &Cancel) -> Outcome<Vec<f32>> {
        Ok(vec![])
    }
}

/// Plays nothing and remembers it. While it holds, a sound lasts until it is cancelled.
#[derive(Default)]
pub struct SilentSpeaker {
    pub played: Mutex<Vec<usize>>,
    pub holds: Mutex<bool>,
}

impl Speaker for Arc<SilentSpeaker> {
    fn play(&self, samples: &[f32], _: u32, cancel: &Cancel) -> Outcome<()> {
        self.played.lock().unwrap().push(samples.len());
        let holds = *self.holds.lock().unwrap();
        if holds { cancel.sleep(Duration::from_secs(60)) } else { Ok(()) }
    }
}

/// What the voice told the app.
#[derive(Clone, Default)]
pub struct Told {
    pub events: Arc<Mutex<Vec<VoiceEvent>>>,
    pub failures: Arc<Mutex<Vec<Fail>>>,
}

impl Told {
    pub fn listeners(&self) -> Listeners {
        let (events, failures) = (self.events.clone(), self.failures.clone());
        Listeners {
            events: Arc::new(move |event| events.lock().unwrap().push(event)),
            failed: Arc::new(move |fail| failures.lock().unwrap().push(fail)),
            download: Arc::new(|_| {}),
        }
    }
    pub fn count(&self, event: &VoiceEvent) -> usize {
        self.events.lock().unwrap().iter().filter(|e| *e == event).count()
    }
}

pub fn no_models() -> ModelStore {
    ModelStore { folder: env::temp_dir(), files: vec![], web: FakeWeb::new(|_, _, _| panic!("nothing to download")), silence: SILENCE }
}

/// A voice made of stand-ins, turned off.
pub fn voice(
    store: ModelStore,
    mic: &Arc<FakeMic>,
    speaker: &Arc<SilentSpeaker>,
    told: &Told,
    load: impl Fn() -> Result<Engines, String> + Send + Sync + 'static,
) -> LocalVoice {
    let mic = mic.clone();
    LocalVoice::with_parts(Parts {
        store,
        open_microphone: Box::new(move |sink| mic.open(sink)),
        speaker: Box::new(speaker.clone()),
        load_engines: Box::new(move |_| load()),
        listeners: told.listeners(),
    })
}
