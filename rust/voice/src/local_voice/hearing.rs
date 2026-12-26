//! What happens to each 30 ms of sound while voice is on: watching for the wake phrase, recording a request, noticing its end, and
//! noticing the user talking over Fuse.

use std::mem;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use fuse_contracts::{Cancel, Fail, Outcome, VoiceEvent};

use super::{Session, Shared};
use crate::detection::{BargeIn, SpeechGate, wake_phrase};
use crate::win::microphone::RATE;

const MAX_LISTEN: usize = RATE * 60;
/// How long after the wake phrase a listen still takes over what was already said.
const CARRY_FOR: usize = RATE * 3 / 2;
/// Makes the recognizer spell the wake phrase the same way every time, so it can be cut off.
const WAKE_PROMPT: &str = "Hey Fuse,";
const WAKE_HEAD: usize = RATE * 3 / 2;
/// Quiet for this long after speech means the user is done.
const END_OF_SPEECH: usize = RATE * 12 / 10;
/// Frames of speech below which nothing was said.
pub const ENOUGH_SPEECH: usize = 5;

/// Everything that changes while voice is on. Kept under the lock of [`Shared::state`].
pub struct Live {
    pub session: Arc<Session>,
    pub microphone: Option<Box<dyn Send>>,
    pub barge_in: BargeIn,
    pub playing: Option<Playback>,
    /// Set while the user is being recorded.
    pub listen: Option<Listen>,
    /// Recognitions started by ended listens.
    pub ending: Vec<JoinHandle<()>>,
    speech: Option<(u64, Cancel)>,
    gate: SpeechGate,
    /// Recognizes what was recorded so far, for partial words or to check for the end.
    checking: Option<JoinHandle<()>>,
    waking: Option<JoinHandle<()>>,
    candidate: Option<Utterance>,
    watch: Watch,
    next_id: u64,
}

/// One recording of the user.
pub struct Listen {
    id: u64,
    pub audio: Vec<f32>,
    pub from_wake: bool,
    /// Frames of speech so far.
    pub voiced: usize,
    /// `voiced` when `result` was asked for.
    pub checked: usize,
    pub result: Option<String>,
    /// Stops recognitions of this recording while it goes on.
    pub cancel: Cancel,
    /// Samples of silence since the last speech.
    quiet: usize,
    has_ended: bool,
    /// Samples at which the words so far are worked out next.
    partial_at: usize,
}

/// Speech that may turn out to have started with the wake phrase.
struct Utterance {
    id: u64,
    audio: Vec<f32>,
    voiced: usize,
    quiet: usize,
    /// Samples heard since the phrase was recognized; `None` while still checking.
    since_wake: Option<usize>,
}

/// Collects the start of each utterance, to be checked for the wake phrase.
#[derive(Default)]
struct Watch {
    window: Vec<f32>,
    /// The last quarter second of silence, so the first consonant is not clipped.
    lead: Vec<f32>,
    voiced: usize,
    silence: usize,
    /// The start of this utterance was checked; the rest of it is not.
    is_skipping: bool,
}

/// What the speaker is playing, to know how loud Fuse itself is.
pub struct Playback {
    samples: Arc<[f32]>,
    rate: usize,
    started: Instant,
}

impl Playback {
    pub fn start(samples: Arc<[f32]>, rate: u32) -> Self {
        Self { samples, rate: rate as usize, started: Instant::now() }
    }

    fn recent_level(&self) -> f32 {
        let at = (self.started.elapsed().as_secs_f64() * self.rate as f64) as usize;
        let to = at.min(self.samples.len());
        let from = at.saturating_sub(self.rate * 3 / 10).min(to);
        self.samples[from..to].chunks((self.rate * 3 / 100).max(1)).map(SpeechGate::level).fold(0.0, f32::max)
    }
}

impl Utterance {
    fn add(&mut self, frame: &[f32], is_speech: bool) {
        if self.audio.len() < MAX_LISTEN {
            self.audio.extend_from_slice(frame);
        }
        self.voiced += usize::from(is_speech);
        self.quiet = if is_speech { 0 } else { self.quiet + frame.len() };
    }
}

fn is_running(thread: &Option<JoinHandle<()>>) -> bool {
    thread.as_ref().is_some_and(|thread| !thread.is_finished())
}

