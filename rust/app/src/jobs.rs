//! Work on threads of its own: something to wait for, and one thing at a time.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use fuse_contracts::{Cancel, Fail, Outcome};

/// Something running on a thread of its own, or done long ago. Clones are the same job.
#[derive(Clone)]
pub struct Job(Arc<State>);

struct State {
    is_done: Mutex<bool>,
    changed: Condvar,
}

impl Default for Job {
    /// Nothing, already done.
    fn default() -> Self {
        Self::new(true)
    }
}

impl Job {
    fn new(is_done: bool) -> Self {
        Self(Arc::new(State { is_done: Mutex::new(is_done), changed: Condvar::new() }))
    }

    pub fn start(work: impl FnOnce() + Send + 'static) -> Self {
        /// Also when the work panics, so nobody waits for ever.
        struct End(Job);
        impl Drop for End {
            fn drop(&mut self) {
                self.0.end();
            }
        }
        let job = Self::new(false);
        let end = End(job.clone());
        thread::spawn(move || {
            let _end = end;
            work();
        });
        job
    }

    fn end(&self) {
        *self.0.is_done.lock().unwrap() = true;
        self.0.changed.notify_all();
    }

    pub fn is_done(&self) -> bool {
        *self.0.is_done.lock().unwrap()
    }

    pub fn wait(&self, cancel: &Cancel) -> Outcome<()> {
        let state = self.0.clone();
        let _wake = cancel.on_cancel(move || {
            // Under the lock, so that a thread between its check and its wait is not missed.
            let _is_done = state.is_done.lock().unwrap();
            state.changed.notify_all();
        });
        let mut is_done = self.0.is_done.lock().unwrap();
        while !*is_done {
            cancel.check()?;
            is_done = self.0.changed.wait(is_done).unwrap();
        }
        Ok(())
    }

    /// Waits for as long as it takes.
    pub fn join(&self) {
        drop(self.0.changed.wait_while(self.0.is_done.lock().unwrap(), |is_done| !*is_done).unwrap());
    }
}

/// An answer that is being worked out on a thread of its own. Clones are the same answer.
#[derive(Clone)]
pub struct Later<T> {
    job: Job,
    answer: Arc<Mutex<Option<T>>>,
}

impl<T: Clone + Send + 'static> Later<T> {
    pub fn known(answer: T) -> Self {
        Self { job: Job::default(), answer: Arc::new(Mutex::new(Some(answer))) }
    }

    pub fn start(work: impl FnOnce() -> T + Send + 'static) -> Self {
        let answer = Arc::new(Mutex::new(None));
        let to_fill = answer.clone();
        let job = Job::start(move || {
            let found = work();
            *to_fill.lock().unwrap() = Some(found);
        });
        Self { job, answer }
    }

    pub fn job(&self) -> Job {
        self.job.clone()
    }

    pub fn wait(&self, cancel: &Cancel) -> Outcome<T> {
        self.job.wait(cancel)?;
        Ok(self.answer.lock().unwrap().clone().expect("the thread that worked it out panicked"))
    }
}

/// Does two things at the same time, the second on a thread of its own.
pub fn both<A, B: Send>(one: impl FnOnce() -> A, other: impl FnOnce() -> B + Send) -> (A, B) {
    thread::scope(|threads| {
        let other = threads.spawn(other);
        let one = one();
        (one, other.join().unwrap_or_else(|panic| resume_unwind(panic)))
    })
}

/// How a job ended.
pub enum End {
    Done,
    CalledOff,
    Failed { said: String, log: String },
}

/// Does a job's work. A mistake in Fuse itself ends the job and not Fuse: the user then reads `otherwise`.
pub fn attempt(cancel: &Cancel, otherwise: &str, work: impl FnOnce() -> Outcome<()>) -> End {
    let failed = |log: String| End::Failed { said: otherwise.into(), log };
    if cancel.is_cancelled() {
        return End::CalledOff;
    }
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(())) => End::Done,
        Ok(Err(Fail::Cancelled)) if cancel.is_cancelled() => End::CalledOff,
        Ok(Err(Fail::Cancelled)) => failed("a job ended as if it was called off, but nobody did that".into()),
        Ok(Err(e @ Fail::Because { .. })) => {
            let log = e.to_string();
            let Fail::Because { message, .. } = e else { unreachable!() };
            End::Failed { said: message, log }
        }
        Err(panic) => {
            let what = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied());
            failed(format!("a job stopped on a mistake in Fuse: {}", what.unwrap_or("it did not say what")))
        }
    }
}

