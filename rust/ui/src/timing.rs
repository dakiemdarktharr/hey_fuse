//! The thread's own time: timers, animations, work handed over from other threads, and the message loop. Nothing here wakes up while
//! there is nothing to do.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const WAKE: u32 = WM_APP + 1;
/// From here on are messages the program gives a number itself, and those programs register by name.
const OF_PROGRAMS: u32 = WAKE + 1;
const TIMER: usize = 1;
/// The time between two pictures of an animation.
const FRAME: Duration = Duration::from_millis(15);

type Job = Box<dyn FnOnce() + Send>;
type SystemHook = Rc<dyn Fn(u32, WPARAM, LPARAM)>;

#[derive(Default)]
struct Mail {
    jobs: Mutex<VecDeque<Job>>,
    /// Zero once the thread is gone.
    window: AtomicIsize,
    thread: u32,
}

/// Hands work to the UI thread, from any thread.
#[derive(Clone)]
pub struct Poster(Arc<Mail>);

impl Poster {
    /// The one of this thread, which becomes a UI thread.
    pub fn here() -> Self {
        RUNTIME.with(|r| Self(r.mail.clone()))
    }
    /// Runs it there later, in the order given.
    pub fn post(&self, job: impl FnOnce() + Send + 'static) {
        let mut jobs = self.0.jobs.lock().unwrap();
        // Looked at under the lock: the thread's end clears the box under it too, so no job is left lying in there.
        let window = self.0.window.load(Ordering::Acquire);
        if window == 0 {
            return;
        }
        jobs.push_back(Box::new(job));
        drop(jobs);
        // SAFETY: a stale handle only makes the call fail.
        let _ = unsafe { PostMessageW(Some(HWND(std::ptr::without_provenance_mut(window as usize))), WAKE, WPARAM(0), LPARAM(0)) };
    }
    pub fn is_here(&self) -> bool {
        // SAFETY: a plain question.
        self.0.thread == unsafe { GetCurrentThreadId() }
    }
    /// Runs it there and waits for its answer; at once when already there. None when the UI thread has ended.
    pub fn call<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        if self.is_here() {
            return Some(job());
        }
        let (send, receive) = mpsc::channel();
        self.post(move || {
            let _ = send.send(job());
        });
        receive.recv().ok()
    }
}

struct Entry {
    due: Duration,
    order: u64,
    /// Zero: once. None: every frame.
    again: Option<Duration>,
    run: Rc<RefCell<dyn FnMut()>>,
    alive: Weak<()>,
}

struct Runtime {
    mail: Arc<Mail>,
    window: Cell<HWND>,
    started: Instant,
    /// Some in tests: time moves only by [`advance`].
    manual: Cell<Option<Duration>>,
    timers: RefCell<Vec<Entry>>,
    next: Cell<u64>,
    later: RefCell<VecDeque<Box<dyn FnOnce()>>>,
    hooks: RefCell<Vec<(u64, SystemHook)>>,
    is_woken: Cell<bool>,
}

thread_local! {
    static RUNTIME: Runtime = Runtime::new();
    static IS_RUNNING: Cell<bool> = const { Cell::new(false) };
}

/// While [`run`] handles messages, a panic ends only the piece of work it is in, and gives None; the app's panic hook says what it was.
/// It could not pass through Windows anyway, which would end the program. Without [`run`], as in tests, it goes on up.
pub(crate) fn guarded<T>(work: impl FnOnce() -> T) -> Option<T> {
    if IS_RUNNING.get() { catch_unwind(AssertUnwindSafe(work)).ok() } else { Some(work()) }
}

