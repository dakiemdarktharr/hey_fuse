//! Every setting in [`FuseSettings`], saved as soon as it is changed.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use fuse_contracts::*;
use fuse_ui::*;

use crate::away::away;
use crate::drawing::ink;
use crate::panels::controls::{Look, PaperButton, PaperCheck, set_plain, spec, tip};
use crate::panels::words;
use crate::stage::Stage;
use crate::windows::dialogs::{Pick, pick};
use crate::windows::title_bar;

/// Deletes the skill log from this PC. Its error is shown.
pub type DeleteLog = Arc<dyn Fn() -> Outcome<()> + Send + Sync>;
type Change = Box<dyn FnOnce(&mut FuseSettings)>;

/// It works for as long as this is held, and its window is open until it is closed.
pub struct SettingsWindow {
    page: Rc<Page>,
    pub window: Rc<Ordinary>,
}

impl SettingsWindow {
    /// `delete_skill_log`: None hides the button. `adjust_only` leaves out what Adjust page never uses.
    pub fn open(
        stage: &dyn Stage,
        settings: Arc<dyn SettingsStore>,
        delete_skill_log: Option<DeleteLog>,
        adjust_only: bool,
    ) -> Outcome<Self> {
        let page = Page::new(settings, delete_skill_log, adjust_only);
        let window = title_bar::dressed(stage, words::get("Settings"), page.el.clone())?;
        let _ = page.window.set(Rc::downgrade(&window));
        Ok(Self { page, window })
    }
    #[cfg(test)]
    pub fn off_screen(settings: Arc<dyn SettingsStore>, delete_skill_log: Option<DeleteLog>, adjust_only: bool) -> Self {
        let page = Page::new(settings, delete_skill_log, adjust_only);
        let window = title_bar::dressed_off_screen(words::get("Settings"), page.el.clone(), 1.0);
        Self { page, window }
    }
    /// Nothing the user changed is still on its way to the disk.
    pub fn is_saved(&self) -> bool {
        !self.page.is_saving.get()
    }
}

struct Page {
    me: Weak<Self>,
    el: El,
    settings: Arc<dyn SettingsStore>,
    window: OnceCell<Weak<Ordinary>>,
    error: El,
    delete_log: Option<DeleteLog>,
    adjust_only: bool,
    is_log_deleted: Cell<bool>,
    /// Asked for while an earlier one is being saved, each with whether the page is built anew after it.
    waiting: RefCell<VecDeque<(Change, bool)>>,
    is_saving: Cell<bool>,
    is_stale: Cell<bool>,
}