impl Live {
    pub fn new(session: Arc<Session>) -> Self {
        Self {
            session,
            microphone: None,
            barge_in: BargeIn::default(),
            playing: None,
            listen: None,
            ending: vec![],
            speech: None,
            gate: SpeechGate::default(),
            checking: None,
            waking: None,
            candidate: None,
            watch: Watch::default(),
            next_id: 0,
        }
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn start_listening(&mut self) {
        if let Some((_, speech)) = &self.speech {
            speech.cancel();
        }
        if let Some(listen) = &self.listen {
            listen.cancel.cancel();
        }
        // Only right after the wake phrase is there anything to take over; a held key starts empty.
        let woke = self.candidate.take().filter(|candidate| candidate.since_wake.is_some());
        let from_wake = woke.is_some();
        let (audio, voiced, quiet) = woke.map(|woke| (woke.audio, woke.voiced, woke.quiet)).unwrap_or_default();
        self.listen = Some(Listen {
            id: self.new_id(),
            audio,
            from_wake,
            voiced,
            checked: 0,
            result: None,
            cancel: self.session.closing.child(),
            quiet,
            has_ended: false,
            partial_at: RATE * 2,
        });
        self.watch.window.clear();
        self.watch.lead.clear();
    }

    /// Interrupts what is being said.
    pub fn start_speech(&mut self) -> (u64, Cancel) {
        if let Some((_, speech)) = &self.speech {
            speech.cancel();
        }
        self.candidate = None;
        let speech = (self.new_id(), self.session.closing.child());
        self.speech = Some(speech.clone());
        speech
    }

    pub fn end_speech(&mut self, id: u64) {
        self.speech.take_if(|(current, _)| *current == id);
    }

    pub fn threads(&mut self) -> impl Iterator<Item = JoinHandle<()>> {
        self.ending.drain(..).chain(self.checking.take()).chain(self.waking.take())
    }
}

/// The words in the audio, without the wake phrase when it began with one.
pub fn transcribe(session: &Session, audio: &[f32], from_wake: bool, cancel: &Cancel) -> Outcome<String> {
    let text = session.engines.accurate.transcribe(audio, "auto", from_wake.then_some(WAKE_PROMPT), cancel)?;
    Ok(if from_wake { wake_phrase::strip(&text).to_string() } else { text })
}

fn has_wake_phrase(session: &Session, audio: &[f32]) -> Outcome<bool> {
    let has = |audio| Ok(wake_phrase::matches(&session.engines.quick.transcribe(audio, "en", None, &session.closing)?));
    // What follows the phrase can confuse the small model, so the opening is also checked on its own.
    Ok(has(audio)? || audio.len() > WAKE_HEAD && has(&audio[..WAKE_HEAD])?)
}

impl Shared {
    pub fn on_frame(self: &Arc<Self>, session: &Arc<Session>, frame: &[f32]) {
        let level = SpeechGate::level(frame);
        let event = self.with_live(session, |live| {
            let is_speech = live.gate.is_speech(level);
            if live.listen.is_some() {
                return self.record(live, frame, is_speech);
            }
            if let Some((_, speech)) = &live.speech {
                if let Some(playing) = &live.playing
                    && live.barge_in.heard(level, playing.recent_level())
                {
                    speech.cancel();
                }
                return None;
            }
            if let Some(candidate) = &mut live.candidate {
                candidate.add(frame, is_speech);
                if let Some(since) = &mut candidate.since_wake {
                    *since += frame.len();
                    if *since > CARRY_FOR {
                        live.candidate = None;
                    }
                }
            }
            if live.candidate.as_ref().is_none_or(|candidate| candidate.since_wake.is_none()) {
                self.watch(live, frame, is_speech);
            }
            None
        });
        if let Some(event) = event.flatten() {
            (self.parts.listeners.events)(event);
        }
    }

    fn record(self: &Arc<Self>, live: &mut Live, frame: &[f32], is_speech: bool) -> Option<VoiceEvent> {
        let listen = live.listen.as_mut()?;
        if listen.audio.len() < MAX_LISTEN {
            listen.audio.extend_from_slice(frame);
        }
        listen.voiced += usize::from(is_speech);
        listen.quiet = if is_speech { 0 } else { listen.quiet + frame.len() };

        let is_quiet = !listen.has_ended && listen.voiced >= ENOUGH_SPEECH && listen.quiet >= END_OF_SPEECH;
        if is_quiet && !listen.from_wake {
            listen.has_ended = true;
            return Some(VoiceEvent::SpeechEnded);
        }
        if is_running(&live.checking) {
            return None;
        }
        if is_quiet && listen.voiced > listen.checked {
            live.checking = Some(self.check_end(&live.session, listen));
        } else if self.wants_partials.load(Relaxed)
            && !is_quiet
            && listen.voiced >= ENOUGH_SPEECH
            && listen.audio.len() >= listen.partial_at
        {
            listen.partial_at = listen.audio.len() + RATE * 2;
            live.checking = Some(self.tell_partial(&live.session, listen));
        }
        None
    }

