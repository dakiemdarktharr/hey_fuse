//! Turning voice on and off, listening and speaking. What happens to each microphone frame is in [`hearing`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::thread;
use std::time::Duration;

use fuse_contracts::{Cancel, Fail, Outcome, Sink, Voice, VoiceEvent};

use crate::detection::{BargeIn, SpeechGate};
use crate::model_store::{ModelStore, SILENCE, VoiceDownload, shipped_models};
use crate::recognizer::{Recognizer, Whisper};
use crate::supertonic::{self, Supertonic, Synthesizer};
use crate::turns::Turns;
use crate::win;
use crate::win::microphone::{MicEvent, WinMicrophone};
use crate::win::web::WinWeb;

mod hearing;
#[cfg(test)]
mod listening_tests;
#[cfg(test)]
mod status_tests;

use hearing::{Live, Playback, transcribe};

/// The level [`LocalVoice::mic_level`] must reach for the microphone to count as hearing speech.
pub const SPEECH_LEVEL: f32 = SpeechGate::FLOOR;

/// Fuse speaks its own language, and hears whichever one the user speaks.
const SPOKEN: &str = "en";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceState {
    Off,
    Downloading,
    Loading,
    Ready,
    Failed,
}

/// Where the voice models stand.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceStatus {
    pub state: VoiceState,
    /// Set while bytes are downloading; None while existing files are being checked.
    pub percent: Option<f64>,
    /// The last failure, in the words shown to the user.
    pub problem: Option<String>,
}

impl From<VoiceState> for VoiceStatus {
    fn from(state: VoiceState) -> Self {
        Self { state, percent: None, problem: None }
    }
}

/// Where voice reports what it was not asked. All are called on background threads and must return without waiting for this voice.
#[derive(Clone)]
pub struct Listeners {
    pub events: Sink<VoiceEvent>,
    /// A background failure, such as the microphone being unplugged. Voice stays on but deaf.
    pub failed: Sink<Fail>,
    pub download: Sink<VoiceDownload>,
}

pub trait Speaker: Send + Sync {
    /// Returns when the samples have played. Cancelling stops the sound at once.
    fn play(&self, samples: &[f32], rate: u32, cancel: &Cancel) -> Outcome<()>;
}

struct WinSpeaker;

impl Speaker for WinSpeaker {
    fn play(&self, samples: &[f32], rate: u32, cancel: &Cancel) -> Outcome<()> {
        win::speaker::play(samples, rate, cancel)
    }
}

/// The loaded models.
pub struct Engines {
    /// For what the user says.
    pub accurate: Box<dyn Recognizer>,
    /// For the wake phrase.
    pub quick: Box<dyn Recognizer>,
    pub voice: Box<dyn Synthesizer>,
}

/// Opens the microphone, which records until the returned value is dropped.
type OpenMicrophone = Box<dyn Fn(Sink<MicEvent>) -> Result<Box<dyn Send>, String> + Send + Sync>;

/// Loads the downloaded models. The error is for the log.
type LoadEngines = Box<dyn Fn(&ModelStore) -> Result<Engines, String> + Send + Sync>;

/// What a voice is made of, so that tests can bring their own.
pub struct Parts {
    pub store: ModelStore,
    pub open_microphone: OpenMicrophone,
    pub speaker: Box<dyn Speaker>,
    pub load_engines: LoadEngines,
    pub listeners: Listeners,
}

/// Local speech. Making one touches nothing: models are downloaded and loaded, and the microphone is opened, only by
/// [`Voice::enable`]. Dropping it turns voice off.
pub struct LocalVoice(Arc<Shared>);

struct Shared {
    parts: Parts,
    /// Held while voice is being turned on or off, or its open microphone is tested.
    lifecycle: Turns,
    speaking: Turns,
    wants_partials: AtomicBool,
    state: Mutex<State>,
    /// The microphone test that listens along while voice is on.
    level_test: Mutex<Option<Sink<MicEvent>>>,
}

struct State {
    status: VoiceStatus,
    /// Set while voice is on.
    live: Option<Live>,
}

/// What the threads of one turn of voice being on share. The models are freed with the last of them.
struct Session {
    engines: Engines,
    closing: Cancel,
}

/// A recognition that may still be running, from [`LocalVoice::end_listening`]. Dropping it does not stop the recognition.
pub struct Recognition(Words);

enum Words {
    Known(String),
    Coming { words: mpsc::Receiver<Outcome<String>>, work: Cancel },
}

