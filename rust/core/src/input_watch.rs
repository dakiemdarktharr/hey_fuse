//! Who listens to what the user does with the keyboard and mouse.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use fuse_contracts::UserInput;

type Callback = Box<dyn FnMut(UserInput) + Send>;

struct Watcher {
    is_watching: AtomicBool,
    on: Mutex<Callback>,
}

#[derive(Default)]
pub struct Watchers {
    all: Mutex<Vec<Arc<Watcher>>>,
    count: AtomicUsize,
}

impl Watchers {
    /// Read by the hook on every event: it costs nothing while nobody listens.
    pub fn is_empty(&self) -> bool {
        self.count.load(SeqCst) == 0
    }

    pub fn add(self: &Arc<Self>, on: Callback) -> Watch {
        let watcher = Arc::new(Watcher { is_watching: AtomicBool::new(true), on: Mutex::new(on) });
        let mut all = self.all.lock().unwrap();
        all.push(watcher.clone());
        self.count.store(all.len(), SeqCst);
        Watch { of: self.clone(), watcher }
    }

    /// On the event thread. The list is not locked meanwhile, so a watcher may end its own watch.
    pub fn tell(&self, input: UserInput) {
        let all = self.all.lock().unwrap().clone();
        for watcher in all {
            if watcher.is_watching.load(SeqCst) {
                (watcher.on.lock().unwrap())(input);
            }
        }
    }
}

/// Ends the watch when dropped.
pub struct Watch {
    of: Arc<Watchers>,
    watcher: Arc<Watcher>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.watcher.is_watching.store(false, SeqCst);
        let mut all = self.of.all.lock().unwrap();
        all.retain(|w| !Arc::ptr_eq(w, &self.watcher));
        self.of.count.store(all.len(), SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fuse_contracts::{PixelPoint, UserInputKind};

    const KEY: UserInput = UserInput { kind: UserInputKind::Key, at: PixelPoint::new(0, 0) };

    fn counter(count: &Arc<AtomicUsize>) -> Callback {
        let count = count.clone();
        Box::new(move |_| {
            count.fetch_add(1, SeqCst);
        })
    }

    #[test]
    fn a_watcher_hears_input_until_its_guard_is_dropped() {
        let watchers = Arc::new(Watchers::default());
        assert!(watchers.is_empty());
        let (a, b) = (Arc::default(), Arc::default());
        let watch_a = watchers.add(counter(&a));
        let _watch_b = watchers.add(counter(&b));
        watchers.tell(KEY);
        drop(watch_a);
        assert!(!watchers.is_empty());
        watchers.tell(KEY);
        assert_eq!((a.load(SeqCst), b.load(SeqCst)), (1, 2));
    }

    #[test]
    fn a_watcher_may_end_its_own_watch_from_the_callback() {
        let watchers = Arc::new(Watchers::default());
        let own: Arc<Mutex<Option<Watch>>> = Arc::default();
        let count = Arc::new(AtomicUsize::new(0));
        let (held, mut add) = (own.clone(), counter(&count));
        let watch = watchers.add(Box::new(move |input| {
            add(input);
            drop(held.lock().unwrap().take());
        }));
        *own.lock().unwrap() = Some(watch);
        watchers.tell(KEY);
        watchers.tell(KEY);
        assert_eq!(count.load(SeqCst), 1);
        assert!(watchers.is_empty());
    }
}
