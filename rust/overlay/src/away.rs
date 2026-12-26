//! Between the UI thread and the others: work that takes a while, done away from it, and things of its own that others may ask.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::Rc;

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

/// The last number given, and what has one.
type Things = (u64, HashMap<u64, Rc<dyn Any>>);
thread_local! {
    static AT_HOME: RefCell<Things> = RefCell::default();
}

/// A thing that lives on the UI thread, which any thread may ask to do something. It is dropped there when this is.
pub struct Home<T> {
    poster: Poster,
    id: u64,
    kind: PhantomData<fn(T)>,
}

impl<T: 'static> Home<T> {
    /// Called on the UI thread.
    pub fn of(thing: Rc<T>) -> Self {
        let id = AT_HOME.with_borrow_mut(|(last, things)| {
            *last += 1;
            things.insert(*last, thing);
            *last
        });
        Self { poster: Poster::here(), id, kind: PhantomData }
    }
    /// Later, in the order asked.
    pub fn ask(&self, act: impl FnOnce(&Rc<T>) + Send + 'static) {
        self.poster.post(Self::job(self.id, act));
    }
    /// At once when already there, before all that was asked and still waits: for the end, when nothing posted runs any more.
    pub fn ask_at_once(&self, act: impl FnOnce(&Rc<T>) + Send + 'static) {
        if self.is_here() { Self::job(self.id, act)() } else { self.ask(act) }
    }
    pub fn is_here(&self) -> bool {
        self.poster.is_here()
    }
    fn job(id: u64, act: impl FnOnce(&Rc<T>) + Send + 'static) -> impl FnOnce() + Send + 'static {
        move || {
            let thing = AT_HOME.with_borrow(|(_, things)| things.get(&id).cloned());
            if let Some(thing) = thing.and_then(|thing| thing.downcast().ok()) {
                act(&thing);
            }
        }
    }
}

impl<T> Drop for Home<T> {
    fn drop(&mut self) {
        let id = self.id;
        self.poster.post(move || {
            // Out of the list first: what it drops may ask for something here.
            let thing = AT_HOME.with_borrow_mut(|(_, things)| things.remove(&id));
            drop(thing);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use fuse_ui::advance;

    use super::*;

    #[test]
    fn another_thread_can_ask_and_let_go() {
        let count = Rc::new(Cell::new(0));
        let home = Home::of(count.clone());
        std::thread::spawn(move || {
            home.ask(|c| c.set(c.get() + 1));
            home.ask(|c| c.set(c.get() * 10));
        })
        .join()
        .unwrap();
        advance(Duration::ZERO);
        assert_eq!((count.get(), Rc::strong_count(&count)), (10, 1));

        let home = Home::of(count.clone());
        home.ask(|c| c.set(1));
        home.ask_at_once(|c| c.set(2));
        assert_eq!(count.get(), 2);
        advance(Duration::ZERO);
        assert_eq!(count.get(), 1);
    }
}