impl Runtime {
    fn new() -> Self {
        // SAFETY: a hidden top-level window (message-only ones are not told about display changes) whose procedure is ours.
        let window = unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
            let class = w!("Fuse messages");
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            });
            CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("Fuse messages"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)
                .expect("a hidden window needs only a desktop")
        };
        // SAFETY: a plain question.
        let thread = unsafe { GetCurrentThreadId() };
        let mail = Mail { window: AtomicIsize::new(window.0.addr() as isize), thread, ..Default::default() };
        Self {
            mail: Arc::new(mail),
            window: Cell::new(window),
            started: Instant::now(),
            manual: Cell::default(),
            timers: RefCell::default(),
            next: Cell::default(),
            later: RefCell::default(),
            hooks: RefCell::default(),
            is_woken: Cell::default(),
        }
    }

    fn id(&self) -> u64 {
        self.next.replace(self.next.get() + 1)
    }

    /// Sets Windows' timer to the next one due, or takes it off.
    fn arm(&self) {
        if self.manual.get().is_some() {
            return;
        }
        let next = self.timers.borrow().iter().filter(|t| t.alive.strong_count() > 0).map(|t| t.due).min();
        // SAFETY: the window is this thread's own.
        unsafe {
            match next {
                Some(due) => {
                    let wait = due.saturating_sub(now()).as_millis().clamp(USER_TIMER_MINIMUM as u128, i32::MAX as u128);
                    SetTimer(Some(self.window.get()), TIMER, wait as u32, None);
                }
                None => {
                    let _ = KillTimer(Some(self.window.get()), TIMER);
                }
            }
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let left = {
            let mut jobs = self.mail.jobs.lock().unwrap();
            self.mail.window.store(0, Ordering::Release);
            std::mem::take(&mut *jobs)
        };
        // Whoever waits for an answer is told there will be none.
        drop(left);
        // SAFETY: made on this thread.
        let _ = unsafe { DestroyWindow(self.window.get()) };
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WAKE => run_waiting(),
        WM_TIMER => {
            run_due();
            run_later();
        }
        WM_HOTKEY | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_TIMECHANGE | WM_POWERBROADCAST | WM_ENDSESSION | OF_PROGRAMS.. => {
            // Not during the thread's end, when there is nobody left to tell.
            let hooks: Vec<_> = RUNTIME.try_with(|r| r.hooks.borrow().iter().map(|h| h.1.clone()).collect()).unwrap_or_default();
            hooks.iter().for_each(|h| {
                guarded(|| h(message, wp, lp));
            });
            let _ = RUNTIME.try_with(|_| ()).map(|()| run_later());
        }
        _ => {}
    }
    // SAFETY: what Windows sent, passed on.
    unsafe { DefWindowProcW(hwnd, message, wp, lp) }
}

fn run_waiting() {
    let Ok(mail) = RUNTIME.try_with(|r| {
        r.is_woken.set(false);
        r.mail.clone()
    }) else {
        return;
    };
    loop {
        // In its own statement: the lock is let go before the job runs, which may post another.
        let job = mail.jobs.lock().unwrap().pop_front();
        match job {
            Some(job) => {
                guarded(job);
            }
            None => break,
        }
    }
    run_later();
}

fn run_later() {
    // Jobs may add more; those run in this same go, as a layout asked for by a layout should.
    while let Some(job) = RUNTIME.with(|r| r.later.borrow_mut().pop_front()) {
        guarded(job);
    }
}

fn run_due() {
    RUNTIME.with(|r| {
        let at = now();
        let last = r.next.get();
        loop {
            // One at a time: any of them may take off another.
            let run = {
                let mut timers = r.timers.borrow_mut();
                timers.retain(|t| t.alive.strong_count() > 0);
                // What a timer starts just now waits for its own turn.
                let Some(i) = (0..timers.len())
                    .filter(|i| timers[*i].due <= at && timers[*i].order < last)
                    .min_by_key(|i| (timers[*i].due, timers[*i].order))
                else {
                    break;
                };
                if timers[i].again == Some(Duration::ZERO) {
                    timers.swap_remove(i).run
                } else {
                    let step = timers[i].again.unwrap_or(FRAME);
                    // After a stall, one tick stands for all that were missed.
                    timers[i].due = (timers[i].due + step).max(at + Duration::from_nanos(1));
                    timers[i].run.clone()
                }
            };
            // Borrowed only when it is already running further up, as inside a dialog of Windows' own: then this tick is left out.
            if let Ok(mut run) = run.try_borrow_mut() {
                guarded(&mut *run);
            }
        }
        r.arm();
    });
}