/// One job at a time: a new one calls off the one before it, and starts once that has ended.
#[derive(Default)]
pub struct Turn(Mutex<Current>);

#[derive(Default)]
struct Current {
    stop: Cancel,
    job: Job,
    is_held: bool,
    is_closed: bool,
}

impl Turn {
    /// Nothing starts while it is held or after it is closed.
    pub fn start(&self, work: impl FnOnce(&Cancel) + Send + 'static) {
        let before = {
            let mut current = self.0.lock().unwrap();
            if current.is_held || current.is_closed {
                return;
            }
            let stop = Cancel::new();
            let (before, token) = (current.job.clone(), stop.clone());
            current.job = Job::start(move || {
                before.join();
                work(&token);
            });
            std::mem::replace(&mut current.stop, stop)
        };
        // Outside the lock: whoever is told may ask about the job.
        before.cancel();
    }

    /// Calls off the job that is running.
    pub fn cancel(&self) {
        let stop = self.0.lock().unwrap().stop.clone();
        stop.cancel();
    }

    /// While held, the job that is running cannot be replaced, only called off.
    pub fn hold(&self, on: bool) {
        self.0.lock().unwrap().is_held = on;
    }

    pub fn is_held(&self) -> bool {
        self.0.lock().unwrap().is_held
    }

    /// Calls off the job that is running and starts no other.
    pub fn close(&self) {
        self.0.lock().unwrap().is_closed = true;
        self.cancel();
    }

    /// The newest job.
    pub fn job(&self) -> Job {
        self.0.lock().unwrap().job.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_new_job_calls_off_the_one_before_and_waits_for_its_end() {
        let turn = Turn::default();
        let (send, told) = mpsc::channel();
        let first = send.clone();
        turn.start(move |cancel| {
            first.send("started").unwrap();
            assert!(cancel.sleep(Duration::from_secs(30)).is_err());
            std::thread::sleep(Duration::from_millis(20));
            first.send("ended").unwrap();
        });
        assert_eq!(told.recv().unwrap(), "started");
        turn.start(move |_| send.send("second").unwrap());
        turn.job().join();
        assert_eq!(told.iter().collect::<Vec<_>>(), ["ended", "second"]);
    }

    #[test]
    fn nothing_starts_while_it_is_held_or_after_it_is_closed() {
        let turn = Turn::default();
        turn.hold(true);
        turn.start(|_| panic!("held"));
        turn.hold(false);
        turn.close();
        turn.start(|_| panic!("closed"));
        assert!(turn.job().is_done());
    }

    #[test]
    fn a_mistake_in_fuse_ends_the_job_with_words_for_the_user() {
        let cancel = Cancel::new();
        let said = |end| match end {
            End::Failed { said, .. } => said,
            _ => panic!("it did not fail"),
        };
        assert_eq!(said(attempt(&cancel, "Try again.", || panic!("index 7"))), "Try again.");
        assert_eq!(said(attempt(&cancel, "Try again.", || Err(Fail::Cancelled))), "Try again.");
        assert_eq!(said(attempt(&cancel, "Try again.", || Err(Fail::new("The disk is full.", "x")))), "The disk is full.");
        cancel.cancel();
        assert!(matches!(attempt(&cancel, "", || Ok(())), End::CalledOff));
    }

    #[test]
    fn waiting_for_an_answer_can_be_called_off() {
        let (send, go) = mpsc::channel::<()>();
        let later = Later::start(move || {
            let _ = go.recv();
            7
        });
        let cancel = Cancel::new();
        let (other, stop) = (later.clone(), cancel.clone());
        let waiting = thread::spawn(move || other.wait(&stop));
        cancel.cancel();
        assert!(waiting.join().unwrap().is_err());
        drop(send);
        assert_eq!(later.wait(&Cancel::new()), Ok(7));
        assert_eq!(both(|| 1, || 2), (1, 2));
    }
}
