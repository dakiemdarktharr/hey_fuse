//! Work that takes a while, done away from the UI thread.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;

use fuse_ui::Poster;

type Waiting = Box<dyn FnOnce(Box<dyn Any>)>;

thread_local! {
    /// What to do with each answer. It stays on this thread, so it may hold things of the UI.
    static WAITING: RefCell<(u64, HashMap<u64, Waiting>)> = RefCell::default();
}

/// Runs `work` on a thread of its own, and then `done` here with what it made.
pub fn away<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    let id = WAITING.with_borrow_mut(|(last, waiting)| {
        *last += 1;
        waiting.insert(*last, Box::new(|made| done(*made.downcast().expect("both sides name one type"))));
        *last
    });
    let here = Poster::here();
    std::thread::spawn(move || {
        let made = work();
        here.post(move || {
            let done = WAITING.with_borrow_mut(|(_, waiting)| waiting.remove(&id));
            if let Some(done) = done {
                done(Box::new(made));
            }
        });
    });
}