impl Recognition {
    /// The words, or "" when nothing was said. Turning voice off meanwhile gives [`Fail::Cancelled`].
    pub fn wait(self, cancel: &Cancel) -> Outcome<String> {
        let (words, work) = match self.0 {
            Words::Known(words) => return Ok(words),
            Words::Coming { words, work } => (words, work),
        };
        let _on_cancel = cancel.on_cancel(move || work.cancel());
        let words = words.recv().unwrap_or_else(|_| Err(Fail::new("The recognition ended without an answer.", "Its thread panicked.")));
        words.map_err(|e| reworded(e, "Speech recognition failed. Say it again or type it."))
    }
}

/// A failure of one part in the words that fit what the user was doing. The part's own words go to the log.
fn reworded(fail: Fail, message: &str) -> Fail {
    if fail.is_cancelled() { fail } else { Fail::new(message, fail.to_string()) }
}

fn no_microphone(why: String) -> Fail {
    Fail::new(
        "The microphone is not available. Plug one in and allow microphone access in Windows Settings, then turn voice on again.",
        why,
    )
}

fn voice_is_off() -> Fail {
    Fail::new("Voice is off. Turn it on in Settings, or type instead.", "Voice was used while it is off.")
}

impl LocalVoice {
    /// `libraries` holds `whisper.dll` with its three `ggml-*.dll` and `onnxruntime.dll`: the folder of Fuse's own program.
    pub fn new(model_folder: PathBuf, libraries: PathBuf, listeners: Listeners) -> Self {
        Self::with_parts(Parts {
            store: ModelStore { folder: model_folder, files: shipped_models(), web: Arc::new(WinWeb), silence: SILENCE },
            open_microphone: Box::new(|sink| Ok(Box::new(WinMicrophone::open(sink)?))),
            speaker: Box::new(WinSpeaker),
            load_engines: Box::new(move |store| load_models(store, &libraries)),
            listeners,
        })
    }

    pub(crate) fn with_parts(parts: Parts) -> Self {
        Self(Arc::new(Shared {
            parts,
            lifecycle: Turns::default(),
            speaking: Turns::default(),
            wants_partials: AtomicBool::new(false),
            state: Mutex::new(State { status: VoiceState::Off.into(), live: None }),
            level_test: Mutex::new(None),
        }))
    }

    pub fn status(&self) -> VoiceStatus {
        self.0.state.lock().unwrap().status.clone()
    }

    /// Whether to work out the words while the user is still speaking, for [`VoiceEvent::PartialTranscript`]. Off at first: each time
    /// costs a full recognition.
    pub fn want_partials(&self, wants: bool) {
        self.0.wants_partials.store(wants, Relaxed);
    }

    /// Listens for `duration` and returns the loudest moment heard (0 to 1; compare with [`SPEECH_LEVEL`]). Uses the open microphone
    /// when voice is on, otherwise opens one just for the test. `live` gets each 30 ms level, for a moving bar. Nothing is recorded or
    /// kept.
    pub fn mic_level(&self, duration: Duration, live: Option<Sink<f32>>, cancel: &Cancel) -> Outcome<f32> {
        let shared = &*self.0;
        let is_on = || shared.state.lock().unwrap().live.is_some();
        // Only the open microphone needs voice to stay as it is. Turning voice on can take a whole download, too long to wait for.
        let turn = if is_on() { Some(shared.lifecycle.wait(cancel)?) } else { None };
        // It may have been turned off during the wait.
        let is_shared = turn.is_some() && is_on();
        let peak = Arc::new(Mutex::new(0f32));
        let broke = Arc::new(Mutex::new(None));
        // Cancelled by the caller, or by the microphone breaking.
        let ended = cancel.child();
        let sink: Sink<MicEvent> = {
            let (peak, broke, ended) = (peak.clone(), broke.clone(), ended.clone());
            Arc::new(move |event| match event {
                MicEvent::Frame(frame) => {
                    let level = SpeechGate::level(&frame);
                    {
                        let mut peak = peak.lock().unwrap();
                        *peak = peak.max(level);
                    }
                    if let Some(live) = &live {
                        live(level);
                    }
                }
                MicEvent::Broke(why) => {
                    broke.lock().unwrap().get_or_insert(why);
                    ended.cancel();
                }
            })
        };
        let own = if is_shared {
            *shared.level_test.lock().unwrap() = Some(sink);
            None
        } else {
            Some((shared.parts.open_microphone)(sink).map_err(no_microphone)?)
        };
        let waited = ended.sleep(duration);
        if is_shared {
            *shared.level_test.lock().unwrap() = None;
        }
        drop(own);
        if let Some(why) = broke.lock().unwrap().take() {
            return Err(no_microphone(why));
        }
        waited?;
        let peak = *peak.lock().unwrap();
        Ok(peak)
    }

