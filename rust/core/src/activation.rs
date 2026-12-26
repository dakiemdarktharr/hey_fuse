//! Global keyboard and mouse hooks around [`ActivationMachine`]. Events are raised in order on one background thread, never inside
//! the hook, because Windows drops hooks that answer slowly.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use fuse_contracts::{
    ActivationEvent, ActivationSource, Fail, PixelPoint, PixelRect, SettingsStore, Sink, SummonKey, UserInput, UserInputKind,
    UserInputWatch,
};

use crate::activation_machine::{ActivationHost, ActivationMachine};
use crate::hook_keeper::{ActivationHealth, HookHost, HookKeeper, HookStatus};
use crate::input_watch::Watchers;
use crate::keys::{self, KeyStroke};
use crate::restart_request::RestartRequest;
use crate::win::hooks::{self, DesktopSwitchHook, HookListener, InputHooks, Message, MouseEvent, MouseKind, Timer};
use crate::win::{self, DpiView, integrity};

/// How long a single key (Menu, or the summon key) must be held alone to summon Fuse. A Caps Lock tap is about 100 ms;
/// shorter than this, the key does its own job.
const HOLD_MS: u32 = 350;
const HELD_CHECK_MS: u32 = 100;
const WATCHDOG_MS: u32 = 5000;

/// Posted to the hook thread.
const START_DRAWING: u32 = 0;
const RESTART: u32 = 1;

/// Fit for the user.
const CANNOT_LISTEN: &str =
    "Fuse could not listen for its shortcut keys. Restart Fuse; if that fails, check whether security software is blocking it.";

/// First step on the hook thread. Tests make it fail, to see a failed start without installing hooks.
type Prepare = Arc<dyn Fn() -> Result<DpiView, String> + Send + Sync>;

/// The real [`ActivationSource`], and the [`UserInputWatch`] that hears through the same hooks. Dropping it takes the hooks off.
pub struct HookedActivation {
    settings: Arc<dyn SettingsStore>,
    sink: Sink<ActivationEvent>,
    watchers: Arc<Watchers>,
    prepare: Prepare,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Kept after a failed start: it says why.
    status: Option<Arc<HookStatus>>,
    running: Option<Running>,
}

struct Running {
    thread: JoinHandle<()>,
    thread_id: u32,
    restart: Arc<RestartRequest>,
}

impl HookedActivation {
    /// `sink` hears one `Ended` per hold, when the keys are released or the hold is cancelled. After a completed loop the hold goes
    /// on, so `Cancelled` can still follow it when the user presses Esc.
    pub fn new(settings: Arc<dyn SettingsStore>, sink: Sink<ActivationEvent>) -> Self {
        Self { settings, sink, watchers: Arc::default(), prepare: Arc::new(DpiView::physical_pixels), state: Mutex::default() }
    }

    /// How the hooks are doing.
    pub fn health(&self) -> ActivationHealth {
        let state = self.state.lock().unwrap();
        state.status.as_ref().map_or_else(
            || ActivationHealth { problem: Some("Not started.".into()), ..HookStatus::default().health(0) },
            |status| status.health(win::tick()),
        )
    }

    /// Takes the hooks off and puts them back, or starts them if they never started. Any hold in progress is cancelled.
    pub fn restart_hooks(&self) -> Result<(), Fail> {
        // Not locked while waiting, so that requests made meanwhile can share the answer.
        let running = self.state.lock().unwrap().running.as_ref().map(|r| (r.restart.clone(), r.thread_id));
        match running {
            None => self.start(),
            Some((restart, thread)) => {
                restart.ask(|| hooks::post(thread, RESTART).map_err(|e| e.to_string())).map_err(|why| Fail::new(CANNOT_LISTEN, why))
            }
        }
    }

    fn run(&self, status: Arc<HookStatus>) -> Result<Running, String> {
        let restart = Arc::new(RestartRequest::new(Duration::from_secs(5)));
        let (told, events) = mpsc::channel();
        let (sink, watchers) = (self.sink.clone(), self.watchers.clone());
        // Ends by itself once the hook thread, which holds the only sender, is gone.
        thread::Builder::new()
            .name("Fuse activation events".into())
            .spawn(move || raise_events(&events, &sink, &watchers))
            .map_err(|e| e.to_string())?;

        let (ready, is_ready) = mpsc::sync_channel(1);
        let (settings, watchers) = (self.settings.clone(), self.watchers.clone());
        let (prepare, requests) = (self.prepare.clone(), restart.clone());
        let thread = thread::Builder::new()
            .name("Fuse hooks".into())
            .spawn(move || run_hooks(HookThread::new(settings, told, watchers, status), &prepare, &requests, &ready))
            .map_err(|e| e.to_string())?;
        let thread_id = is_ready.recv().unwrap_or_else(|_| Err("The hook thread stopped unexpectedly.".into()))?;
        Ok(Running { thread, thread_id, restart })
    }
}

