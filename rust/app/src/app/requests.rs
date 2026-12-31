//! What the user asks of the app itself: the commands, and Diagnose.

use fuse_editing::{SetupGuide, show_in_folder};
use fuse_overlay::copy_text;

use super::*;
use crate::brand_memory::BrandMemory;
use crate::commands::Command;
use crate::diagnostics;
use crate::health::{self, Health, Rest};
use crate::updater::{FEED_VARIABLE, is_on_this_pc};
use crate::win::access;

/// How soon the same command has to come again to be meant.
const ASKED_TWICE: Duration = Duration::from_secs(30);
const MIC_TEST: Duration = Duration::from_secs(2);

/// Words for a list of steps. A single one needs no number.
fn steps_of(guide: &SetupGuide, first: Option<&str>) -> String {
    let mut lines: Vec<String> = first.map(str::to_owned).into_iter().collect();
    match guide.steps.as_slice() {
        [only] => lines.push(only.clone()),
        steps => lines.extend(steps.iter().enumerate().map(|(i, step)| format!("{}. {step}", i + 1))),
    }
    lines.join("\n")
}

impl App {
    pub(super) fn add_commands(&self) {
        // Commands run on the UI thread. What may take a while goes on from there.
        let run = |act: fn(&Arc<Self>)| {
            let me = self.me.clone();
            move || {
                if let Some(app) = me.upgrade() {
                    act(&app);
                }
            }
        };
        let add = |id, label, words: &[&'static str], act| self.commands.add(Command::new(id, label, words, run(act)));
        let update: fn(&Arc<Self>) = |app| app.away(|app| app.update_now());
        let Some(full) = self.full() else {
            // Nothing is typed here; this is what the row in Diagnose runs.
            return add("update", "Update", &[], update);
        };
        add("settings", "Settings", &["cài đặt", "settings", "cai dat"], |app| app.show_settings());
        add("figma", "Connect Figma", &["nối figma", "nối với figma", "connect figma", "figma"], |app| {
            app.away(|app| app.connect_figma())
        });
        let figma = full.figma.clone();
        let copy_code = run(|app| app.copy(app.full().map(|full| full.figma.connection_code()).unwrap_or_default()));
        self.commands.add(
            Command::new("figmaCode", "Copy Figma code", &["mã figma", "figma code"], copy_code)
                .when(move || !figma.connection_code().is_empty()),
        );
        add("blender", "Connect Blender", &["nối blender", "nối với blender", "connect blender", "blender"], |app| {
            app.connect_blender()
        });
        add("update", "Update", &["cập nhật", "update"], update);
        let connect = ["kết nối claude", "nối claude", "cài claude", "đăng nhập claude", "connect claude", "claude"];
        add("connectClaude", "Connect Claude", &connect, |app| app.connect_claude());
        add("practice", "Practice", &["tập", "tập dùng", "luyện tập", "practice", "tutorial"], |app| {
            if let Some(full) = app.full() {
                full.is_tutorial_started.store(true, Ordering::Relaxed);
                full.conductor.start_tutorial();
            }
        });
        add("help", "How to call Fuse", &["trợ giúp", "hướng dẫn", "help"], |app| {
            app.overlay.show_welcome(start::problems(&start::claude_folders()));
        });
        add("deleteSkillLog", "Forget skill log", &["xóa nhật ký", "delete skill log"], |app| app.away(|app| app.delete_skill_log()));
        let brands = ["thương hiệu", "thương hiệu đã nhớ", "brand", "remembered brands"];
        add("showBrand", "Brands", &brands, |app| app.away(|app| app.show_brand()));
        let forget = ["xóa thương hiệu", "delete brand", "delete remembered brands"];
        add("deleteBrand", "Forget brands", &forget, |app| app.away(|app| app.delete_brand()));
        add("diagnose", "Diagnose", &["chẩn đoán", "diagnose", "debug", "/debug"], |app| app.show_diagnostics());
        let reset = ["đặt lại lần đầu", "reset first launch"];
        add("resetFirstLaunch", "Reset first launch", &reset, |app| app.away(|app| app.reset_first_launch()));
        add("quit", "Quit Fuse", &["thoát", "quit", "exit"], |_| fuse_ui::quit());
    }

    /// On the UI thread.
    fn copy(&self, text: &str) {
        if let Err(e) = copy_text(text) {
            self.fail(&Fail::new("Couldn't copy, because another program is using the clipboard. Try again.", e));
        }
    }

    fn connect_claude(&self) {
        if let Some(full) = self.full() {
            full.connection.open(false);
        }
    }

    fn update_now(&self) {
        if self.updater.ready_version().is_some() {
            return self.updater.restart_into_update();
        }
        if !self.has_source {
            let by_hand = "It is updated by hand, because the public version has fewer functions.";
            return self.reply(&format!("This is the full Fuse {VERSION}. {by_hand}"));
        }
        self.overlay.show_progress(Some("Checking for a new version…"), None);
        // The panel has a Stop.
        let stop = Cancel::new();
        *self.checking.lock().unwrap() = stop.clone();
        let checked = self.updater.check_once(&stop);
        self.overlay.show_progress(None, None);
        if stop.is_cancelled() {
            return;
        }
        if !matches!(checked, Ok(true)) {
            let again = if edition::IS_LAUNCH { "try" } else { "type \"update\"" };
            let why = "Couldn't check for or download an update. Check the internet connection and free disk space, then";
            return self.overlay.show_error(&format!("{why} {again} again."));
        }
        self.reply(&match self.updater.ready_version() {
            Some(ready) => {
                let how = if edition::IS_LAUNCH { "Right-click the Fuse icon by the clock" } else { "Type \"update\" again" };
                format!("Fuse {ready} is ready. {how} to install it.")
            }
            None => format!("Fuse {VERSION} is the newest version."),
        });
    }

    fn show_brand(&self) {
        match BrandMemory::new(BrandMemory::default_path()).read_all() {
            Ok(lines) if lines.is_empty() => self.reply("Fuse remembers no brand yet."),
            Ok(lines) => self.reply(&lines.iter().map(|line| format!("• {line}")).collect::<Vec<_>>().join("\n")),
            Err(e) => self.fail(&Fail::new("Couldn't read the remembered brands. Type \"delete brand\" to start again.", e.to_string())),
        }
    }

    fn delete_brand(&self) {
        match BrandMemory::new(BrandMemory::default_path()).delete() {
            Ok(()) => self.reply("The remembered brands are deleted."),
            Err(e) => self.fail(&Fail::new(format!("Couldn't delete the remembered brands: {e}"), "deleting the brands")),
        }
    }

    fn delete_skill_log(&self) {
        match SkillLog::new(SkillLog::default_path()).delete() {
            Ok(()) => self.reply("The skill log is deleted."),
            Err(e) => self.fail(&Fail::new(format!("Couldn't delete the skill log: {e}"), "deleting the skill log")),
        }
    }

    /// Asks once by saying what it does; the same command again soon does it.
    fn reset_first_launch(&self) {
        let Some(full) = self.full() else { return };
        let asked = full.reset_asked.lock().unwrap().take();
        if asked.is_none_or(|asked| asked.elapsed() > ASKED_TWICE) {
            *full.reset_asked.lock().unwrap() = Some(Instant::now());
            return self.reply(
                "Next time Fuse starts it asks for the language and shows how to call it again. Type \"reset first launch\" again to do it.",
            );
        }
        let mut settings = self.settings.current();
        settings.language = None;
        settings.tutorial_done = false;
        match self.settings.save(settings) {
            Ok(()) => self.reply("Reset done. Quit and open Fuse again."),
            Err(e) => self.fail(&e),
        }
    }

    // ---- Connecting apps

    fn connect_figma(&self) {
        let Some(full) = self.full() else { return };
        let shown = full.setup.write_figma_plugin().and_then(|guide| {
            self.reply(&steps_of(&guide, None));
            show_in_folder(&guide)
        });
        if let Err(e) = shown {
            self.fail(&e);
        }
    }

    /// The panel has a Stop, which stops the install and does not only hide it.
    fn connect_blender(&self) {
        let (Some(app), Some(full)) = (self.me.upgrade(), self.full()) else { return };
        full.adding.start(move |cancel| app.add_to_blender(cancel));
    }

    fn add_to_blender(&self, cancel: &Cancel) {
        let Some(full) = self.full() else { return };
        self.overlay.show_progress(Some("Adding the add-on to Blender…"), None);
        let installed = full.setup.install_blender_add_on(cancel);
        self.overlay.show_progress(None, None);
        match installed {
            Ok(guide) => self.reply(&steps_of(&guide, None)),
            Err(Fail::Cancelled) => (self.say)("Installing the Blender add-on was stopped."),
            // Then the user can add it by hand.
            Err(e) => {
                let (message, detail) = told(&e);
                (self.say)(&detail);
                match full.setup.write_blender_add_on() {
                    Ok(guide) => self.reply(&steps_of(&guide, Some(&message))),
                    Err(e) => self.fail(&e),
                }
            }
        }
    }

    // ---- Diagnose

    /// Not on the UI thread: it looks at every file of Fuse.
    fn rows(&self) -> Vec<DiagnosticRow> {
        let feed = std::env::var(FEED_VARIABLE).ok().filter(|folder| !folder.is_empty());
        let keys = self.activation.health();
        health::rows(&Health {
            version: VERSION.into(),
            has_source: self.has_source,
            ready: self.updater.ready_version(),
            feed_is_here: feed.map(|folder| is_on_this_pc(&folder)),
            is_open_to_others: self.is_install_open(),
            are_keys_working: keys.hooks_installed && keys.problem.is_none(),
            screens: win::screens(),
            rest: self.full().map(|full| Rest {
                claude: full.claude.lock().unwrap().clone(),
                voice: full.voice.status(),
                mic: *full.mic.lock().unwrap(),
                is_power_point_open: full.power_point.is_running(),
                is_figma_connected: full.figma.is_connected(),
                is_blender_connected: full.blender.is_connected(),
            }),
        })
    }

    fn is_install_open(&self) -> bool {
        let Some(folder) = &self.install else { return false };
        access::is_open_to_others(folder).unwrap_or_else(|e| {
            (self.say)(&format!("Could not read who may change the install folder: {e}"));
            false
        })
    }

    pub(super) fn show_diagnostics(&self) {
        self.away(|app| {
            app.overlay.show_diagnostics(app.rows());
            // Claude Code takes a moment to say whether it is installed and signed in.
            let Some(full) = app.full() else { return };
            let status = full.brain.probe(&Cancel::new()).unwrap_or_else(|e| {
                let (message, detail) = told(&e);
                (app.say)(&format!("Claude Code check failed: {detail}"));
                ClaudeCodeStatus { found: false, version: None, signed_in: None, problem: Some(message) }
            });
            if let Some(problem) = &status.problem {
                (app.say)(&format!("Claude Code check: {problem}"));
            }
            *full.claude.lock().unwrap() = Some(status);
            app.overlay.update_diagnostics(app.rows());
        });
    }

    /// A row with a fix was clicked. On the UI thread.
    pub(super) fn on_diagnostic_action(&self, action: String) {
        match action.as_str() {
            "claudePage" => self.connect_claude(),
            "restartKeys" | "lockFolder" | "micTest" => self.away(move |app| {
                let fixed = app.fix(&action);
                // Also after a failure: a row that said "listening" must not stay so behind the error.
                app.overlay.update_diagnostics(app.rows());
                if let Err(e) = fixed {
                    app.fail(&e);
                }
            }),
            // A command shows its own panel.
            _ => {
                if !self.commands.run(&action) {
                    (self.say)(&format!("Diagnostics action {action} has no command."));
                }
            }
        }
    }

    fn fix(&self, action: &str) -> Outcome<()> {
        match action {
            "restartKeys" => {
                self.activation.restart_hooks()?;
                self.are_keys_failed.store(false, Ordering::Relaxed);
            }
            "lockFolder" => {
                if let Some(folder) = &self.install {
                    access::keep_to_user(folder).map_err(|e| match e.kind() {
                        std::io::ErrorKind::PermissionDenied => {
                            Fail::new("Windows won't let Fuse lock this folder. Ask this PC's administrator to do it.", e.to_string())
                        }
                        _ => Fail::new(e.to_string(), "locking the install folder"),
                    })?;
                }
            }
            _ => {
                let Some(full) = self.full() else { return Ok(()) };
                *full.mic.lock().unwrap() = None;
                self.overlay.show_diagnostics(health::while_listening(self.rows()));
                let level = full.voice.mic_level(MIC_TEST, None, &Cancel::new())?;
                *full.mic.lock().unwrap() = Some(level);
            }
        }
        Ok(())
    }

    pub(super) fn copy_report(&self) {
        self.away(|app| {
            let tail = diagnostics::tail(app.log.path()).unwrap_or_else(|e| vec![format!("The log could not be read: {e}")]);
            let code = app.full().map(|full| full.figma.connection_code().to_owned()).filter(|code| !code.is_empty());
            let report = diagnostics::report(VERSION, &app.rows(), &tail, code.as_slice());
            app.on_ui(move |app| app.copy(&report));
        });
    }

    pub(super) fn open_log(&self) {
        if !self.log.path().is_file() {
            return self.overlay.show_error("There is no log yet.");
        }
        if let Err(e) = win::open(&self.log.path().to_string_lossy()) {
            self.fail(&Fail::new("Fuse couldn't open the log. Try again.", e));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide(steps: &[&str]) -> SetupGuide {
        SetupGuide { file: PathBuf::new(), steps: steps.iter().map(|step| step.to_string()).collect() }
    }

    #[test]
    fn steps_are_numbered_unless_there_is_only_one() {
        assert_eq!(steps_of(&guide(&["Restart Blender."]), None), "Restart Blender.");
        assert_eq!(steps_of(&guide(&["Open it.", "Click Run."]), Some("Blender said no.")), "Blender said no.\n1. Open it.\n2. Click Run.");
    }
}
