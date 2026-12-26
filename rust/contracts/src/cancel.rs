use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

/// Why something was not done. Every module fails with this one type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// The caller called it off; nothing is said to the user.
    Cancelled,
    /// `message` is plain and written for the user: what failed and what to do. `detail` is for the log.
    Because { message: String, detail: String },
}

impl Fail {
    pub fn new(message: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Because { message: message.into(), detail: detail.into() }
    }
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::Because { message, detail } => write!(f, "{message} ({detail})"),
        }
    }
}

impl std::error::Error for Fail {}

pub type Outcome<T> = Result<T, Fail>;

type Callback = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    is_cancelled: bool,
    next_id: u64,
    callbacks: Vec<(u64, Callback)>,
}

#[derive(Default)]
struct Inner {
    state: Mutex<State>,
    changed: Condvar,
    /// Keeps a child listening to its parent for as long as the child lives.
    from_parent: Mutex<Option<CancelGuard>>,
}

/// Calls work off. Clones are the same token.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Inner>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancelled with this one, or on its own without touching this one.
    pub fn child(&self) -> Self {
        let child = Self::new();
        let weak = Arc::downgrade(&child.0);
        let guard = self.on_cancel(move || {
            if let Some(inner) = weak.upgrade() {
                Cancel(inner).cancel();
            }
        });
        *child.0.from_parent.lock().unwrap() = Some(guard);
        child
    }

    pub fn cancel(&self) {
        let callbacks = {
            let mut state = self.0.state.lock().unwrap();
            if state.is_cancelled {
                return;
            }
            state.is_cancelled = true;
            std::mem::take(&mut state.callbacks)
        };
        self.0.changed.notify_all();
        for (_, run) in callbacks {
            run();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.state.lock().unwrap().is_cancelled
    }

    /// `Err(Fail::Cancelled)` once cancelled, for `?` between steps.
    pub fn check(&self) -> Outcome<()> {
        if self.is_cancelled() { Err(Fail::Cancelled) } else { Ok(()) }
    }

    /// Runs once when this is cancelled, at once if it already is, unless the guard was dropped first. It runs on the cancelling thread.
    #[must_use = "dropping the guard takes the callback back"]
    pub fn on_cancel(&self, run: impl FnOnce() + Send + 'static) -> CancelGuard {
        let mut state = self.0.state.lock().unwrap();
        if state.is_cancelled {
            drop(state);
            run();
            return CancelGuard { from: Weak::new(), id: 0 };
        }
        let id = state.next_id;
        state.next_id += 1;
        state.callbacks.push((id, Box::new(run)));
        CancelGuard { from: Arc::downgrade(&self.0), id }
    }

    /// Sleeps, but wakes when cancelled.
    pub fn sleep(&self, time: Duration) -> Outcome<()> {
        let until = Instant::now() + time;
        let mut state = self.0.state.lock().unwrap();
        while !state.is_cancelled {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            state = self.0.changed.wait_timeout(state, left).unwrap().0;
        }
        Err(Fail::Cancelled)
    }
}

pub struct CancelGuard {
    from: Weak<Inner>,
    id: u64,
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let Some(inner) = self.from.upgrade() {
            // Taken out under the lock and dropped after it: what a callback holds may itself end a guard.
            let taken = {
                let mut state = inner.state.lock().unwrap();
                state.callbacks.iter().position(|(id, _)| *id == self.id).map(|at| state.callbacks.swap_remove(at))
            };
            drop(taken);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_child_ends_with_its_parent_but_not_the_other_way_round() {
        let parent = Cancel::new();
        let (a, b) = (parent.child(), parent.child());
        a.cancel();
        assert!(a.is_cancelled() && !parent.is_cancelled() && !b.is_cancelled());
        parent.cancel();
        assert!(b.is_cancelled());
        assert_eq!(parent.child().check(), Err(Fail::Cancelled));
    }

    #[test]
    fn a_callback_runs_once_and_not_after_its_guard_is_gone() {
        let count = Arc::new(AtomicUsize::new(0));
        let add = |c: &Arc<AtomicUsize>| {
            let c = c.clone();
            move || {
                c.fetch_add(1, Ordering::SeqCst);
            }
        };
        let cancel = Cancel::new();
        let kept = cancel.on_cancel(add(&count));
        drop(cancel.on_cancel(add(&count)));
        cancel.cancel();
        cancel.cancel();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let _late = cancel.on_cancel(add(&count));
        assert_eq!(count.load(Ordering::SeqCst), 2);
        drop(kept);
    }

    #[test]
    fn a_sleep_ends_early_when_cancelled() {
        let cancel = Cancel::new();
        let other = cancel.clone();
        let started = Instant::now();
        let thread = std::thread::spawn(move || other.sleep(Duration::from_secs(30)));
        cancel.cancel();
        assert_eq!(thread.join().unwrap(), Err(Fail::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(Cancel::new().sleep(Duration::from_millis(5)), Ok(()));
    }
}