/// Time since the thread started.
pub fn now() -> Duration {
    RUNTIME.with(|r| r.manual.get().unwrap_or_else(|| r.started.elapsed()))
}

/// Runs until dropped.
#[must_use = "dropping it stops it"]
pub struct Timer(Option<Rc<()>>);

impl Timer {
    /// Lets it run to its own end without anybody holding it.
    pub fn detach(mut self) {
        if let Some(alive) = self.0.take() {
            std::mem::forget(alive);
        }
    }
}

fn schedule(first: Duration, again: Option<Duration>, run: impl FnMut() + 'static) -> Timer {
    let alive = Rc::new(());
    RUNTIME.with(|r| {
        let entry = Entry { due: now() + first, order: r.id(), again, run: Rc::new(RefCell::new(run)), alive: Rc::downgrade(&alive) };
        r.timers.borrow_mut().push(entry);
        r.arm();
    });
    Timer(Some(alive))
}

/// Once, after this long.
pub fn after(wait: Duration, run: impl FnOnce() + 'static) -> Timer {
    let mut run = Some(run);
    schedule(wait, Some(Duration::ZERO), move || {
        if let Some(run) = run.take() {
            run();
        }
    })
}

/// Again and again, first after one step.
pub fn every(step: Duration, run: impl FnMut() + 'static) -> Timer {
    schedule(step, Some(step.max(Duration::from_millis(1))), run)
}

/// For every picture, with the time since it started. Until dropped, or until it answers false.
pub fn each_frame(mut run: impl FnMut(Duration) -> bool + 'static) -> Timer {
    let started = now();
    let mut is_done = false;
    let stop: Rc<Cell<Option<u64>>> = Rc::default();
    let stopping = stop.clone();
    let timer = schedule(Duration::ZERO, None, move || {
        if !is_done && !run(now() - started) {
            is_done = true;
            // Taken off the list, so a finished animation held by its owner costs nothing.
            if let Some(order) = stopping.get() {
                RUNTIME.with(|r| r.timers.borrow_mut().retain(|t| t.order != order));
            }
        }
    });
    stop.set(RUNTIME.with(|r| r.timers.borrow().last().map(|t| t.order)));
    timer
}

/// From 0 to 1 over this time. The last call is always with exactly 1. Easing is the caller's.
pub fn animate(length: Duration, mut step: impl FnMut(f64) + 'static) -> Timer {
    each_frame(move |t| {
        let p = if length.is_zero() { 1.0 } else { (t.as_secs_f64() / length.as_secs_f64()).min(1.0) };
        step(p);
        p < 1.0
    })
}

/// After what is happening now, before anything else.
pub fn later(run: impl FnOnce() + 'static) {
    RUNTIME.with(|r| {
        r.later.borrow_mut().push_back(Box::new(run));
        if r.manual.get().is_none() && !r.is_woken.replace(true) {
            // SAFETY: this thread's own window.
            let _ = unsafe { PostMessageW(Some(r.window.get()), WAKE, WPARAM(0), LPARAM(0)) };
        }
    });
}

/// The hidden window that hears hot keys and display changes.
pub fn message_window() -> HWND {
    RUNTIME.with(|r| r.window.get())
}

/// Hot keys, display, settings, time and power messages, and those above WM_APP + 1, until the guard is dropped.
pub fn on_system(hook: impl Fn(u32, WPARAM, LPARAM) + 'static) -> SystemGuard {
    RUNTIME.with(|r| {
        let id = r.id();
        r.hooks.borrow_mut().push((id, Rc::new(hook)));
        SystemGuard(id)
    })
}

pub struct SystemGuard(u64);

impl Drop for SystemGuard {
    fn drop(&mut self) {
        let _ = RUNTIME.try_with(|r| r.hooks.borrow_mut().retain(|h| h.0 != self.0));
    }
}

/// Handles messages until [`quit`].
pub fn run() {
    IS_RUNNING.set(true);
    let mut message = MSG::default();
    // SAFETY: the usual loop.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    IS_RUNNING.set(false);
}

pub fn quit() {
    // SAFETY: a plain call.
    unsafe { PostQuitMessage(0) }
}