impl Page {
    fn new(settings: Arc<dyn SettingsStore>, delete_log: Option<DeleteLog>, adjust_only: bool) -> Rc<Self> {
        let error = text(spec("", Font { weight: 600, ..ink::body(13.0) }, true)).id("SettingsError").role(Role::Status);
        let error = error.max_width(320.0).across(Place::Start);
        error.show(false);
        let page = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            el: column(10.0, []),
            settings,
            window: OnceCell::new(),
            error,
            delete_log,
            adjust_only,
            is_log_deleted: Cell::default(),
            waiting: RefCell::default(),
            is_saving: Cell::default(),
            is_stale: Cell::default(),
        });
        page.build();
        page
    }

    fn act(&self, act: impl Fn(&Self) + 'static) -> impl Fn() + 'static {
        let me = self.me.clone();
        move || {
            if let Some(me) = me.upgrade() {
                act(&me);
            }
        }
    }

    fn build(&self) {
        let now = self.settings.current();
        let check = |key: &str, is_on: bool, set: fn(&mut FuseSettings, bool), rebuild: bool| {
            let me = self.me.clone();
            let changed = move |is_on| {
                if let Some(me) = me.upgrade() {
                    me.save(Box::new(move |s| set(s, is_on)), rebuild);
                }
            };
            Some(PaperCheck::new(words::get(key), is_on, changed).id(key).el)
        };
        let in_all = |_: &El| !self.adjust_only;
        let rows = [
            check("VoiceEnabled", now.voice_enabled, |s, on| s.voice_enabled = on, false).filter(in_all),
            check("MenuKeyEnabled", now.menu_key_enabled, |s, on| s.menu_key_enabled = on, false),
            Some(self.summon_keys(now.summon_key)),
            check("StartWithWindows", now.start_with_windows, |s, on| s.start_with_windows = on, false),
            check("SaveScreenshots", now.save_screenshots, |s, on| s.save_screenshots = on, true),
            now.save_screenshots.then(|| self.folder(&now)),
            check("SoundEnabled", now.sound_enabled, |s, on| s.sound_enabled = on, true),
            now.sound_enabled.then(|| self.loudness(now.sound_volume)),
            check("KeepBrand", now.keep_brand, |s, on| s.keep_brand = on, false).filter(in_all),
            check("KeepSkillLog", now.keep_skill_log, |s, on| s.keep_skill_log = on, false).filter(in_all),
            self.delete_log.as_ref().map(|_| self.log_row()).filter(in_all),
            check("ShareUsage", now.share_usage, |s, on| s.share_usage = on, false),
            Some(self.error.clone()),
        ];
        self.el.set_children(rows.into_iter().flatten());
    }

    fn folder(&self, now: &FuseSettings) -> El {
        let path = now.screenshot_folder.as_ref().map(|p| p.display().to_string());
        let said = path.as_deref().unwrap_or(words::get("NoFolder"));
        let shown = text(TextSpec { max_lines: Some(1), ..spec(said, ink::body(12.0), true) }).max_width(270.0).across(Place::Start);
        let shown = match path {
            Some(path) => shown.tip(move || tip(&path)),
            None => shown,
        };
        // After the click: the dialog has a message loop of its own.
        let choose = self.act(|me| later(me.act(Self::choose_folder)));
        let choose = PaperButton::new(Look::Quiet, words::get("ChooseFolder"), choose).id("ChooseFolder");
        column(2.0, [shown, choose.el]).margin(edges(34.0, -6.0, 0.0, 0.0))
    }

    /// One key held alone instead of Ctrl+Win+Alt. Picking one is saved at once, like the rest.
    fn summon_keys(&self, now: SummonKey) -> El {
        use SummonKey::*;
        let label = text(spec(words::get("SummonKey"), ink::body(12.0), true)).max_width(330.0).margin(edges(0.0, 0.0, 0.0, 2.0));
        let keys = [None, CapsLock, RightCtrl, RightAlt, ScrollLock, Pause].map(|key| {
            let pick = self.act(move |me| me.save(Box::new(move |s| s.summon_key = key), true));
            let button = PaperButton::new(Look::Tab, words::get(&format!("SummonKey_{key:?}")), pick);
            button.set_selected(key == now);
            button.id(&format!("SummonKey{key:?}")).margin(-10.0, 0.0, 12.0, 2.0).el
        });
        // Under "call Fuse with the Menu key", lined up with its words: another way to call Fuse.
        column(0.0, [label, wrap(Size::default(), keys).max_width(340.0)]).margin(edges(34.0, -4.0, 0.0, 0.0)).across(Place::Start)
    }

    /// Three loudnesses rather than a slider. The nearest one to what is saved is chosen.
    fn loudness(&self, now: f64) -> El {
        let levels = [("SoundQuiet", 0.4), ("SoundNormal", 0.8), ("SoundLoud", 1.0)];
        let far = |level: &(&str, f64)| (level.1 - now).abs();
        let nearest = levels.iter().min_by(|a, b| far(a).total_cmp(&far(b))).map(|l| l.0);
        let buttons = levels.map(|(key, volume)| {
            let pick = self.act(move |me| me.save(Box::new(move |s| s.sound_volume = volume), true));
            let button = PaperButton::new(Look::Tab, words::get(key), pick);
            button.set_selected(Some(key) == nearest);
            button.id(key).margin(-10.0, 0.0, 12.0, 0.0).el
        });
        wrap(Size::default(), buttons).margin(edges(34.0, -6.0, 0.0, 0.0)).across(Place::Start)
    }

    fn log_row(&self) -> El {
        let action = if self.is_log_deleted.get() {
            text(spec(words::get("SkillLogDeleted"), Font { weight: 600, ..ink::body(12.0) }, false))
        } else {
            PaperButton::new(Look::Quiet, words::get("DeleteSkillLog"), self.act(Self::delete_log)).id("DeleteSkillLog").el
        };
        padded(Edges::default(), action).margin(edges(34.0, -6.0, 0.0, 0.0)).across(Place::Start)
    }

    fn delete_log(&self) {
        let (Some(delete), me) = (self.delete_log.clone(), self.me.clone()) else { return };
        away(
            move || delete(),
            move |deleted| {
                let Some(me) = me.upgrade() else { return };
                match deleted {
                    Ok(()) => {
                        me.is_log_deleted.set(true);
                        me.error.show(false);
                    }
                    Err(why) => me.fail("SkillLogNotDeleted", &why),
                }
                me.build();
            },
        );
    }

    fn choose_folder(&self) {
        let owner = self.window.get().and_then(Weak::upgrade).and_then(|w| w.hwnd());
        let start = self.settings.current().screenshot_folder;
        match pick(owner, Some(words::get("ChooseFolder")), Pick::Folder { start: start.as_deref() }) {
            Ok(Some(folder)) => self.save(Box::new(move |s| s.screenshot_folder = Some(folder)), true),
            Ok(None) => {}
            Err(e) => self.fail("SettingsNotSaved", &Fail::new(e.message(), e.to_string())),
        }
    }

    fn fail(&self, said: &str, why: &Fail) {
        let why = match why {
            Fail::Because { message, .. } => message.clone(),
            Fail::Cancelled => why.to_string(),
        };
        set_plain(&self.error, &words::fill(said, &[&why]));
        self.error.show(true);
    }

    /// One change at a time, each made to what the one before it left, so a quick second change never writes back the first.
    fn save(&self, change: Change, rebuild: bool) {
        self.waiting.borrow_mut().push_back((change, rebuild));
        if !self.is_saving.get() {
            // What went wrong stays to be read until the user changes something again, not until the change behind it is saved.
            self.error.show(false);
            self.save_next();
        }
    }
    fn save_next(&self) {
        let next = self.waiting.borrow_mut().pop_front();
        self.is_saving.set(next.is_some());
        let Some((change, rebuild)) = next else {
            // Built anew while another change waits, its control would show the old value.
            if self.is_stale.take() {
                self.build();
            }
            return;
        };
        let mut wanted = self.settings.current();
        change(&mut wanted);
        let (settings, me) = (self.settings.clone(), self.me.clone());
        // The page is kept until the last change is saved, even if its window is closed meanwhile.
        let held = me.upgrade();
        away(
            move || settings.save(wanted),
            move |saved| {
                let Some(me) = held else { return };
                if let Err(why) = &saved {
                    me.fail("SettingsNotSaved", why);
                }
                // After a failure the controls go back to what is really stored.
                if saved.is_err() || rebuild {
                    me.is_stale.set(true);
                }
                me.save_next();
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use super::*;
    use crate::panels::controls::said;

    /// Writes when told to, if it has to be told, and only then is a change in `current`, as a file on a slow disk.
    #[derive(Default)]
    struct Store {
        now: Mutex<FuseSettings>,
        failure: Mutex<Option<&'static str>>,
        gate: Option<Mutex<Receiver<Outcome<()>>>>,
    }

    impl SettingsStore for Store {
        fn current(&self) -> FuseSettings {
            self.now.lock().unwrap().clone()
        }
        fn on_change(&self, _: Box<dyn Fn(&FuseSettings) + Send + Sync>) -> Box<dyn Send + Sync> {
            Box::new(())
        }
        fn save(&self, settings: FuseSettings) -> Outcome<()> {
            if let Some(gate) = &self.gate {
                gate.lock().unwrap().recv().unwrap()?;
            }
            if let Some(why) = *self.failure.lock().unwrap() {
                return Err(Fail::new(why, ""));
            }
            *self.now.lock().unwrap() = settings;
            Ok(())
        }
    }

    impl SettingsWindow {
        fn all(&self) -> Vec<El> {
            self.window.host().root().descendants().into_iter().filter(El::is_shown).collect()
        }
        fn ids(&self) -> Vec<String> {
            let has_id = |e: &El| PaperButton::of(e).is_some() || PaperCheck::of(e).is_some();
            self.all().iter().filter(|e| has_id(e)).map(|e| e.get_id().to_string()).collect()
        }
        fn texts(&self) -> Vec<String> {
            self.all().iter().filter_map(said).collect()
        }
        fn get(&self, id: &str) -> El {
            self.window.host().root().find(id).unwrap_or_else(|| panic!("no {id}"))
        }
        fn check(&self, id: &str) -> PaperCheck {
            PaperCheck::of(&self.get(id)).unwrap()
        }
        fn button(&self, id: &str) -> PaperButton {
            PaperButton::of(&self.get(id)).unwrap()
        }
        fn settle(&self) {
            until(|| self.is_saved());
        }
    }
    fn until(done: impl Fn() -> bool) {
        for _ in 0..2000 {
            advance(Duration::ZERO);
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("it never happened");
    }
    fn opened(now: FuseSettings) -> (Arc<Store>, SettingsWindow) {
        stop_the_clock();
        let store = Arc::new(Store { now: now.into(), ..Default::default() });
        (store.clone(), SettingsWindow::off_screen(store, None, false))
    }

    #[test]
    fn settings_save_each_change_and_say_when_they_cannot() {
        let (store, window) = opened(FuseSettings::default());
        let checks: Vec<_> = window.all().iter().filter_map(PaperCheck::of).collect();
        assert_eq!(checks.len(), 8);
        checks.iter().for_each(|c| c.set_on(!c.is_on()));
        window.settle();
        let turned = FuseSettings {
            voice_enabled: true,
            save_screenshots: true,
            menu_key_enabled: false,
            start_with_windows: false,
            keep_skill_log: true,
            keep_brand: false,
            share_usage: false,
            sound_enabled: false,
            ..Default::default()
        };
        assert_eq!(store.current(), turned);
        assert!(window.window.host().root().find("DeleteSkillLog").is_none());
        assert_eq!(window.button("ChooseFolder").text(), "Choose folder");

        *store.failure.lock().unwrap() = Some("ổ đĩa đầy");
        window.check("VoiceEnabled").set_on(false);
        window.settle();
        assert!(window.texts().iter().any(|t| t.contains("ổ đĩa đầy")));
        assert!(window.check("VoiceEnabled").is_on());
    }

    #[test]
    fn two_quick_changes_both_stay() {
        for first_fails in [false, true] {
            stop_the_clock();
            let (write, gate): (Sender<Outcome<()>>, _) = channel();
            let store = Arc::new(Store { gate: Some(gate.into()), ..Default::default() });
            let window = SettingsWindow::off_screen(store.clone(), None, false);
            // The second comes before the first is on the disk.
            window.check("ShareUsage").set_on(false);
            window.check("SoundEnabled").set_on(false);
            write.send(if first_fails { Err(Fail::new("ổ đĩa đầy", "")) } else { Ok(()) }).unwrap();
            write.send(Ok(())).unwrap();
            window.settle();
            let now = store.current();
            assert_eq!((now.sound_enabled, now.share_usage), (false, first_fails));
            // A failure is still said after the change behind it was saved.
            assert_eq!(window.texts().iter().any(|t| t.contains("ổ đĩa đầy")), first_fails);
            // What the boxes show is what is stored.
            assert_eq!((window.check("SoundEnabled").is_on(), window.check("ShareUsage").is_on()), (false, first_fails));
        }
    }

    #[test]
    fn a_change_made_just_before_the_window_is_closed_is_still_saved() {
        stop_the_clock();
        let (write, gate) = channel();
        let store = Arc::new(Store { gate: Some(gate.into()), ..Default::default() });
        let window = SettingsWindow::off_screen(store.clone(), None, false);
        window.check("ShareUsage").set_on(false);
        window.check("VoiceEnabled").set_on(true);
        drop(window);
        write.send(Ok(())).unwrap();
        write.send(Ok(())).unwrap();
        until(|| store.current().voice_enabled);
        assert!(!store.current().share_usage);
    }

    #[test]
    fn the_skill_log_can_be_deleted_and_the_window_says_when_it_cannot() {
        stop_the_clock();
        let store = Arc::new(Store { now: FuseSettings { keep_skill_log: true, ..Default::default() }.into(), ..Default::default() });
        let answers = Arc::new(Mutex::new(vec![Ok(()), Err(Fail::new("tệp đang mở", ""))]));
        let left = answers.clone();
        let window = SettingsWindow::off_screen(store.clone(), Some(Arc::new(move || left.lock().unwrap().pop().unwrap())), false);
        assert!(window.check("KeepSkillLog").is_on());
        assert_eq!(window.button("DeleteSkillLog").text(), "Delete");
        window.get("DeleteSkillLog").press();
        until(|| window.texts().iter().any(|t| t == "Could not delete it: tệp đang mở"));
        window.get("DeleteSkillLog").press();
        until(|| window.texts().iter().any(|t| t == "Deleted"));
        assert!(answers.lock().unwrap().is_empty());
        assert!(!window.texts().iter().any(|t| t.starts_with("Could not")));
        // Deleting the log does not change whether one is kept.
        assert!(store.current().keep_skill_log);
    }

    #[test]
    fn one_summon_key_is_picked_and_the_brand_is_kept() {
        let (store, window) = opened(FuseSettings::default());
        let keys = window.ids().iter().filter(|id| id.starts_with("SummonKey")).count();
        assert_eq!(keys, 6);
        assert!(window.button("SummonKeyNone").is_selected());
        window.get("SummonKeyRightAlt").press();
        window.settle();
        assert_eq!(store.current().summon_key, SummonKey::RightAlt);
        assert!(window.button("SummonKeyRightAlt").is_selected() && !window.button("SummonKeyNone").is_selected());
        // Usage stats: on by default, with a line saying what is never sent; one click turns them off.
        assert!(window.get("ShareUsage").get_name().contains("never your screen or questions"));
        window.check("ShareUsage").set_on(false);
        window.check("KeepBrand").set_on(false);
        window.settle();
        assert!(!store.current().share_usage && !store.current().keep_brand);
    }

    #[test]
    fn sound_can_be_turned_off_and_made_quieter() {
        let (store, window) = opened(FuseSettings::default());
        assert!(window.check("SoundEnabled").is_on() && window.button("SoundNormal").is_selected());
        window.get("SoundQuiet").press();
        window.settle();
        assert_eq!(store.current().sound_volume, 0.4);
        assert!(window.button("SoundQuiet").is_selected() && !window.button("SoundNormal").is_selected());
        // Off: the loudness goes away with it, and comes back as it was.
        window.check("SoundEnabled").set_on(false);
        window.settle();
        assert_eq!(window.ids().iter().filter(|id| id.starts_with("Sound")).count(), 1);
        window.check("SoundEnabled").set_on(true);
        window.settle();
        assert!(window.button("SoundQuiet").is_selected());
    }

    #[test]
    fn everything_in_the_window_has_an_id() {
        stop_the_clock();
        let store = Arc::new(Store { now: FuseSettings { save_screenshots: true, ..Default::default() }.into(), ..Default::default() });
        let window = SettingsWindow::off_screen(store, Some(Arc::new(|| Ok(()))), false);
        let ids = "Minimize Close VoiceEnabled MenuKeyEnabled SummonKeyNone SummonKeyCapsLock SummonKeyRightCtrl SummonKeyRightAlt \
                   SummonKeyScrollLock SummonKeyPause StartWithWindows SaveScreenshots ChooseFolder SoundEnabled SoundQuiet SoundNormal \
                   SoundLoud KeepBrand KeepSkillLog DeleteSkillLog ShareUsage";
        assert_eq!(window.ids(), ids.split_whitespace().collect::<Vec<_>>());
    }
}
