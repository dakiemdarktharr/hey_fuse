//! Makes the parts and joins them.

use fuse_brain::{BrainOptions, ClaudeCodeSetup, CodexImageGenerator, CodexOptions, SetupEvent};
use fuse_core::DesktopCapture;
use fuse_design::{DesignAdvisor, GUIDE, page_svg, slop_check};
use fuse_editing::PictureShelf;
use fuse_free_style::FreeStyleRunner;
use fuse_overlay::{OpenPage, Setup, ideas_window, page_picture};
use fuse_pointing::{AutomationReader, ControlResolver};
use fuse_voice::{Listeners, VoiceDownload};

use super::*;
use crate::brand_memory::BrandMemory;
use crate::claude_connection;
use crate::conductor::{Parts, SORRY};
use crate::launch_conductor::{self, no_parts};
use crate::page_adjuster::{self, PageAdjuster};
use crate::page_studio::StudioParts;
use crate::updater::{self, VelopackFeed};
use crate::win::desktop::{active_handle, active_title, active_window, main_window};
use crate::win::registry;
use crate::{usage, voice_models};

/// How often the text box lists every command for someone new.
const FIRST_OPENINGS: u32 = 20;

/// What both editions are made with.
struct Base {
    say: Say,
    note: Sink<String>,
    ui: Poster,
    late: Late,
    settings: Arc<SettingsFile>,
    track: Track,
    open_page: OpenPage,
    /// Where the browser in Fuse's own windows keeps its things.
    browser_folder: PathBuf,
}

impl App {
    /// Called on the UI thread. Also gives what starting has to tell the user.
    pub(super) fn compose(
        log: Arc<Log>,
        say: Say,
        settings: Arc<SettingsFile>,
        is_first_launch: bool,
    ) -> Outcome<(Arc<Self>, Vec<String>)> {
        let ui = Poster::here();
        let late = Late::default();
        let note: Sink<String> = {
            let say = say.clone();
            Arc::new(move |line| say(&line))
        };
        let usage = Arc::new(make_usage(&say, &settings));
        let track: Track = {
            let usage = usage.clone();
            Arc::new(move |name, facts| usage.track(name, facts))
        };
        let base = Base {
            say: say.clone(),
            note,
            ui: ui.clone(),
            late: late.clone(),
            settings: settings.clone(),
            track: track.clone(),
            open_page: Arc::new(open_page),
            browser_folder: win::data_folder().join("ideas"),
        };
        let install = updater::install_folder();
        let activation = {
            let late = late.clone();
            // It starts only when everything is there.
            Arc::new(HookedActivation::new(
                settings.clone(),
                Arc::new(move |event| {
                    if let Some(app) = late.get().and_then(Weak::upgrade) {
                        app.on_keys(event);
                    }
                }),
            ))
        };
        let (overlay, commands, kind) =
            if edition::IS_LAUNCH { base.launch()? } else { base.full(&activation, install.as_deref(), is_first_launch)? };

        let feed = Arc::new(VelopackFeed::new());
        let has_source = feed.has_source();
        let current_job: Box<dyn Fn() -> Job + Send + Sync> = match &kind {
            Kind::Launch(conductor) => {
                let conductor = conductor.clone();
                Box::new(move || conductor.job())
            }
            Kind::Full(full) => {
                let conductor = full.conductor.clone();
                Box::new(move || conductor.job())
            }
        };
        let updater = Updater::new(feed, base.updater_outside(current_job));
        let app = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            log,
            say,
            ui,
            starts: Starts::new(win::data_folder()),
            settings,
            usage,
            track,
            overlay,
            activation,
            updater,
            has_source,
            install,
            commands,
            are_keys_failed: AtomicBool::new(false),
            kind,
            checking: Mutex::default(),
            watch: Mutex::default(),
        });
        let _ = late.set(app.me.clone());
        let messages = app.join();
        Ok((app, messages))
    }

    /// Everything is made; now it starts to work.
    fn join(&self) -> Vec<String> {
        let mut messages = vec![];
        // Unread settings are guesses, and a guess must not switch on a start with Windows that the user switched off.
        if self.settings.read_problem().is_none() {
            messages.extend(self.start_with_windows(self.settings.current().start_with_windows).err());
        }
        let (me, was) = (self.me.clone(), Mutex::new(self.settings.current().start_with_windows));
        let watch = self.settings.on_change(Box::new(move |now| {
            let is_other = std::mem::replace(&mut *was.lock().unwrap(), now.start_with_windows) != now.start_with_windows;
            if is_other
                && let Some(app) = me.upgrade()
                && let Err(message) = app.start_with_windows(now.start_with_windows)
            {
                app.overlay.show_error(&message);
            }
        }));
        *self.watch.lock().unwrap() = Some(watch);
        self.show_tray();
        self.add_commands();
        self.updater.start();
        if let Some(problem) = self.settings.read_problem() {
            let (message, detail) = told(problem);
            (self.say)(&format!("Settings were not read: {detail}"));
            messages.push(message);
        }
        if let Some(damaged) = self.settings.unreadable_file() {
            let kept = damaged.display();
            messages.push(format!("Your settings file was damaged, so Fuse is using the defaults. The old file was kept at {kept}."));
        }
        if let Some(Err(e)) = self.full().map(|full| full.figma.start()) {
            let (message, detail) = told(&e);
            (self.say)(&detail);
            messages.push(message);
        }
        // Without the keys only the island works.
        if let Err(e) = self.activation.start() {
            let (message, detail) = told(&e);
            (self.say)(&detail);
            self.are_keys_failed.store(true, Ordering::Relaxed);
            messages.push(message);
        }
        messages
    }

    /// Fails with what the user should know.
    fn start_with_windows(&self, on: bool) -> Result<(), String> {
        let set = || {
            if win::trial_folder().is_some() {
                return Ok(());
            }
            if !on {
                return registry::do_not_start_with_windows();
            }
            let program = match self.install.as_deref().and_then(start::program_to_start) {
                Some(program) => program,
                None => std::env::current_exe().map_err(|e| e.to_string())?,
            };
            registry::start_with_windows(&program)
        };
        set().map_err(|e| {
            (self.say)(&format!("Starting with Windows could not be set to {on}: {e}"));
            if on {
                "Fuse couldn't set itself to start with Windows because Windows blocked it. Open Fuse yourself.".into()
            } else {
                "Fuse will still start with Windows, because Windows blocked the change. Turn it off in Task Manager, under Startup apps."
                    .into()
            }
        })
    }
}

