//! Asks the hook thread to restart its hooks and waits for the answer.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

type Answer = Result<(), String>;

#[derive(Default)]
struct Waiting {
    answer: Mutex<Option<Answer>>,
    answered: Condvar,
}

impl Waiting {
    fn set(&self, answer: Answer) {
        self.answer.lock().unwrap().get_or_insert(answer);
        self.answered.notify_all();
    }
}

/// Requests made meanwhile share one answer. A request that was never delivered or answered is forgotten, so the next one starts
/// afresh.
pub struct RestartRequest {
    patience: Duration,
    waiting: Mutex<Option<Arc<Waiting>>>,
}

impl RestartRequest {
    pub fn new(patience: Duration) -> Self {
        Self { patience, waiting: Mutex::default() }
    }

    /// `post` sends the request to the hook thread. The error says why the hooks were not restarted.
    pub fn ask(&self, post: impl FnOnce() -> Answer) -> Answer {
        let (request, is_mine) = {
            let mut waiting = self.waiting.lock().unwrap();
            let is_mine = waiting.is_none();
            (waiting.get_or_insert_default().clone(), is_mine)
        };
        if is_mine && let Err(why) = post() {
            self.forget(&request);
            request.set(Err(why)); // for anyone who joined meanwhile
        }
        let answer = request.answer.lock().unwrap();
        let (answer, _) = request.answered.wait_timeout_while(answer, self.patience, |a| a.is_none()).unwrap();
        answer.clone().unwrap_or_else(|| {
            self.forget(&request);
            Err("The hook thread did not answer.".into())
        })
    }

    /// On the hook thread, when the request arrives.
    pub fn answer(&self, restart: impl FnOnce() -> Answer) {
        let request = self.waiting.lock().unwrap().take();
        let answer = restart();
        if let Some(request) = request {
            request.set(answer);
        }
    }

    fn forget(&self, request: &Arc<Waiting>) {
        self.waiting.lock().unwrap().take_if(|waiting| Arc::ptr_eq(waiting, request));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::thread;

    fn answer_later(request: &Arc<RestartRequest>, answer: Answer) -> Answer {
        let request = request.clone();
        thread::spawn(move || request.answer(|| answer));
        Ok(())
    }

    #[test]
    fn a_restart_that_could_not_be_sent_does_not_block_the_next_one() {
        let request = Arc::new(RestartRequest::new(Duration::from_secs(5)));
        assert_eq!(request.ask(|| Err("Invalid thread identifier.".into())), Err("Invalid thread identifier.".into()));
        assert_eq!(request.ask(|| answer_later(&request, Ok(()))), Ok(()));
    }

    #[test]
    fn a_restart_nobody_answered_or_that_failed_does_not_block_the_next_one() {
        let request = Arc::new(RestartRequest::new(Duration::from_millis(300)));
        assert_eq!(request.ask(|| Ok(())), Err("The hook thread did not answer.".into()));
        assert_eq!(request.ask(|| answer_later(&request, Err("Access is denied.".into()))), Err("Access is denied.".into()));
        assert_eq!(request.ask(|| answer_later(&request, Ok(()))), Ok(()));
    }

    #[test]
    fn requests_made_meanwhile_share_one_answer() {
        let request = Arc::new(RestartRequest::new(Duration::from_secs(5)));
        let posts = AtomicUsize::new(0);
        let post = || {
            posts.fetch_add(1, SeqCst);
            Ok(())
        };
        thread::scope(|scope| {
            let asked: Vec<_> = (0..3).map(|_| scope.spawn(|| request.ask(post))).collect();
            // Each waiting request holds the shared one; the store itself holds one more.
            let joined = || request.waiting.lock().unwrap().as_ref().map_or(0, Arc::strong_count);
            while joined() < 4 {
                thread::yield_now();
            }
            request.answer(|| Err("Access is denied.".into()));
            for ask in asked {
                assert_eq!(ask.join().unwrap(), Err("Access is denied.".into()));
            }
        });
        assert_eq!(posts.load(SeqCst), 1);
    }
}
