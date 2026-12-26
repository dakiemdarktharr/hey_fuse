use std::sync::{Arc, Condvar, Mutex};

use fuse_contracts::{Cancel, Outcome};

/// Lets one thread in at a time. Unlike a `Mutex`, waiting for it can be called off.
#[derive(Default)]
pub struct Turns(Arc<State>);

#[derive(Default)]
struct State {
    is_taken: Mutex<bool>,
    changed: Condvar,
}

/// Held by the thread whose turn it is; dropping it lets the next one in.
pub struct Turn(Arc<State>);

impl Turns {
    pub fn wait(&self, cancel: &Cancel) -> Outcome<Turn> {
        let _on_cancel = {
            let state = self.0.clone();
            cancel.on_cancel(move || {
                // Under the lock, so that a thread between its check and its wait is not missed.
                let _is_taken = state.is_taken.lock().unwrap();
                state.changed.notify_all();
            })
        };
        let mut is_taken = self.0.is_taken.lock().unwrap();
        loop {
            cancel.check()?;
            if !*is_taken {
                *is_taken = true;
                return Ok(Turn(self.0.clone()));
            }
            is_taken = self.0.changed.wait(is_taken).unwrap();
        }
    }

    /// Waits for as long as it takes.
    pub fn wait_always(&self) -> Turn {
        let mut is_taken = self.0.changed.wait_while(self.0.is_taken.lock().unwrap(), |is_taken| *is_taken).unwrap();
        *is_taken = true;
        Turn(self.0.clone())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *self.0.is_taken.lock().unwrap() = false;
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn a_turn_is_waited_for_until_it_is_free_or_the_wait_is_cancelled() {
        let turns = Turns::default();
        let first = turns.wait(&Cancel::new()).unwrap();
        let cancel = Cancel::new();
        thread::scope(|scope| {
            let called_off = scope.spawn(|| turns.wait(&cancel).is_err());
            let patient = scope.spawn(|| drop(turns.wait_always()));
            thread::sleep(Duration::from_millis(50));
            assert!(!called_off.is_finished() && !patient.is_finished());
            cancel.cancel();
            assert!(called_off.join().unwrap());
            drop(first);
            patient.join().unwrap();
        });
        assert!(turns.wait(&Cancel::new()).is_ok());
    }
}