fn make_usage(say: &Say, settings: &Arc<SettingsFile>) -> Usage {
    let (say, settings) = (say.clone(), settings.clone());
    let common = vec![
        ("app_version", VERSION.into()),
        ("os_build", win::windows_build().into()),
        ("screens", win::screens().into()),
        ("scale_percent", win::scale_percent().into()),
    ];
    Usage::new(usage::Setup::new(Box::new(move || settings.current().share_usage), common, Box::new(move |line| say(line))))
}

/// In the user's own browser. Only pages: Windows would also start a program by its path.
fn open_page(page: &str) -> Outcome<()> {
    let is_page =
        ["https://", "http://"].iter().any(|start| page.get(..start.len()).is_some_and(|given| given.eq_ignore_ascii_case(start)));
    let open = if is_page { win::open(page) } else { Err("it is not a web address".into()) };
    open.map_err(|e| Fail::new("Fuse couldn't open the page in your browser. Try again.", e))
}

fn notify(ui: &Poster, text: String, is_problem: bool) {
    ui.post(move || TRAY.with_borrow(|tray| tray.iter().for_each(|tray| tray.notify(&text, is_problem))));
}

fn describe(ui: &Poster, text: String) {
    ui.post(move || TRAY.with_borrow(|tray| tray.iter().for_each(|tray| tray.describe(&text))));
}

impl Base {
    /// The app, for a part that speaks from a thread of its own, maybe before the app is there.
    fn app(&self) -> impl Fn() -> Option<Arc<App>> + Clone + Send + Sync + use<> {
        let (ui, late) = (self.ui.clone(), self.late.clone());
        // The UI thread is the one that makes it, so it never waits.
        move || if ui.is_here() { late.get()?.upgrade() } else { late.wait().upgrade() }
    }