    /// Ends the listen without waiting for its words. The audio is taken by this call, so the next [`Voice::start_listening`] may
    /// follow at once and loses none of the words that follow.
    pub fn end_listening(&self) -> Outcome<Recognition> {
        let mut state = self.0.state.lock().unwrap();
        let live = state.live.as_mut().ok_or_else(voice_is_off)?;
        let Some(listen) = live.listen.take() else { return Ok(Recognition(Words::Known(String::new()))) };
        listen.cancel.cancel();
        // Whisper invents sentences from silence, so silence is never sent to it.
        if listen.voiced < hearing::ENOUGH_SPEECH {
            return Ok(Recognition(Words::Known(String::new())));
        }
        // Already recognized while checking for the end of speech, and nothing was said since.
        if let Some(known) = listen.result.filter(|_| listen.checked == listen.voiced) {
            return Ok(Recognition(Words::Known(known)));
        }
        let (session, work) = (live.session.clone(), live.session.closing.child());
        let (answer, words) = mpsc::channel();
        let recognition = Recognition(Words::Coming { words, work: work.clone() });
        // Started under the lock, so turning voice off cannot slip in between and miss it.
        live.ending.retain(|thread| !thread.is_finished());
        live.ending.push(thread::spawn(move || {
            let words = work.check().and_then(|()| transcribe(&session, &listen.audio, listen.from_wake, &work));
            // Nobody may be waiting any more.
            let _ = answer.send(words);
        }));
        Ok(recognition)
    }
}

pub(crate) fn load_models(store: &ModelStore, libraries: &Path) -> Result<Engines, String> {
    let threads = thread::available_parallelism().map_or(2, |cores| (cores.get() / 2).clamp(2, 8));
    Ok(Engines {
        accurate: Box::new(Whisper::load(libraries, &store.path_of("whisper/ggml-small.bin"), threads)?),
        quick: Box::new(Whisper::load(libraries, &store.path_of("whisper/ggml-tiny.bin"), 2)?),
        voice: Box::new(Supertonic::load(libraries, &store.path_of("supertonic"), "F1", threads)?),
    })
}

impl Voice for LocalVoice {
    fn enable(&self, cancel: &Cancel) -> Outcome<()> {
        let shared = &self.0;
        let _turn = shared.lifecycle.wait(cancel)?;
        if shared.state.lock().unwrap().live.is_some() {
            return Ok(());
        }
        let turned_on = shared.turn_on(cancel);
        shared.set_status(match &turned_on {
            Ok(()) => VoiceState::Ready.into(),
            Err(Fail::Cancelled) => VoiceState::Off.into(),
            Err(Fail::Because { message, .. }) => VoiceStatus { state: VoiceState::Failed, percent: None, problem: Some(message.clone()) },
        });
        turned_on
    }

    /// Waits until speech and recognition have left the models, and frees them.
    fn disable(&self) {
        self.0.turn_off();
    }

    fn start_listening(&self, cancel: &Cancel) -> Outcome<()> {
        cancel.check()?;
        self.0.state.lock().unwrap().live.as_mut().ok_or_else(voice_is_off)?.start_listening();
        Ok(())
    }

    fn stop_listening(&self, cancel: &Cancel) -> Outcome<String> {
        self.end_listening()?.wait(cancel)
    }

    /// Also returns, without a failure, when the user interrupts it or voice is turned off.
    fn speak(&self, text: &str, cancel: &Cancel) -> Outcome<()> {
        let shared = &self.0;
        let (session, id, speech) = {
            let mut state = shared.state.lock().unwrap();
            let live = state.live.as_mut().ok_or_else(voice_is_off)?;
            // Holding the key means the user has the floor.
            if live.listen.is_some() {
                return Ok(());
            }
            let (id, speech) = live.start_speech();
            (live.session.clone(), id, speech)
        };
        let _on_cancel = {
            let speech = speech.clone();
            cancel.on_cancel(move || speech.cancel())
        };
        let said = shared.say(session, id, &speech, text);
        match said {
            Err(Fail::Cancelled) if !cancel.is_cancelled() => Ok(()),
            said => said.map_err(|e| {
                reworded(e, "Could not read the answer aloud. Check your speakers or headphones; the full text is on screen.")
            }),
        }
    }
}

impl Drop for LocalVoice {
    fn drop(&mut self) {
        self.0.turn_off();
    }
}

impl Shared {
    fn set_status(&self, status: VoiceStatus) {
        self.state.lock().unwrap().status = status;
    }

    /// Does something with what is live, unless voice was turned off or on again since `session` began.
    fn with_live<T>(&self, session: &Arc<Session>, act: impl FnOnce(&mut Live) -> T) -> Option<T> {
        let mut state = self.state.lock().unwrap();
        state.live.as_mut().filter(|live| Arc::ptr_eq(&live.session, session)).map(act)
    }