impl ActivationSource for HookedActivation {
    fn start(&self) -> Result<(), Fail> {
        let mut state = self.state.lock().unwrap();
        if state.running.is_some() {
            return Err(Fail::new(CANNOT_LISTEN, "Already started."));
        }
        let status = Arc::new(HookStatus::default());
        state.status = Some(status.clone());
        state.running = Some(self.run(status).map_err(|why| Fail::new(CANNOT_LISTEN, why))?);
        Ok(())
    }

    fn start_drawing(&self) {
        let thread = self.state.lock().unwrap().running.as_ref().map(|r| r.thread_id);
        match thread.map(|thread| hooks::post(thread, START_DRAWING)) {
            None => win::trace("Fuse was asked to draw before its hooks were started."),
            Some(Err(e)) => win::trace(&format!("Fuse could not start drawing: {e}")),
            Some(Ok(())) => {}
        }
    }
}

impl UserInputWatch for HookedActivation {
    fn watch(&self, on: Box<dyn FnMut(UserInput) + Send>) -> Box<dyn Send> {
        Box::new(self.watchers.add(on))
    }
}

impl Drop for HookedActivation {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(running) = state.running.take() else { return };
        // Refused only while the thread's queue is full; the keyboard must not stay hooked because of that.
        while hooks::quit(running.thread_id).is_err() && !running.thread.is_finished() {
            thread::sleep(Duration::from_millis(1));
        }
        let _ = running.thread.join();
    }
}

enum Told {
    Activation(ActivationEvent),
    Input(UserInput),
}

fn raise_events(events: &Receiver<Told>, sink: &Sink<ActivationEvent>, watchers: &Watchers) {
    for event in events {
        match event {
            Told::Activation(event) => sink(event),
            Told::Input(input) => watchers.tell(input),
        }
    }
}

/// Everything on the hook thread, from installing the hooks to taking them off. Answers `ready` with its thread id.
fn run_hooks(work: HookThread, prepare: &Prepare, requests: &RestartRequest, ready: &SyncSender<Result<u32, String>>) {
    let work = Rc::new(work);
    let mut keeper = HookKeeper::new(work.status.clone());
    let thread_id = hooks::become_hook_thread();
    let set_up = || -> Result<_, String> {
        let view = prepare()?;
        let listening = hooks::listen(work.clone());
        keeper.install(&*work)?;
        let desktop_hook = DesktopSwitchHook::install()?;
        let watchdog = Timer::start(WATCHDOG_MS).map_err(|e| e.to_string())?;
        Ok((watchdog, desktop_hook, listening, view))
    };
    let (watchdog, _desktop_hook, _listening, _view) = match set_up() {
        Ok(parts) => parts,
        Err(why) => {
            keeper.remove(&*work, Some(why.clone()));
            let _ = ready.send(Err(why));
            return;
        }
    };
    let _ = ready.send(Ok(thread_id));

    while let Some(message) = hooks::next_message() {
        match message {
            Message::Posted(START_DRAWING) => work.with_machine(None, |machine, host| machine.start_drawing(host)),
            Message::Posted(RESTART) => requests.answer(|| keeper.restart(&*work)),
            Message::Timer(id) if id == watchdog.id() => keeper.check_dropped(&*work),
            Message::Timer(id) => work.on_timer(id),
            Message::Posted(_) | Message::Other => {}
        }
    }
    keeper.remove(&*work, None);
    work.reset();
}

/// The state machine with what it needs from Windows. Lives on the hook thread.
struct HookThread {
    settings: Arc<dyn SettingsStore>,
    told: Sender<Told>,
    watchers: Arc<Watchers>,
    status: Arc<HookStatus>,
    machine: RefCell<ActivationMachine>,
    hooks: RefCell<Option<InputHooks>>,
    timers: RefCell<Timers>,
}

#[derive(Default)]
struct Timers {
    /// Runs while a single key is pending.
    hold: Option<Timer>,
    /// Runs while Fuse is active, to notice releases the hook never heard.
    held: Option<Timer>,
}

impl HookThread {
    fn new(settings: Arc<dyn SettingsStore>, told: Sender<Told>, watchers: Arc<Watchers>, status: Arc<HookStatus>) -> Self {
        Self {
            settings,
            told,
            watchers,
            status,
            machine: RefCell::new(ActivationMachine::new()),
            hooks: RefCell::default(),
            timers: RefCell::default(),
        }
    }

    /// Runs one step of the state machine, then does what it asked for. `mouse` is the event being handled, if it is one.
    ///
    /// Keys are only sent once the machine is no longer borrowed: Windows calls the hooks again while they are being sent.
    fn with_machine<T>(&self, mouse: Option<MouseEvent>, step: impl FnOnce(&mut ActivationMachine, &mut Host) -> T) -> T {
        let mut host = Host { thread: self, keys: Vec::new(), replays_mouse: false };
        let result = {
            let mut machine = self.machine.borrow_mut();
            let result = step(&mut machine, &mut host);
            let mut timers = self.timers.borrow_mut();
            sync(&mut timers.hold, machine.is_pending(), HOLD_MS);
            sync(&mut timers.held, machine.is_active(), HELD_CHECK_MS);
            result
        };
        if !host.keys.is_empty()
            && let Err(e) = hooks::send_keys(&host.keys)
        {
            win::trace(&format!("Fuse could not send keys to Windows ({e})."));
        }
        if host.replays_mouse
            && let Some(event) = mouse
            && let Err(e) = hooks::send_mouse(event)
        {
            win::trace(&format!("Fuse could not send a mouse event to Windows ({e})."));
        }
        result
    }