/// For tests: time on this thread stands still from now on, except for [`advance`].
pub fn stop_the_clock() {
    RUNTIME.with(|r| {
        if r.manual.get().is_none() {
            r.manual.set(Some(r.started.elapsed()));
        }
    });
}

/// For tests: lets this much time pass, in frames, running everything that falls due.
pub fn advance(time: Duration) {
    stop_the_clock();
    let until = now() + time;
    run_waiting();
    loop {
        run_due();
        run_later();
        let at = now();
        if at >= until {
            return;
        }
        RUNTIME.with(|r| r.manual.set(Some((at + FRAME).min(until))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn one_piece_of_work_that_panics_ends_only_itself() {
        let seen = Rc::new(Cell::new(0));
        let (by_later, by_timer) = (seen.clone(), seen.clone());
        let poster = Poster::here();
        poster.post(|| panic!("a job"));
        later(|| panic!("later"));
        later(move || by_later.set(by_later.get() + 1));
        let _failing = after(ms(1), || panic!("a timer"));
        let _end = after(ms(30), move || {
            by_timer.set(by_timer.get() + 1);
            quit();
        });
        poster.post(|| {});
        run();
        assert_eq!(seen.get(), 2);
        // Outside the loop, as in tests, nobody swallows it.
        assert!(catch_unwind(|| guarded(|| panic!("a test"))).is_err());
    }

    fn noted<T: 'static>() -> (Rc<RefCell<Vec<T>>>, impl Fn(T) + Clone) {
        let list = Rc::new(RefCell::new(vec![]));
        let to = list.clone();
        (list, move |v| to.borrow_mut().push(v))
    }

    #[test]
    fn timers_run_in_order_and_stop_when_dropped() {
        stop_the_clock();
        let (list, note) = noted();
        let n = note.clone();
        let _a = after(ms(50), move || n("late"));
        let n = note.clone();
        let _b = after(ms(10), move || n("early"));
        drop(after(ms(20), move || note("never")));
        advance(ms(100));
        assert_eq!(*list.borrow(), ["early", "late"]);
    }

    #[test]
    fn a_repeating_timer_keeps_its_pace_and_may_stop_itself() {
        stop_the_clock();
        let holder: Rc<RefCell<Option<Timer>>> = Rc::default();
        let count = Rc::new(Cell::new(0));
        let (h, c) = (holder.clone(), count.clone());
        *holder.borrow_mut() = Some(every(ms(30), move || {
            c.set(c.get() + 1);
            if c.get() == 3 {
                h.borrow_mut().take();
            }
        }));
        advance(ms(95));
        assert_eq!(count.get(), 3);
        advance(ms(300));
        assert_eq!(count.get(), 3);
    }

    #[test]
    fn an_animation_ends_exactly_at_one_and_then_costs_nothing() {
        stop_the_clock();
        let (list, note) = noted();
        let _held = animate(ms(100), note);
        advance(ms(400));
        let list = list.borrow();
        assert_eq!(list.last(), Some(&1.0));
        assert_eq!(list.iter().filter(|v| **v == 1.0).count(), 1);
        assert!(list.windows(2).all(|w| w[0] <= w[1]) && list.len() > 5);
        assert!(RUNTIME.with(|r| r.timers.borrow().is_empty()));
    }

    #[test]
    fn work_from_another_thread_runs_here_and_answers() {
        let poster = Poster::here();
        let here = std::thread::current().id();
        let other = std::thread::spawn(move || {
            let on = poster.call(|| std::thread::current().id());
            poster.post(quit);
            on
        });
        run();
        assert_eq!(other.join().unwrap(), Some(here));
    }

    #[test]
    fn a_caller_is_not_left_waiting_for_a_thread_that_ended() {
        let poster = std::thread::spawn(Poster::here).join().unwrap();
        poster.post(|| ());
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || send.send(poster.call(|| 1)));
        // The job lies in the box of a thread that is gone. Whoever holds the poster must not hang on it.
        assert_eq!(receive.recv_timeout(ms(2000)), Ok(None));
    }
}