    fn tell_partial(self: &Arc<Self>, session: &Arc<Session>, listen: &Listen) -> JoinHandle<()> {
        let (audio, from_wake, cancel) = (listen.audio.clone(), listen.from_wake, listen.cancel.clone());
        self.background(session, move |shared, session| {
            let text = transcribe(session, &audio, from_wake, &cancel)?;
            if !text.is_empty() && !cancel.is_cancelled() {
                (shared.parts.listeners.events)(VoiceEvent::PartialTranscript(text));
            }
            Ok(())
        })
    }

    /// After the wake phrase, silence alone does not mean the request is over: the phrase may have been all that was said so far. The
    /// audio is recognized first, and the end is reported only if words follow it.
    fn check_end(self: &Arc<Self>, session: &Arc<Session>, listen: &mut Listen) -> JoinHandle<()> {
        listen.checked = listen.voiced;
        listen.result = None;
        let (id, voiced, audio, cancel) = (listen.id, listen.voiced, listen.audio.clone(), listen.cancel.clone());
        self.background(session, move |shared, session| {
            let text = transcribe(session, &audio, true, &cancel)?;
            let has_ended = shared.with_live(session, |live| {
                let Some(listen) = live.listen.as_mut().filter(|listen| listen.id == id && listen.voiced == voiced) else { return false };
                listen.has_ended = !text.is_empty();
                listen.result = Some(text);
                listen.has_ended
            });
            if has_ended == Some(true) {
                (shared.parts.listeners.events)(VoiceEvent::SpeechEnded);
            }
            Ok(())
        })
    }

    /// Collects the start of each utterance and checks it for the wake phrase with the small model.
    fn watch(self: &Arc<Self>, live: &mut Live, frame: &[f32], is_speech: bool) {
        let watch = &mut live.watch;
        watch.silence = if is_speech { 0 } else { watch.silence + frame.len() };
        if watch.is_skipping {
            watch.is_skipping = watch.silence < RATE / 2;
            return;
        }
        if watch.window.is_empty() {
            if !is_speech {
                watch.lead.extend_from_slice(frame);
                let extra = watch.lead.len().saturating_sub(RATE / 4);
                watch.lead.drain(..extra);
                return;
            }
            watch.window.extend_from_slice(&watch.lead);
            watch.voiced = 0;
        }
        watch.window.extend_from_slice(frame);
        watch.voiced += usize::from(is_speech);
        let is_finished = watch.silence >= RATE / 2;
        if !is_finished && watch.window.len() < RATE * 2 {
            return;
        }

        let audio = mem::take(&mut watch.window);
        watch.lead.clear();
        watch.is_skipping = !is_finished;
        let (voiced, quiet) = (watch.voiced, watch.silence);
        if audio.len() < RATE / 2 || is_running(&live.waking) {
            return;
        }
        // Everything said from here on is kept until the check is done, so nothing is lost.
        let id = live.new_id();
        live.candidate = Some(Utterance { id, audio: audio.clone(), voiced, quiet, since_wake: None });
        live.waking = Some(self.background(&live.session, move |shared, session| {
            let has_woken = has_wake_phrase(session, &audio)?;
            let is_told = shared.with_live(session, |live| {
                if !has_woken {
                    live.candidate.take_if(|candidate| candidate.id == id);
                    return false;
                }
                if live.listen.is_some() {
                    return false;
                }
                if let Some(candidate) = live.candidate.as_mut().filter(|candidate| candidate.id == id) {
                    candidate.since_wake = Some(0);
                }
                live.watch.window.clear();
                live.watch.is_skipping = false;
                true
            });
            if is_told == Some(true) {
                (shared.parts.listeners.events)(VoiceEvent::WakeWordHeard);
            }
            Ok(())
        }));
    }

    /// Runs a recognition on a thread that turning voice off waits for. Its failure is reported, its cancellation is not.
    fn background(
        self: &Arc<Self>,
        session: &Arc<Session>,
        work: impl FnOnce(&Arc<Self>, &Arc<Session>) -> Outcome<()> + Send + 'static,
    ) -> JoinHandle<()> {
        let (shared, session) = (self.clone(), session.clone());
        thread::spawn(move || {
            if let Err(fail @ Fail::Because { .. }) = work(&shared, &session) {
                let message = "Speech recognition stopped working. Turn voice off and on again.";
                (shared.parts.listeners.failed)(Fail::new(message, fail.to_string()));
            }
        })
    }
}