    fn on_timer(&self, id: usize) {
        let (is_hold, is_held) = {
            let timers = self.timers.borrow();
            let is = |timer: &Option<Timer>| timer.as_ref().is_some_and(|t| t.id() == id);
            (is(&timers.hold), is(&timers.held))
        };
        if is_hold {
            self.with_machine(None, |machine, host| machine.on_hold_elapsed(host));
        } else if is_held {
            self.with_machine(None, |machine, host| machine.check_still_held(host));
        }
    }

    /// Costs the hook nothing while nobody listens.
    fn tell_input(&self, kind: UserInputKind, at: PixelPoint) {
        if !self.watchers.is_empty() {
            let _ = self.told.send(Told::Input(UserInput { kind, at }));
        }
    }
}

fn sync(timer: &mut Option<Timer>, is_wanted: bool, ms: u32) {
    if !is_wanted {
        *timer = None;
    } else if timer.is_none() {
        // Without the timer the key still works as a normal key, and the next event tries again.
        *timer = Timer::start(ms).inspect_err(|e| win::trace(&format!("Fuse could not start a timer ({e})."))).ok();
    }
}

impl HookListener for HookThread {
    fn key(&self, key: KeyStroke, is_own: bool) -> bool {
        self.status.seen(win::tick());
        if is_own {
            return false;
        }
        if !key.up {
            let kind = if key.vk == keys::ESCAPE { UserInputKind::Escape } else { UserInputKind::Key };
            self.tell_input(kind, PixelPoint::default());
        }
        self.with_machine(None, |machine, host| machine.on_key(host, key))
    }

    fn mouse(&self, event: MouseEvent, is_own: bool) -> bool {
        self.status.seen(win::tick());
        if is_own || event.kind == MouseKind::Other {
            return false;
        }
        match event.kind {
            MouseKind::LeftUp => {}
            MouseKind::Move => self.tell_input(UserInputKind::Move, event.at),
            MouseKind::Wheel | MouseKind::SidewaysWheel => self.tell_input(UserInputKind::Wheel, event.at),
            _ => self.tell_input(UserInputKind::Button, event.at),
        }
        self.with_machine(Some(event), |machine, host| match event.kind {
            MouseKind::Move => {
                machine.on_move(host, event.at);
                false
            }
            MouseKind::LeftDown => machine.on_left_down(host, event.at),
            MouseKind::LeftUp => machine.on_left_up(host, event.at),
            _ => machine.on_other_mouse(host),
        })
    }

    /// Releases made on the lock screen or an elevation prompt never reach us.
    fn desktop_switched(&self) {
        self.reset();
    }
}

impl HookHost for HookThread {
    fn install(&self) -> Result<(), String> {
        let hooks = InputHooks::install().map_err(|e| e.to_string())?;
        *self.hooks.borrow_mut() = Some(hooks);
        Ok(())
    }
    fn remove(&self) {
        let hooks = self.hooks.borrow_mut().take();
        drop(hooks);
    }
    fn reset(&self) {
        self.with_machine(None, |machine, host| machine.reset(host));
    }
    fn last_input(&self) -> Option<u32> {
        hooks::last_input()
    }
    fn now(&self) -> u32 {
        win::tick()
    }
    fn is_admin_in_front(&self) -> bool {
        integrity::is_front_window_above_us()
    }
}

/// What the state machine sees of Windows during one step. What it sends is collected here and sent after the step.
struct Host<'a> {
    thread: &'a HookThread,
    keys: Vec<KeyStroke>,
    replays_mouse: bool,
}

impl ActivationHost for Host<'_> {
    fn menu_key_enabled(&self) -> bool {
        self.thread.settings.current().menu_key_enabled
    }
    fn summon_key(&self) -> SummonKey {
        self.thread.settings.current().summon_key
    }
    fn cursor(&self) -> PixelPoint {
        hooks::cursor()
    }
    fn is_key_down(&self, vk: u16) -> bool {
        hooks::is_key_down(vk)
    }
    fn monitor_at(&self, at: PixelPoint) -> Option<PixelRect> {
        win::monitor_at(at)
    }
    fn inject(&mut self, keys: &[KeyStroke]) {
        self.keys.extend_from_slice(keys);
    }
    fn replay_mouse(&mut self) {
        self.replays_mouse = true;
    }
    fn tell(&mut self, event: ActivationEvent) {
        // The event thread ends only after this one, so it is always there to hear it.
        let _ = self.thread.told.send(Told::Activation(event));
    }
}

#[cfg(test)]
mod tests;
