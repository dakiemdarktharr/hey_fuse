//! One question at a time, with what is remembered from one to the next. The same as in `rust/editing`, and a way to take the turn
//! only when nobody has it.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Condvar, Mutex};

use fuse_contracts::{Cancel, Outcome};

struct Inner<T> {
    /// Empty while somebody has the turn.
    free: Mutex<Option<T>>,
    changed: Condvar,
}

pub struct Turns<T>(Arc<Inner<T>>);

impl<T> Clone for Turns<T> {
    /// The same turns, not new ones.
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Send + 'static> Turns<T> {
    pub fn new(memory: T) -> Self {
        Self(Arc::new(Inner { free: Mutex::new(Some(memory)), changed: Condvar::new() }))
    }

    /// The turn, if nobody has it.
    pub fn try_take(&self) -> Option<Turn<T>> {
        let memory = self.0.free.lock().unwrap().take()?;
        Some(Turn { inner: self.0.clone(), memory: Some(memory) })
    }

    /// Waits for the turn, which ends when the answer is dropped.
    pub fn take(&self, cancel: &Cancel) -> Outcome<Turn<T>> {
        cancel.check()?;
        let inner = self.0.clone();
        let _wake = cancel.on_cancel(move || {
            // Under the lock, so it cannot fall between a waiter's look and its sleep.
            let _free = inner.free.lock().unwrap();
            inner.changed.notify_all();
        });
        let mut free = self.0.free.lock().unwrap();
        loop {
            if let Some(memory) = free.take() {
                return Ok(Turn { inner: self.0.clone(), memory: Some(memory) });
            }
            cancel.check()?;
            free = self.0.changed.wait(free).unwrap();
        }
    }
}

pub struct Turn<T> {
    inner: Arc<Inner<T>>,
    /// Only empty while being dropped.
    memory: Option<T>,
}

impl<T> Deref for Turn<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.memory.as_ref().expect("a turn has its memory until it ends")
    }
}

impl<T> DerefMut for Turn<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.memory.as_mut().expect("a turn has its memory until it ends")
    }
}

impl<T> Drop for Turn<T> {
    fn drop(&mut self) {
        *self.inner.free.lock().unwrap() = self.memory.take();
        self.inner.changed.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fuse_contracts::Fail;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn turns_come_one_at_a_time_and_a_waiter_can_be_called_off() {
        let turns = Turns::new(0);
        thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..200 {
                        *turns.take(&Cancel::new()).unwrap() += 1;
                    }
                });
            }
        });
        let mine = turns.take(&Cancel::new()).unwrap();
        assert!(turns.try_take().is_none());
        assert_eq!(*mine, 1600);

        let cancel = Cancel::new();
        thread::scope(|s| {
            let waiter = s.spawn(|| turns.take(&cancel).map(|_| ()));
            thread::sleep(Duration::from_millis(30));
            cancel.cancel();
            assert_eq!(waiter.join().unwrap(), Err(Fail::Cancelled));
        });
        drop(mine);
        assert_eq!(turns.take(&cancel).map(|_| ()), Err(Fail::Cancelled));
        assert_eq!(*turns.take(&Cancel::new()).unwrap(), 1600);
    }
}
