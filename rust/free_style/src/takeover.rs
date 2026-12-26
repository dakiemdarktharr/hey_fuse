//! Notices the user reaching for the mouse or keyboard while Fuse works. A key, a click or the wheel counts at once; the mouse only
//! once it really moves, so a bumped desk stops nothing. After freefall's InputArbiter (MIT).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fuse_contracts::{PixelPoint, UserInput, UserInputKind, UserInputWatch};

const WINDOW: Duration = Duration::from_millis(300);
const MIN_MOVES: usize = 3;
const MIN_PIXELS: i32 = 12;
/// Input is ignored this long at the start: the user's hand is still leaving the mouse.
const GRACE: Duration = Duration::from_millis(700);

/// Time since any fixed moment.
type Clock = Box<dyn Fn() -> Duration + Send>;

struct Watching {
    now: Clock,
    quiet_until: Duration,
    is_paused: bool,
    moves: VecDeque<(Duration, PixelPoint)>,
}

pub struct Takeover {
    watching: Arc<Mutex<Watching>>,
    /// Ends the watch when dropped.
    _watch: Box<dyn Send>,
}

impl Takeover {
    /// `taken` is called with what the user used; perhaps more than once.
    pub fn new(watch: &dyn UserInputWatch, taken: impl Fn(&'static str) + Send + 'static) -> Self {
        let started = Instant::now();
        Self::with_clock(watch, taken, Box::new(move || started.elapsed()))
    }

    fn with_clock(watch: &dyn UserInputWatch, taken: impl Fn(&'static str) + Send + 'static, now: Clock) -> Self {
        let quiet_until = now() + GRACE;
        let watching = Arc::new(Mutex::new(Watching { now, quiet_until, is_paused: false, moves: VecDeque::new() }));
        let heard = watching.clone();
        let on_input = move |input| {
            let what = heard.lock().unwrap().judge(input);
            if let Some(what) = what {
                taken(what);
            }
        };
        Self { watching, _watch: watch.watch(Box::new(on_input)) }
    }

    /// While Fuse asks something, the answer is given with the mouse, so nothing counts.
    pub fn pause(&self) {
        self.watching.lock().unwrap().is_paused = true;
    }

    pub fn resume(&self) {
        let mut watching = self.watching.lock().unwrap();
        watching.is_paused = false;
        watching.quiet_until = (watching.now)() + GRACE;
        watching.moves.clear();
    }
}

impl Watching {
    fn judge(&mut self, input: UserInput) -> Option<&'static str> {
        if self.is_paused {
            return None;
        }
        let now = (self.now)();
        match input.kind {
            UserInputKind::Escape => Some("Esc"),
            _ if now < self.quiet_until => None,
            UserInputKind::Key => Some("a key"),
            UserInputKind::Button => Some("a click"),
            UserInputKind::Wheel => Some("the wheel"),
            UserInputKind::Move => self.really_moved(now, input.at).then_some("the mouse"),
        }
    }

    fn really_moved(&mut self, now: Duration, at: PixelPoint) -> bool {
        while self.moves.front().is_some_and(|(then, _)| now.saturating_sub(*then) > WINDOW) {
            self.moves.pop_front();
        }
        self.moves.push_back((now, at));
        let first = self.moves.front().map_or(at, |(_, first)| *first);
        self.moves.len() >= MIN_MOVES && (at.x - first.x).abs() + (at.y - first.y).abs() >= MIN_PIXELS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::tests::Watch;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    struct Scene {
        watch: Watch,
        now: Arc<AtomicU64>,
        taken: Arc<Mutex<Vec<&'static str>>>,
        takeover: Takeover,
    }

    fn scene() -> Scene {
        let (watch, now, taken) = (Watch::default(), Arc::new(AtomicU64::new(0)), Arc::new(Mutex::new(vec![])));
        let (clock, log) = (now.clone(), taken.clone());
        let clock = Box::new(move || Duration::from_millis(clock.load(SeqCst)));
        let takeover = Takeover::with_clock(&watch, move |what| log.lock().unwrap().push(what), clock);
        Scene { watch, now, taken, takeover }
    }

    #[test]
    fn a_bump_of_the_mouse_is_nothing_but_a_move_is() {
        let s = scene();
        // The hand leaving the mouse.
        (0..9).for_each(|i| s.watch.act_at(UserInputKind::Move, i * 50, 0));
        s.now.store(1000, SeqCst);
        (0..9).for_each(|i| s.watch.act_at(UserInputKind::Move, i % 2, 0));
        assert!(s.taken.lock().unwrap().is_empty());
        (0..4).for_each(|i| s.watch.act_at(UserInputKind::Move, i * 6, 0));
        assert!(s.taken.lock().unwrap().contains(&"the mouse"));
    }

    #[test]
    fn esc_counts_at_once_and_the_rest_after_the_grace() {
        let s = scene();
        s.watch.act(UserInputKind::Button);
        s.watch.act(UserInputKind::Escape);
        s.now.store(700, SeqCst);
        s.watch.act(UserInputKind::Wheel);
        s.watch.act(UserInputKind::Key);
        assert_eq!(*s.taken.lock().unwrap(), ["Esc", "the wheel", "a key"]);
    }

    #[test]
    fn nothing_counts_while_fuse_asks_or_shortly_after() {
        let s = scene();
        s.now.store(1000, SeqCst);
        s.takeover.pause();
        s.watch.act(UserInputKind::Button);
        s.takeover.resume();
        s.now.store(1699, SeqCst);
        s.watch.act(UserInputKind::Button);
        assert!(s.taken.lock().unwrap().is_empty());
        s.now.store(1700, SeqCst);
        s.watch.act(UserInputKind::Button);
        assert_eq!(*s.taken.lock().unwrap(), ["a click"]);
        drop(s.takeover);
        assert!(!s.watch.has_listener());
    }
}
