//! Fuse as a whole: from the start to quitting, the icon by the clock, and what the user can ask of the app itself. The parts are made
//! and joined in [`compose`] and nowhere else.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use fuse_brain::{ClaudeBrain, ClaudeCodeStatus, ClaudeFreeStyleBrain, ClaudeMockupBrain, ClaudePageDesigner};
use fuse_contracts::*;
use fuse_core::{HookedActivation, SettingsFile};
use fuse_editing::{AppSetup, BlenderEditor, FigmaEditor, PowerPointEditor};
use fuse_overlay::{DeleteLog, FuseOverlay, SettingsWindow, open_settings};
use fuse_ui::Poster;
use fuse_voice::{LocalVoice, VoiceState};

use crate::claude_connection::ClaudeConnection;
use crate::commands::CommandBoard;
use crate::conductor::Conductor;
use crate::jobs::{Job, Turn};
use crate::launch_conductor::LaunchConductor;
use crate::log::{Log, Say};
use crate::skill_log::SkillLog;
use crate::start::{self, Hello, Starts};
use crate::updater::Updater;
use crate::usage::{Fact, Track, Usage};
use crate::win::tray::{MenuItem, Tray};
use crate::{crash, edition, win};

mod compose;
mod requests;

/// The number in the package, which the release script gives.
pub const VERSION: &str = match option_env!("FUSE_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
const HOW_TO_CALL: &str = if edition::IS_LAUNCH { "Fuse: hold Ctrl+Win+Alt to adjust a page" } else { "Fuse: hold Ctrl+Win+Alt" };
/// Windows frees whatever does not close in time.
const CLOSING: Duration = Duration::from_secs(5);

thread_local! {
    /// Both belong to the UI thread.
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    static SETTINGS: RefCell<Option<SettingsWindow>> = const { RefCell::new(None) };
}

/// The app, for parts that are made before it and tell it something later.
type Late = Arc<OnceLock<Weak<App>>>;

pub struct App {
    me: Weak<Self>,
    log: Arc<Log>,
    say: Say,
    ui: Poster,
    starts: Starts,
    settings: Arc<SettingsFile>,
    usage: Arc<Usage>,
    track: Track,
    overlay: Arc<FuseOverlay>,
    activation: Arc<HookedActivation>,
    updater: Arc<Updater>,
    /// False when this Fuse is only ever updated by hand.
    has_source: bool,
    install: Option<PathBuf>,
    commands: Arc<CommandBoard>,
    are_keys_failed: AtomicBool,
    kind: Kind,
    /// Stops the look for a new version that the user asked for.
    checking: Mutex<Cancel>,
    /// Ends the watch on the settings.
    watch: Mutex<Option<Box<dyn Send + Sync>>>,
}

enum Kind {
    Launch(Arc<LaunchConductor>),
    Full(Box<Full>),
}

/// What only the full edition has.
struct Full {
    conductor: Arc<Conductor>,
    connection: Arc<ClaudeConnection>,
    brain: Arc<ClaudeBrain>,
    mockups: Arc<ClaudeMockupBrain>,
    designer: Arc<ClaudePageDesigner>,
    hands: Arc<ClaudeFreeStyleBrain>,
    voice: Arc<LocalVoice>,
    figma: Arc<FigmaEditor>,
    power_point: Arc<PowerPointEditor>,
    blender: Arc<BlenderEditor>,
    setup: AppSetup,
    /// What Claude Code last said of itself.
    claude: Arc<Mutex<Option<ClaudeCodeStatus>>>,
    mic: Mutex<Option<f32>>,
    is_tutorial_started: AtomicBool,
    reset_asked: Mutex<Option<Instant>>,
    /// Adding the add-on to Blender.
    adding: Turn,
}

/// Runs Fuse until it quits. Called on the UI thread; a failure is one that keeps it from starting. What it gives back is still to be
/// closed.
pub fn run(log: Arc<Log>, say: Say, again: &win::single::Instance) -> Outcome<Arc<Usage>> {
    let path = match win::trial_folder() {
        Some(folder) => folder.join("settings.json"),
        None => SettingsFile::default_path(),
    };
    let settings = Arc::new(SettingsFile::open_knowing(path, win::registry::starts_with_windows));
    let is_first_launch = settings.current().language.is_none();
    forget_pasted_pictures(&say);
    let (app, mut messages) = App::compose(log, say, settings, is_first_launch)?;
    let weak = app.me.clone();
    crash::tell_with(move || {
        if let Some(app) = weak.upgrade() {
            app.overlay.show_error("Something went wrong. Try again.");
        }
    });
    app.begin(is_first_launch, &mut messages);
    let (ui, weak) = (app.ui.clone(), app.me.clone());
    let listening = again.listen(move || {
        let weak = weak.clone();
        ui.post(move || {
            if let Some(app) = weak.upgrade() {
                app.show_settings();
            }
        });
    });
    if let Err(e) = listening {
        (app.say)(&format!("Opening Fuse again will not show its settings: {e}"));
    }
    fuse_ui::run();
    app.end();
    Ok(app.usage.clone())
}

fn forget_pasted_pictures(say: &Say) {
    if let Err(e) = start::forget_pasted_pictures() {
        say(&format!("Could not clear pasted pictures: {e}"));
    }
}

/// The part of a failure that is written for the user, and all of it for the log.
fn told(e: &Fail) -> (String, String) {
    let message = match e {
        Fail::Because { message, .. } => message.clone(),
        Fail::Cancelled => "It was stopped.".into(),
    };
    (message, e.to_string())
}

impl App {
    /// Runs something on the UI thread, while Fuse is open.
    fn on_ui(&self, act: impl FnOnce(&Arc<Self>) + Send + 'static) {
        let me = self.me.clone();
        self.ui.post(move || {
            if let Some(app) = me.upgrade() {
                act(&app);
            }
        });
    }

    /// Runs something that may take a while.
    fn away(&self, act: impl FnOnce(&Arc<Self>) + Send + 'static) {
        if let Some(app) = self.me.upgrade() {
            Job::start(move || act(&app));
        }
    }

    fn full(&self) -> Option<&Full> {
        match &self.kind {
            Kind::Full(full) => Some(full),
            Kind::Launch(_) => None,
        }
    }

    /// Shows an answer that is there all at once.
    fn reply(&self, text: &str) {
        self.overlay.begin_reply();
        self.overlay.append_reply(text);
    }

    fn fail(&self, e: &Fail) {
        let (message, detail) = told(e);
        (self.say)(&detail);
        self.overlay.show_error(&message);
    }

    // ---- Starting

    /// What starting had to say comes together in one message, so none hides another.
    fn begin(&self, is_first_launch: bool, messages: &mut Vec<String>) {
        if is_first_launch {
            self.away(|app| app.mark_launched());
            // Or the second start would take this version for an update.
            if let Err(e) = self.starts.note_version(VERSION) {
                (self.say)(&format!("Could not read or write the seen version: {e}"));
            }
        }
        match self.starts.take_failed_update() {
            Ok(said) => messages.extend(said),
            Err(e) => (self.say)(&format!("Could not read the failed update from last time: {e}")),
        }
        let now = self.settings.current();
        (self.track)(
            "app_started",
            &[
                ("first_launch", is_first_launch.into()),
                ("voice", now.voice_enabled.into()),
                ("summon_key", Fact::name(&now.summon_key)),
                ("menu_key", now.menu_key_enabled.into()),
                ("start_with_windows", now.start_with_windows.into()),
                ("keep_brand", now.keep_brand.into()),
                ("tutorial_done", now.tutorial_done.into()),
                ("problems", messages.len().into()),
            ],
        );
        if !messages.is_empty() {
            self.overlay.show_error(&messages.join("\n\n"));
        }
        match &self.kind {
            // A problem at the start has the island; the peek says "Adjust" anyway.
            Kind::Launch(_) if is_first_launch && messages.is_empty() => self.greet(Hello::first_launch()),
            Kind::Launch(_) if is_first_launch => {}
            Kind::Launch(_) => self.say_hello_after_update(now.tutorial_done),
            // Connect Claude first, then the practice; the practice needs no Claude, so leaving the panel for later still starts it.
            Kind::Full(full) => {
                full.connection.open(!is_first_launch);
                if !is_first_launch {
                    self.say_hello_after_update(now.tutorial_done);
                }
            }
        }
    }

    /// Not saved, the next start is a first launch again: worth telling, not worth stopping for.
    fn mark_launched(&self) {
        let mut settings = self.settings.current();
        settings.language = Some(UiLanguage::English);
        if let Err(e) = self.settings.save(settings) {
            let (message, detail) = told(&e);
            (self.say)(&format!("The first launch was not saved: {detail}"));
            self.overlay.show_error(&format!("Settings could not be saved: {message}"));
        }
    }

    fn say_hello_after_update(&self, is_tutorial_done: bool) {
        match self.starts.hello_after_update(VERSION, is_tutorial_done, edition::IS_LAUNCH) {
            Ok(hello) => hello.into_iter().for_each(|hello| self.greet(hello)),
            Err(e) => (self.say)(&format!("Could not read or write the seen version: {e}")),
        }
    }

    fn greet(&self, hello: Hello) {
        match hello.stays {
            Some(stays) => self.overlay.show_hello_for(&hello.text, stays),
            None => self.overlay.show_hello(&hello.text),
        }
    }

    /// After the panel that connects Claude.
    fn start_tutorial_once(&self) {
        if let Some(full) = self.full()
            && !self.settings.current().tutorial_done
            && !full.is_tutorial_started.swap(true, Ordering::Relaxed)
        {
            full.conductor.start_tutorial();
        }
    }

    // ---- What happens

    /// On the UI thread.
    fn on_overlay(&self, event: OverlayEvent) {
        match event {
            OverlayEvent::DiagnosticAction(action) => self.on_diagnostic_action(action),
            OverlayEvent::CopyReportRequested => self.copy_report(),
            OverlayEvent::OpenLogRequested => self.open_log(),
            OverlayEvent::CommandChosen(id) => {
                self.commands.run(&id);
            }
            OverlayEvent::ClaudeSetupChosen(action) => {
                if let Some(full) = self.full() {
                    full.connection.choose(action);
                }
            }
            event => {
                if matches!(event, OverlayEvent::CancelRequested) {
                    self.checking.lock().unwrap().cancel();
                    if let Some(full) = self.full() {
                        full.adding.cancel();
                    }
                }
                match &self.kind {
                    Kind::Launch(conductor) => conductor.on_overlay(event),
                    Kind::Full(full) => full.conductor.on_overlay(event),
                }
            }
        }
    }

    fn on_keys(&self, event: ActivationEvent) {
        match &self.kind {
            Kind::Launch(conductor) => conductor.on_keys(event),
            Kind::Full(full) => full.conductor.on_keys(event),
        }
    }

    // ---- The icon by the clock

    fn show_tray(&self) {
        let (menu, settings) = (self.me.clone(), self.me.clone());
        let tray = Tray::new(
            HOW_TO_CALL,
            move |is_shift| menu.upgrade().map(|app| app.menu(is_shift)).unwrap_or_default(),
            move || {
                if let Some(app) = settings.upgrade() {
                    app.show_settings();
                }
            },
        );
        TRAY.set(Some(tray));
    }

    /// A waiting update, a problem to look at, settings, and quit. Everything else is a word in the text box.
    fn menu(&self, is_shift: bool) -> Vec<MenuItem> {
        let item = |text: String, act: fn(&Arc<Self>)| {
            let me = self.me.clone();
            MenuItem::new(text, move || {
                if let Some(app) = me.upgrade() {
                    act(&app);
                }
            })
        };
        let mut items = vec![];
        if let Some(update) = self.updater.menu_item() {
            items.push(item(update, |app| app.away(|app| app.updater.restart_into_update())));
        }
        let needs_attention = self.needs_attention();
        // Shift shows it too, for whoever is helping the user.
        if needs_attention || is_shift {
            let text = if needs_attention { "Fuse needs attention" } else { "Diagnose" };
            items.push(item(text.into(), |app| app.show_diagnostics()));
        }
        items.push(item("Settings".into(), |app| app.show_settings()));
        items.push(item("Quit Fuse".into(), |_| fuse_ui::quit()));
        items
    }

    /// Only what is known without asking anyone: the keys, the voice and Claude Code's last answer.
    fn needs_attention(&self) -> bool {
        self.are_keys_failed.load(Ordering::Relaxed)
            || !self.activation.health().hooks_installed
            || self.full().is_some_and(|full| {
                full.voice.status().state == VoiceState::Failed
                    || full.claude.lock().unwrap().as_ref().is_some_and(|claude| !claude.found || claude.signed_in == Some(false))
                    || !start::problems(&start::claude_folders()).is_empty()
            })
    }

    // ---- Settings

    /// On the UI thread. One window, brought to the front when it is open.
    fn show_settings(&self) {
        let is_open = SETTINGS.with_borrow(Option::is_some);
        if !is_open {
            let delete_log: Option<DeleteLog> = self.full().map(|_| -> DeleteLog {
                Arc::new(|| {
                    let deleted = SkillLog::new(SkillLog::default_path()).delete();
                    deleted.map_err(|e| Fail::new(format!("Couldn't delete the skill log: {e}"), "deleting from Settings"))
                })
            });
            match open_settings(self.settings.clone(), delete_log, edition::IS_LAUNCH) {
                // Later: it is still closing when it says so.
                Ok(opened) => {
                    opened.window.on_closed(|| fuse_ui::later(|| drop(SETTINGS.take())));
                    SETTINGS.set(Some(opened));
                }
                Err(e) => return self.fail(&e),
            }
        }
        let window = SETTINGS.with_borrow(|open| open.as_ref().map(|open| open.window.clone()));
        if let Some(window) = window {
            if window.is_minimized() {
                window.restore();
            }
            window.bring_forward();
        }
    }

    // ---- Quitting

    /// After the last message. What was made last closes first.
    fn end(&self) {
        self.updater.apply_on_exit();
        forget_pasted_pictures(&self.say);
        drop(TRAY.take());
        drop(SETTINGS.take());
        *self.watch.lock().unwrap() = None;
        self.updater.close();
        match &self.kind {
            Kind::Launch(conductor) => conductor.close(),
            Kind::Full(full) => {
                full.conductor.close();
                full.connection.close();
                full.adding.close();
                full.close();
            }
        }
        self.overlay.close();
    }
}

impl Full {
    /// Ends Claude's processes and the voice, all at once: each may take a few seconds.
    fn close(&self) {
        let (send, closed) = mpsc::channel();
        let (brain, mockups, designer) = (self.brain.clone(), self.mockups.clone(), self.designer.clone());
        let (hands, voice) = (self.hands.clone(), self.voice.clone());
        let all: [Box<dyn FnOnce() + Send>; 5] = [
            Box::new(move || brain.close()),
            Box::new(move || mockups.close()),
            Box::new(move || designer.close()),
            Box::new(move || hands.close()),
            Box::new(move || voice.disable()),
        ];
        for close in all {
            let send = send.clone();
            thread::spawn(move || {
                close();
                let _ = send.send(());
            });
        }
        drop(send);
        let until = Instant::now() + CLOSING;
        for _ in 0..5 {
            if closed.recv_timeout(until.saturating_duration_since(Instant::now())).is_err() {
                return;
            }
        }
    }
}
