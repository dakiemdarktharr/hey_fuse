//! Keeps voice in step with the settings and lets one listener at a time use the microphone. Calls reach the voice module strictly in
//! order, but a new listener does not wait for the words of the one before it to be worked out.

use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use fuse_contracts::{Cancel, Fail, Outcome, Sink, Voice};
use fuse_voice::LocalVoice;

use crate::jobs::{Job, Later};

/// Words that are still being worked out. Calling it waits for them.
pub type Words = Box<dyn FnOnce(&Cancel) -> Outcome<String> + Send>;

/// The voice module, or a stand-in in tests.
pub trait Speech: Voice {
    /// Ends the listen without waiting for its words, so that the next may follow at once.
    fn end_listening(&self) -> Outcome<Words>;
    /// Whether to tell what is heard while the user is still speaking, which costs work.
    fn want_partials(&self, wants: bool);
}

impl Speech for LocalVoice {
    fn end_listening(&self) -> Outcome<Words> {
        let words = self.end_listening()?;
        Ok(Box::new(move |cancel| words.wait(cancel)))
    }
    fn want_partials(&self, wants: bool) {
        self.want_partials(wants);
    }
}

#[derive(Clone)]
pub struct Ears(Arc<Shared>);

struct Shared {
    voice: Arc<dyn Speech>,
    on_failed: Sink<Fail>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The last call to the voice module; the next one starts after it.
    queue: Job,
    enabling: Cancel,
    is_wanted: bool,
    is_ready: bool,
    /// The listen that has the microphone.
    current: Option<Listener>,
    last_id: u64,
}

/// One turn at the microphone.
#[derive(Clone)]
pub struct Listener {
    id: u64,
    begun: Later<Outcome<()>>,
}

/// What a listen heard, still to be waited for.
pub struct Heard(Option<Later<Outcome<Slot>>>);

type Slot = Arc<Mutex<Option<Words>>>;

impl State {
    /// Runs after everything asked before it. Whoever asked sees its failure.
    fn enqueue<T: Clone + Send + 'static>(&mut self, call: impl FnOnce() -> T + Send + 'static) -> Later<T> {
        let before = self.queue.clone();
        let asked = Later::start(move || {
            before.join();
            call()
        });
        self.queue = asked.job();
        asked
    }
}

impl Ears {
    pub fn new(voice: Arc<dyn Speech>, on_failed: Sink<Fail>) -> Self {
        Self(Arc::new(Shared { voice, on_failed, state: Mutex::default() }))
    }

    pub fn is_ready(&self) -> bool {
        self.0.state.lock().unwrap().is_ready
    }

    /// Turns voice on or off. Turning it off and on again tries again after a failure.
    pub fn set(&self, wanted: bool) {
        let before = {
            let mut state = self.0.state.lock().unwrap();
            if state.is_wanted == wanted {
                return;
            }
            (state.is_wanted, state.is_ready, state.current) = (wanted, false, None);
            let stop = Cancel::new();
            let (shared, token) = (self.0.clone(), stop.clone());
            state.enqueue(move || {
                shared.voice.disable();
                if !wanted {
                    return;
                }
                match shared.voice.enable(&token) {
                    Ok(()) => {
                        let mut state = shared.state.lock().unwrap();
                        state.is_ready = !token.is_cancelled();
                    }
                    Err(e) if token.is_cancelled() && e.is_cancelled() => {}
                    Err(e) => (shared.on_failed)(e),
                }
            });
            std::mem::replace(&mut state.enabling, stop)
        };
        before.cancel();
    }

    /// Starts listening and takes over from whoever was. None when voice is off or still loading.
    pub fn begin(&self) -> Option<Listener> {
        let mut state = self.0.state.lock().unwrap();
        if !state.is_ready {
            return None;
        }
        let replaces = state.current.is_some();
        let shared = self.0.clone();
        let begun = state.enqueue(move || {
            if replaces {
                shared.drop_words();
            }
            shared.voice.start_listening(&Cancel::new())
        });
        state.last_id += 1;
        let listener = Listener { id: state.last_id, begun };
        state.current = Some(listener.clone());
        Some(listener)
    }

    /// Stops listening. What it gives is empty when nothing was said, or when another listener took over.
    pub fn end(&self, listener: Option<Listener>) -> Heard {
        let mut state = self.0.state.lock().unwrap();
        let Some(mine) = listener.filter(|mine| state.current.as_ref().is_some_and(|current| current.id == mine.id)) else {
            return Heard(None);
        };
        state.current = None;
        let shared = self.0.clone();
        // The words are not waited for here: working them out takes seconds, and the next hold is queued behind this.
        Heard(Some(state.enqueue(move || {
            mine.begun.wait(&Cancel::new())??;
            Ok(Arc::new(Mutex::new(Some(shared.voice.end_listening()?))))
        })))
    }

    /// Whether to tell what is heard while the user is still speaking.
    pub fn want_partials(&self, wants: bool) {
        self.0.voice.want_partials(wants);
    }

    #[cfg(test)]
    pub fn queue(&self) -> Job {
        self.0.state.lock().unwrap().queue.clone()
    }
}