    fn overlay(&self, images: Option<Arc<dyn ImageGenerator>>, adjust_only: bool) -> Outcome<Arc<FuseOverlay>> {
        let app = self.app();
        let overlay = FuseOverlay::new(Setup {
            settings: self.settings.clone(),
            images,
            adjust_only,
            events: Arc::new(move |event| {
                if let Some(app) = app() {
                    app.on_overlay(event);
                }
            }),
            noted: self.note.clone(),
            browser_folder: self.browser_folder.clone(),
            open_page: self.open_page.clone(),
        })?;
        Ok(Arc::new(overlay))
    }

    fn capture(&self) -> Arc<DesktopCapture> {
        let (say, ui) = (self.say.clone(), self.ui.clone());
        Arc::new(DesktopCapture::new(
            self.settings.clone(),
            Arc::new(move |e| {
                let (message, detail) = told(&e);
                say(&format!("Saving a screenshot copy failed: {detail}"));
                notify(&ui, message, true);
            }),
        ))
    }

    fn board(&self, overlay: &Arc<FuseOverlay>) -> Arc<CommandBoard> {
        let (settings, openings, ui) = (self.settings.clone(), Mutex::new(0), self.ui.clone());
        let list_all = move || {
            if !settings.current().tutorial_done {
                return true;
            }
            let mut openings = openings.lock().unwrap();
            *openings += 1;
            *openings <= FIRST_OPENINGS
        };
        let on_ui = Box::new(move |run: Arc<dyn Fn() + Send + Sync>| ui.post(move || run()));
        Arc::new(CommandBoard::new(overlay.clone(), self.say.clone(), self.track.clone(), Box::new(list_all), on_ui))
    }

    fn updater_outside(&self, current_job: Box<dyn Fn() -> Job + Send + Sync>) -> updater::Outside {
        let (warn, ready, exit, say) = (self.ui.clone(), self.ui.clone(), self.ui.clone(), self.say.clone());
        updater::Outside {
            current_job,
            log: self.say.clone(),
            warn: Arc::new(move |text| notify(&warn, text.into(), true)),
            ready: Arc::new(move |version| {
                notify(&ready, format!("Fuse {version} is ready — right-click the icon to update."), false);
            }),
            tell_next_start: Arc::new(move |message| {
                if let Err(e) = Starts::new(win::data_folder()).keep_failed_update(message) {
                    say(&format!("Could not keep the failed update for the next start: {e}"));
                }
            }),
            exit: Box::new(move || exit.post(fuse_ui::quit)),
            wait: Box::new(|time, cancel| cancel.sleep(time)),
        }
    }

    /// The island and Adjust page. Nothing here asks an AI, listens to the microphone or opens a port.
    fn launch(&self) -> Outcome<(Arc<FuseOverlay>, Arc<CommandBoard>, Kind)> {
        let overlay = self.overlay(None, true)?;
        let reader = Arc::new(AutomationReader::new(self.note.clone()));
        let adjuster = PageAdjuster::new(page_adjuster::Setup {
            overlay: overlay.clone(),
            reader: reader.clone(),
            capture: self.capture(),
            window: Arc::new(active_handle),
            bounds: Arc::new(active_window),
            main_window: Arc::new(main_window),
            log: self.say.clone(),
            track: self.track.clone(),
            no_parts: no_parts(),
        });
        let editor = overlay.clone();
        let conductor = LaunchConductor::new(launch_conductor::Setup {
            overlay: overlay.clone(),
            reader,
            adjuster,
            is_editing: Box::new(move || editor.is_editing()),
            log: self.say.clone(),
            track: self.track.clone(),
        });
        let commands = self.board(&overlay);
        Ok((overlay, commands, Kind::Launch(conductor)))
    }