    fn turn_on(self: &Arc<Self>, cancel: &Cancel) -> Outcome<()> {
        self.set_status(VoiceState::Downloading.into());
        let track = |download: VoiceDownload| {
            // How it ended is said by whoever ended it.
            if !download.has_stopped {
                let done = download.bytes_done as f64 * 100.0 / download.total_bytes.max(1) as f64;
                self.set_status(VoiceStatus { state: VoiceState::Downloading, percent: Some(done.min(100.0)), problem: None });
            }
            (self.parts.listeners.download)(download);
        };
        self.parts.store.ensure(&track, cancel)?;

        self.set_status(VoiceState::Loading.into());
        cancel.check()?;
        let engines = (self.parts.load_engines)(&self.parts.store).map_err(|why| {
            Fail::new("Could not load the voice models. Close some apps to free memory and turn voice on again. You can still type.", why)
        })?;
        // Loading takes seconds and does not stop halfway. Turned off meanwhile, the microphone must not open, not even for a moment.
        cancel.check()?;
        let session = Arc::new(Session { engines, closing: Cancel::new() });
        // Live before the microphone opens, so that its first frame is heard.
        self.state.lock().unwrap().live = Some(Live::new(session.clone()));
        let opened = (self.parts.open_microphone)(self.hear(&session));
        let mut state = self.state.lock().unwrap();
        match opened {
            Ok(microphone) => {
                if let Some(live) = &mut state.live {
                    live.microphone = Some(microphone);
                }
                Ok(())
            }
            Err(why) => {
                let live = state.live.take();
                drop(state);
                drop(live);
                Err(no_microphone(why))
            }
        }
    }

    /// Where the microphone's events go. It holds nothing alive: the microphone itself belongs to what is live.
    fn hear(self: &Arc<Self>, session: &Arc<Session>) -> Sink<MicEvent> {
        let (shared, session): (Weak<Self>, Weak<Session>) = (Arc::downgrade(self), Arc::downgrade(session));
        Arc::new(move |event| {
            let (Some(shared), Some(session)) = (shared.upgrade(), session.upgrade()) else { return };
            match &event {
                MicEvent::Frame(frame) => shared.on_frame(&session, frame),
                MicEvent::Broke(why) => (shared.parts.listeners.failed)(no_microphone(why.clone())),
            }
            let level_test = shared.level_test.lock().unwrap().clone();
            if let Some(level_test) = level_test {
                level_test(event);
            }
        })
    }

    fn turn_off(&self) {
        let _turn = self.lifecycle.wait_always();
        let live = {
            let mut state = self.state.lock().unwrap();
            state.status = VoiceState::Off.into();
            state.live.take()
        };
        let Some(mut live) = live else { return };
        live.session.closing.cancel();
        // Not under the lock: the microphone's thread may be waiting for it.
        drop(live.microphone.take());
        // Speech and recognition were told to stop; none may still be using a model when it is freed.
        let _speaking = self.speaking.wait_always();
        for thread in live.threads() {
            // A panic in it has nothing to add here.
            let _ = thread.join();
        }
    }

    /// Reads the text aloud in chunks, making each one while the one before it plays.
    fn say(&self, session: Arc<Session>, id: u64, speech: &Cancel, text: &str) -> Outcome<()> {
        let turn = self.speaking.wait(speech);
        // Given up before the turn ends, so that whoever waits for the turn may free the models.
        let session = session;
        if let Err(fail) = turn.as_ref() {
            self.with_live(&session, |live| live.end_speech(id));
            return Err(fail.clone());
        }
        self.with_live(&session, |live| live.barge_in = BargeIn::default());
        let chunks = supertonic::split(text);
        let voice = &session.engines.voice;
        let said = thread::scope(|scope| {
            let make = |i: usize| chunks.get(i).map(|chunk| scope.spawn(move || voice.synthesize(chunk, SPOKEN, speech)));
            let play_all = || {
                let mut next = make(0);
                let mut made = 0;
                while let Some(chunk) = next {
                    let samples =
                        chunk.join().unwrap_or_else(|_| Err(Fail::new("The speech model gave no answer.", "Its thread panicked.")))?;
                    let samples: Arc<[f32]> = samples.into();
                    made += 1;
                    next = make(made);
                    let rate = voice.sample_rate();
                    self.with_live(&session, |live| live.playing = Some(Playback::start(samples.clone(), rate)));
                    self.parts.speaker.play(&samples, rate, speech)?;
                    self.with_live(&session, |live| live.playing = None);
                }
                Ok(())
            };
            let said = play_all();
            self.with_live(&session, |live| live.end_speech(id));
            // A chunk still being made must finish before the models can be freed; the scope waits for it.
            speech.cancel();
            said
        });
        self.with_live(&session, |live| live.playing = None);
        said
    }
}