impl Shared {
    /// For words nobody waits for any more.
    fn drop_words(self: &Arc<Self>) {
        let shared = self.clone();
        let tell = move |e: Fail| {
            if !e.is_cancelled() {
                (shared.on_failed)(e);
            }
        };
        match self.voice.end_listening() {
            Err(e) => tell(e),
            Ok(words) => drop(thread::spawn(move || words(&Cancel::new()).map_err(tell))),
        }
    }
}

impl Heard {
    /// Whether there was a listen to end.
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    pub fn wait(self, cancel: &Cancel) -> Outcome<String> {
        let Some(stopped) = self.0 else { return Ok(String::new()) };
        let words = stopped.wait(cancel)??.lock().unwrap().take();
        match words.map(|words| words(cancel)) {
            Some(Ok(words)) => Ok(words.trim().to_owned()),
            // Voice was turned off while the words were being worked out.
            Some(Err(e)) if e.is_cancelled() && !cancel.is_cancelled() => Ok(String::new()),
            Some(Err(e)) => Err(e),
            None => Ok(String::new()),
        }
    }
}

/// Whether the user is still talking, as the microphone tells it while Fuse listens hands-free.
#[derive(Default)]
pub struct Talk {
    heard: Mutex<(HasSpoken, IsQuiet)>,
    changed: Condvar,
}

type HasSpoken = bool;
type IsQuiet = bool;

impl Talk {
    pub fn on_words(&self) {
        self.heard.lock().unwrap().0 = true;
        self.changed.notify_all();
    }

    pub fn on_quiet(&self) {
        self.heard.lock().unwrap().1 = true;
        self.changed.notify_all();
    }

    /// Returns when the user stops talking, or has not begun in time.
    pub fn wait_for_end(self: &Arc<Self>, patience: Duration, cancel: &Cancel) -> Outcome<()> {
        const LONGEST: Duration = Duration::from_secs(60);
        let talk = self.clone();
        let _wake = cancel.on_cancel(move || {
            // Under the lock, so that a thread between its check and its wait is not missed.
            let _heard = talk.heard.lock().unwrap();
            talk.changed.notify_all();
        });
        let mut until = Instant::now() + patience;
        let mut is_longer = false;
        let mut heard = self.heard.lock().unwrap();
        loop {
            cancel.check()?;
            let left = until.saturating_duration_since(Instant::now());
            match *heard {
                (_, true) => return Ok(()),
                (true, false) if left.is_zero() && !is_longer => (until, is_longer) = (Instant::now() + LONGEST, true),
                _ if left.is_zero() => return Ok(()),
                _ => heard = self.changed.wait_timeout(heard, left).unwrap().0,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeVoice;
    use crate::testing::{self, held};

    fn ears(voice: &FakeVoice) -> (Ears, Arc<testing::Shared<Vec<Fail>>>) {
        let failures = Arc::<testing::Shared<Vec<Fail>>>::default();
        let told = failures.clone();
        let ears = Ears::new(Arc::new(voice.clone()), Arc::new(move |e| told.with(|f| f.push(e))));
        ears.set(true);
        ears.queue().join();
        (ears, failures)
    }

    #[test]
    fn a_second_hold_listens_while_the_first_is_still_being_worked_out() {
        let voice = FakeVoice::default();
        let (slow, done) = held();
        voice.with(|m| m.slow = Some(slow));
        let (ears, _) = ears(&voice);
        let first = ears.end(ears.begin());
        let second = ears.begin();
        ears.queue().join();
        assert_eq!(voice.calls(), ["off", "on", "listen", "stop", "listen"]);

        voice.hears("the first");
        drop(done);
        assert_eq!(first.wait(&Cancel::new()), Ok("the first".into()));
        voice.hears("the second");
        assert_eq!(ears.end(second).wait(&Cancel::new()), Ok("the second".into()));
    }

    #[test]
    fn turning_voice_off_while_words_are_worked_out_is_no_error() {
        let voice = FakeVoice::default();
        voice.with(|m| m.words_are_lost = true);
        let (ears, failures) = ears(&voice);
        let heard = ears.end(ears.begin());
        assert_eq!(heard.wait(&Cancel::new()), Ok(String::new()));
        assert!(failures.with(|f| f.is_empty()));
    }

    #[test]
    fn a_wait_for_words_ends_with_the_job_that_waits() {
        let voice = FakeVoice::default();
        let (slow, _done) = held();
        voice.with(|m| m.slow = Some(slow));
        let (ears, _) = ears(&voice);
        let heard = ears.end(ears.begin());
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(heard.wait(&cancel), Err(Fail::Cancelled));
    }

    #[test]
    fn a_wait_for_the_end_of_talk_is_called_off_at_once() {
        let (talk, cancel) = (Arc::<Talk>::default(), Cancel::new());
        let (waits, stop) = (talk.clone(), cancel.clone());
        let ended = Later::start(move || waits.wait_for_end(Duration::from_secs(60), &stop));
        thread::sleep(Duration::from_millis(30));
        let asked = Instant::now();
        cancel.cancel();
        assert_eq!(ended.wait(&Cancel::new()), Ok(Err(Fail::Cancelled)));
        assert!(asked.elapsed() < Duration::from_secs(5));
    }
}