    fn full(
        &self,
        activation: &Arc<HookedActivation>,
        install: Option<&std::path::Path>,
        is_first_launch: bool,
    ) -> Outcome<(Arc<FuseOverlay>, Arc<CommandBoard>, Kind)> {
        let pictures = Arc::new(PictureShelf::new());
        let figma = Arc::new(FigmaEditor::new(pictures.clone()));
        let power_point = Arc::new(PowerPointEditor::new(pictures.clone()));
        let blender = Arc::new(BlenderEditor::new());
        let editors: Vec<Arc<dyn AppEditor>> = vec![power_point.clone(), blender.clone(), figma.clone()];
        let guides = editors.iter().map(|editor| (editor.app(), editor.action_guide().to_owned())).collect();

        let advisor = Arc::new(DesignAdvisor::new(self.note.clone()));
        let brain = Arc::new(ClaudeBrain::new(advisor, GUIDE, guides, BrainOptions::default(), self.note.clone()));
        let mockups = Arc::new(ClaudeMockupBrain::new(BrainOptions::default(), self.note.clone()));
        let hands = Arc::new(ClaudeFreeStyleBrain::new(BrainOptions::default(), self.note.clone()));
        let images = Arc::new(CodexImageGenerator::new(CodexOptions::default(), self.note.clone()));
        let say = self.say.clone();
        let designer = Arc::new(ClaudePageDesigner::new(
            Arc::new(move |svg| page_svg::clean(svg, &mut |line| say(&line))),
            Some(Arc::new(slop_check::find)),
            ClaudePageDesigner::recommended(),
            self.note.clone(),
        ));

        let overlay = self.overlay(Some(images.clone()), false)?;
        let reader = Arc::new(AutomationReader::new(self.note.clone()));
        let capture = self.capture();
        let voice = self.voice(&overlay, install);
        let runner = FreeStyleRunner {
            brain: hands.clone(),
            capture: capture.clone(),
            reader: reader.clone(),
            watch: activation.clone(),
            diagnostic: self.note.clone(),
        };
        let (app, say) = (self.app(), self.say.clone());
        let ideas = ideas_window(
            self.browser_folder.clone(),
            self.open_page.clone(),
            move |event| {
                if let Some(app) = app()
                    && let Some(full) = app.full()
                {
                    full.conductor.on_ideas(event);
                }
            },
            move |line| say(&line),
        )?;
        let (drawing, aside) = (self.ui.clone(), self.ui.clone());
        let studio = StudioParts {
            designer: designer.clone(),
            ideas: Arc::new(ideas),
            work: Box::new(move |job, say, ask, cancel| runner.run(job, say, ask, cancel)),
            render: Box::new(move |svg| {
                let svg = svg.to_owned();
                drawing.call(move || page_picture::render(&svg)).unwrap_or(Err(Fail::Cancelled)).map(Into::into)
            }),
            fill_in: Box::new(|svg| {
                let filled = page_svg::fill(svg, page_picture::mascot(), page_picture::logo());
                filled.map(|(page, _)| page).map_err(|e| Fail::new(SORRY, e))
            }),
            step_aside: Box::new(move || {
                aside.call(|| SETTINGS.with_borrow(|open| open.iter().for_each(|open| open.window.minimize())));
            }),
            face_stays: StudioParts::FACE_STAYS,
            look_again: StudioParts::LOOK_AGAIN,
            canvas_patience: StudioParts::CANVAS_PATIENCE,
        };

        let claude = Arc::<Mutex<Option<ClaudeCodeStatus>>>::default();
        let connection = self.connection(&overlay, &claude, is_first_launch);
        let commands = self.board(&overlay);
        let settings = self.settings.clone();
        let conductor = Conductor::new(Parts {
            settings: self.settings.clone(),
            activation: activation.clone(),
            capture,
            reader,
            resolver: Arc::new(ControlResolver),
            brain: brain.clone(),
            images,
            overlay: overlay.clone(),
            voice: voice.clone(),
            editors,
            pictures,
            mockups: mockups.clone(),
            studio,
            commands: commands.clone(),
            skills: SkillLog::new(SkillLog::default_path()),
            brand: BrandMemory::new(BrandMemory::default_path()),
            active_window: Arc::new(active_window),
            active_handle: Arc::new(active_handle),
            active_title: Arc::new(active_title),
            cursor: Arc::new(win::cursor),
            save_picture: Box::new(move |png| {
                let folder = settings.current().screenshot_folder.unwrap_or_else(DesktopCapture::default_folder);
                start::save_picture(&folder, png)
            }),
            open_page: self.open_page.clone(),
            log: self.say.clone(),
            track: self.track.clone(),
            wake_patience: Parts::WAKE_PATIENCE,
            redraw_wait: Parts::REDRAW_WAIT,
        });
        let full = Full {
            conductor,
            connection,
            brain,
            mockups,
            designer,
            hands,
            voice,
            figma,
            power_point,
            blender,
            setup: AppSetup::new(),
            claude,
            mic: Mutex::default(),
            is_tutorial_started: AtomicBool::new(false),
            reset_asked: Mutex::default(),
            adding: Turn::default(),
        };
        Ok((overlay, commands, Kind::Full(Box::new(full))))
    }

    fn connection(
        &self,
        overlay: &Arc<FuseOverlay>,
        claude: &Arc<Mutex<Option<ClaudeCodeStatus>>>,
        is_first_launch: bool,
    ) -> Arc<ClaudeConnection> {
        let (say, claude, app) = (self.say.clone(), claude.clone(), self.app());
        let events: Sink<SetupEvent> = Arc::new(move |event| {
            // The sign-in page's address is a key to the user's account.
            if let SetupEvent::Output(line) = event {
                say(&format!("claude setup: {line}"));
            }
        });
        let outside = claude_connection::Outside {
            log: self.say.clone(),
            track: self.track.clone(),
            ready: Box::new(move |status| *claude.lock().unwrap() = Some(status.clone())),
            finished: Box::new(move || {
                if is_first_launch && let Some(app) = app() {
                    app.on_ui(|app| app.start_tutorial_once());
                }
            }),
        };
        ClaudeConnection::new(overlay.clone(), Arc::new(ClaudeCodeSetup::new(BrainOptions::default(), events)), outside)
    }

    fn voice(&self, overlay: &Arc<FuseOverlay>, install: Option<&std::path::Path>) -> Arc<LocalVoice> {
        let program = win::program_folder();
        let chosen = std::env::var_os(voice_models::FOLDER_VARIABLE).filter(|folder| !folder.is_empty()).map(PathBuf::from);
        let is_chosen = chosen.is_some();
        let mut models = voice_models::folder(chosen, &program, install);
        if !is_chosen {
            models = voice_models::move_old(&program, models, &|line| (self.say)(line));
        }
        let (events, failed) = (self.app(), self.app());
        let (ui, overlay, is_said) = (self.ui.clone(), overlay.clone(), AtomicBool::new(false));
        let on = |act: fn(&Full, VoiceEvent)| {
            move |event| {
                if let Some(app) = events()
                    && let Some(full) = app.full()
                {
                    act(full, event);
                }
            }
        };
        let listeners = Listeners {
            events: Arc::new(on(|full, event| full.conductor.on_voice(event))),
            failed: Arc::new(move |e| {
                if let Some(app) = failed()
                    && let Some(full) = app.full()
                {
                    full.conductor.on_voice_failed(e);
                }
            }),
            download: Arc::new(move |now: VoiceDownload| {
                let percent = (now.bytes_done * 100).checked_div(now.total_bytes).unwrap_or(0);
                if now.has_stopped || percent >= 100 {
                    return describe(&ui, HOW_TO_CALL.into());
                }
                describe(&ui, format!("Fuse · downloading voice {percent}%"));
                if !is_said.swap(true, Ordering::Relaxed) {
                    let size = now.total_bytes / 1_000_000;
                    overlay.begin_reply();
                    overlay.append_reply(&format!(
                        "Downloading voice, about {size} MB. You can keep typing. Point at the Fuse icon by the clock to see the progress."
                    ));
                }
            }),
        };
        Arc::new(LocalVoice::new(models, program, listeners))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_pages_are_handed_to_windows() {
        for other in [r"C:\Windows\System32\calc.exe", "file:///C:/a.html", "ms-settings:", "", "httpx://a", "é"] {
            assert!(matches!(open_page(other), Err(Fail::Because { detail, .. }) if detail == "it is not a web address"), "{other}");
        }
    }
}
