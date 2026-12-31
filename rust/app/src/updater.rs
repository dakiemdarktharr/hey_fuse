//! Keeps Fuse up to date.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::Duration;

use fuse_contracts::{Cancel, Fail, Outcome};
use velopack::sources::{FileSource, GithubSource, UpdateSource};
use velopack::{UpdateCheck, UpdateInfo, UpdateManager};

use crate::edition;
use crate::jobs::Job;
use crate::log::Say;
use crate::win;

/// Where new versions come from, so tests can stand in for Velopack and the network. The errors are for the log.
pub trait UpdateFeed: Send + Sync {
    /// False when Fuse runs from a build folder instead of an installation: there is nothing to update.
    fn is_installed(&self) -> bool;
    /// A version downloaded earlier and not yet applied.
    fn downloaded(&self) -> Option<String>;
    /// The newest version if it is newer than this one.
    fn check(&self) -> Result<Option<String>, String>;
    /// Downloads the version the last check found.
    fn download(&self) -> Result<(), String>;
    /// Starts the updater, which waits for Fuse to exit, installs the downloaded version and, if asked, opens it.
    fn apply_after_exit(&self, restart: bool) -> Result<(), String>;
}

type Wait = Box<dyn Fn(Duration, &Cancel) -> Outcome<()> + Send + Sync>;

/// What the updater needs from the rest of Fuse.
pub struct Outside {
    /// Nothing new starts while the user is waiting for an answer or a change.
    pub current_job: Box<dyn Fn() -> Job + Send + Sync>,
    pub log: Say,
    pub warn: Say,
    /// Told once for each version that becomes ready, on a background thread.
    pub ready: Say,
    /// For what goes wrong while quitting, when nothing can be shown any more.
    pub tell_next_start: Say,
    pub exit: Box<dyn Fn() + Send + Sync>,
    /// Waits until the next check.
    pub wait: Wait,
}

/// Checks at start and every few hours, downloads quietly, and installs when the user chooses the tray item or quits. Never while a
/// job runs. A check that fails is only logged, because being offline is normal.
pub struct Updater {
    feed: Arc<dyn UpdateFeed>,
    outside: Outside,
    stop: Cancel,
    said: Mutex<HashSet<String>>,
    ready: Mutex<Option<String>>,
    /// Held by the one check that runs: Velopack refuses a second download while one runs, which would read as a broken connection.
    checking: Mutex<()>,
    is_applying: AtomicBool,
}

impl Updater {
    pub const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

    pub fn new(feed: Arc<dyn UpdateFeed>, outside: Outside) -> Arc<Self> {
        Arc::new(Self {
            feed,
            outside,
            stop: Cancel::new(),
            said: Mutex::default(),
            ready: Mutex::default(),
            checking: Mutex::default(),
            is_applying: AtomicBool::new(false),
        })
    }

    /// The downloaded version waiting to be installed.
    pub fn ready_version(&self) -> Option<String> {
        self.ready.lock().unwrap().clone()
    }

    /// The tray item that installs it.
    pub fn menu_item(&self) -> Option<String> {
        self.ready_version().map(|version| format!("Update to {version}"))
    }

    pub fn start(self: &Arc<Self>) -> Job {
        let me = self.clone();
        // It ends only with Fuse, by being called off.
        Job::start(move || {
            let _ = me.run();
        })
    }

    fn run(&self) -> Outcome<()> {
        if !self.feed.is_installed() {
            (self.outside.log)("Updates: Fuse is not installed, so it does not update itself.");
            return Ok(());
        }
        if let Some(downloaded) = self.feed.downloaded() {
            self.mark_ready(downloaded);
        }
        loop {
            self.check_once(&self.stop)?;
            (self.outside.wait)(Self::INTERVAL, &self.stop)?;
        }
    }

    /// False when the check or the download failed, so it is not known to be the newest version or not ready.
    pub fn check_once(&self, cancel: &Cancel) -> Outcome<bool> {
        let _alone = self.checking.lock().unwrap_or_else(PoisonError::into_inner);
        cancel.check()?;
        self.wait_until_idle(cancel)?;
        let log = &self.outside.log;
        let version = match self.feed.check() {
            Ok(version) => version,
            Err(e) => {
                log(&format!("Updates: the check failed, trying again in {} hours. {e}", Self::INTERVAL.as_secs() / 3600));
                return Ok(false);
            }
        };
        let Some(version) = version.filter(|version| self.ready_version().as_ref() != Some(version)) else { return Ok(true) };
        cancel.check()?;
        log(&format!("Updates: downloading {version}."));
        if let Err(e) = self.feed.download() {
            log(&format!("Updates: downloading {version} failed. {e}"));
            if self.is_news(format!("download {version}")) {
                (self.outside.warn)(&format!(
                    "Fuse could not download update {version}. It will try again later; if this keeps happening, check the internet \
                     connection and free disk space."
                ));
            }
            return Ok(false);
        }
        self.mark_ready(version);
        Ok(true)
    }

    /// A check the user asked for, which ends for them as soon as they stop it. Velopack cannot be stopped halfway, so a download that has
    /// begun goes on quietly, as one of its own accord would.
    pub fn check_now(self: &Arc<Self>, cancel: &Cancel) -> Outcome<bool> {
        let (send, answer) = mpsc::channel();
        let stopped = send.clone();
        let _guard = cancel.on_cancel(move || {
            let _ = stopped.send(Err(Fail::Cancelled));
        });
        let (me, until) = (self.clone(), cancel.clone());
        thread::spawn(move || send.send(me.check_once(&until)));
        answer.recv().unwrap_or(Err(Fail::Cancelled))
    }

    /// The tray item: installs and reopens Fuse once the current job is done, which it waits for.
    pub fn restart_into_update(&self) {
        if self.ready_version().is_some() && self.wait_until_idle(&self.stop).is_ok() && self.apply(true) {
            (self.outside.exit)();
        }
    }

    /// Called as Fuse quits: the update is installed after it has closed.
    pub fn apply_on_exit(&self) {
        if self.ready_version().is_some() {
            self.apply(false);
        }
    }

    /// Stops checking.
    pub fn close(&self) {
        self.stop.cancel();
    }

    fn apply(&self, restart: bool) -> bool {
        if self.is_applying.swap(true, Ordering::SeqCst) {
            return false;
        }
        let version = self.ready_version().unwrap_or_default();
        let Err(e) = self.feed.apply_after_exit(restart) else {
            (self.outside.log)(&format!("Updates: {version} will be installed when Fuse closes."));
            return true;
        };
        self.is_applying.store(false, Ordering::SeqCst);
        (self.outside.log)(&format!("Updates: installing {version} failed. {e}"));
        let message = format!("Fuse could not install update {version}. Quit Fuse and open it again to retry.");
        // Each click deserves an answer.
        let tell = if restart { &self.outside.warn } else { &self.outside.tell_next_start };
        tell(&message);
        false
    }

    fn mark_ready(&self, version: String) {
        *self.ready.lock().unwrap() = Some(version.clone());
        (self.outside.log)(&format!("Updates: {version} is ready."));
        if self.is_news(format!("ready {version}")) {
            (self.outside.ready)(&version);
        }
    }

    fn is_news(&self, what: String) -> bool {
        self.said.lock().unwrap().insert(what)
    }

    fn wait_until_idle(&self, cancel: &Cancel) -> Outcome<()> {
        loop {
            let job = (self.outside.current_job)();
            if job.is_done() {
                return Ok(());
            }
            job.wait(cancel)?;
        }
    }
}

const REPOSITORY: &str = "https://github.com/dakiemdarktharr/hey_fuse";
pub const FEED_VARIABLE: &str = "FUSE_UPDATE_FEED";

/// Velopack, reading from GitHub Releases, or from a folder named in FUSE_UPDATE_FEED.
pub struct VelopackFeed {
    /// None when Fuse is not installed.
    manager: Option<UpdateManager>,
    has_source: bool,
    found: Mutex<Option<UpdateInfo>>,
}

impl VelopackFeed {
    /// Updates come from GitHub, or from the folder in the variable when that is on this PC. Diagnose shows which.
    /// The full edition takes them only from a folder: on GitHub is the launch edition, which would take most of Fuse away.
    pub fn new() -> Self {
        let folder = std::env::var(FEED_VARIABLE).ok().filter(|folder| is_on_this_pc(folder));
        let has_source = folder.is_some() || reads_github(edition::IS_LAUNCH);
        let source: Box<dyn UpdateSource> = match folder {
            Some(folder) => Box::new(FileSource::new(folder)),
            None => Box::new(GithubSource::new(REPOSITORY, None, false)),
        };
        Self { manager: UpdateManager::new_boxed(source, None, None).ok(), has_source, found: Mutex::default() }
    }

    /// False when this Fuse is only ever updated by hand.
    pub fn has_source(&self) -> bool {
        self.has_source
    }

    fn manager(&self) -> Result<&UpdateManager, String> {
        self.manager.as_ref().ok_or_else(|| "Fuse is not installed.".into())
    }
}

/// What Velopack says of itself.
struct VelopackLog(Say);

impl log::Log for VelopackLog {
    fn enabled(&self, about: &log::Metadata) -> bool {
        about.level() <= log::Level::Info && about.target().starts_with("velopack")
    }
    fn log(&self, line: &log::Record) {
        if self.enabled(line.metadata()) {
            (self.0)(&format!("Velopack {}: {}", line.level(), line.args()));
        }
    }
    fn flush(&self) {}
}

pub fn log_to(say: Say) {
    // Fails only when it was set before.
    if log::set_boxed_logger(Box::new(VelopackLog(say))).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

/// The folder that holds this installation's versions, or None when not installed.
pub fn install_folder() -> Option<PathBuf> {
    use velopack::locator::{LocationContext, auto_locate_app_manifest};
    auto_locate_app_manifest(LocationContext::FromCurrentExe).ok().map(|place| place.get_root_dir())
}

fn reads_github(is_launch: bool) -> bool {
    is_launch
}

/// Whether updates may come from this folder: only a full path on a drive of this PC, so nobody on the network can hand Fuse a new version.
pub fn is_on_this_pc(folder: &str) -> bool {
    let mut start = folder.chars();
    let (letter, colon, slash) = (start.next(), start.next(), start.next());
    letter.is_some_and(|letter| letter.is_ascii_alphabetic() && !win::is_network_drive(letter))
        && colon == Some(':')
        && matches!(slash, Some('\\' | '/'))
}

/// Velopack waits for ever for a server that stops answering; Fuse does not.
fn within<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> Result<T, velopack::Error> + Send + 'static) -> Result<T, String> {
    let (send, answer) = mpsc::channel();
    thread::spawn(move || send.send(work()));
    match answer.recv_timeout(limit) {
        Ok(answer) => answer.map_err(|e| e.to_string()),
        Err(_) => Err(format!("There was no answer in {} seconds.", limit.as_secs())),
    }
}

impl UpdateFeed for VelopackFeed {
    fn is_installed(&self) -> bool {
        self.manager.is_some()
    }

    fn downloaded(&self) -> Option<String> {
        self.manager.as_ref()?.get_update_pending_restart().map(|update| update.Version)
    }

    fn check(&self) -> Result<Option<String>, String> {
        if !self.has_source {
            return Ok(None);
        }
        let manager = self.manager()?.clone();
        let found = match within(Duration::from_secs(100), move || manager.check_for_updates())? {
            UpdateCheck::UpdateAvailable(update) => Some(*update),
            UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty => None,
        };
        let version = found.as_ref().map(|update| update.TargetFullRelease.Version.clone());
        *self.found.lock().unwrap() = found;
        Ok(version)
    }

    fn download(&self) -> Result<(), String> {
        let update = self.found.lock().unwrap().clone().ok_or("There is no update to download.")?;
        let manager = self.manager()?.clone();
        within(Duration::from_secs(30 * 60), move || manager.download_updates(&update, None))
    }

    fn apply_after_exit(&self, restart: bool) -> Result<(), String> {
        let manager = self.manager()?;
        let update = manager.get_update_pending_restart().ok_or("The downloaded update is gone.")?;
        manager.wait_exit_then_apply_updates(update, true, restart, Vec::<String>::new()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::Later;
    use crate::testing::{held, until};

    struct FakeFeed(Mutex<Feed>);

    struct Feed {
        is_installed: bool,
        downloaded: Option<String>,
        newest: Option<String>,
        check_fails: Option<String>,
        download_fails: Option<String>,
        apply_fails: Option<String>,
        /// A download takes until this is done.
        downloading: Job,
        checks: u32,
        downloads: u32,
        applied: Vec<bool>,
    }

    impl UpdateFeed for FakeFeed {
        fn is_installed(&self) -> bool {
            self.0.lock().unwrap().is_installed
        }
        fn downloaded(&self) -> Option<String> {
            self.0.lock().unwrap().downloaded.clone()
        }
        fn check(&self) -> Result<Option<String>, String> {
            let mut feed = self.0.lock().unwrap();
            feed.checks += 1;
            feed.check_fails.clone().map_or(Ok(feed.newest.clone()), Err)
        }
        fn download(&self) -> Result<(), String> {
            let (fails, downloading) = {
                let mut feed = self.0.lock().unwrap();
                feed.downloads += 1;
                (feed.download_fails.clone(), feed.downloading.clone())
            };
            downloading.join();
            fails.map_or(Ok(()), Err)
        }
        fn apply_after_exit(&self, restart: bool) -> Result<(), String> {
            let mut feed = self.0.lock().unwrap();
            if let Some(e) = feed.apply_fails.clone() {
                return Err(e);
            }
            feed.applied.push(restart);
            Ok(())
        }
    }

    #[derive(Default)]
    struct Told {
        log: Mutex<Vec<String>>,
        warnings: Mutex<Vec<String>>,
        ready: Mutex<Vec<String>>,
        next_start: Mutex<Vec<String>>,
        waits: Mutex<Vec<Duration>>,
        exits: Mutex<u32>,
        job: Mutex<Job>,
    }

    struct Rig {
        feed: Arc<FakeFeed>,
        told: Arc<Told>,
        updater: Arc<Updater>,
        /// Each message lets one wait between two checks end.
        next: mpsc::Sender<()>,
    }

    impl Rig {
        fn new(newest: Option<&str>) -> Self {
            let feed = Arc::new(FakeFeed(Mutex::new(Feed {
                is_installed: true,
                downloaded: None,
                newest: newest.map(Into::into),
                check_fails: None,
                download_fails: None,
                apply_fails: None,
                downloading: Job::default(),
                checks: 0,
                downloads: 0,
                applied: vec![],
            })));
            let told = Arc::<Told>::default();
            let keep = |into: fn(&Told) -> &Mutex<Vec<String>>| -> Say {
                let told = told.clone();
                Arc::new(move |words| into(&told).lock().unwrap().push(words.into()))
            };
            let (next, gate) = mpsc::channel();
            let gate = Mutex::new(gate);
            let (jobs, exits, waits) = (told.clone(), told.clone(), told.clone());
            let outside = Outside {
                current_job: Box::new(move || jobs.job.lock().unwrap().clone()),
                log: keep(|told| &told.log),
                warn: keep(|told| &told.warnings),
                ready: keep(|told| &told.ready),
                tell_next_start: keep(|told| &told.next_start),
                exit: Box::new(move || *exits.exits.lock().unwrap() += 1),
                wait: Box::new(move |time, cancel| {
                    waits.waits.lock().unwrap().push(time);
                    while gate.lock().unwrap().try_recv().is_err() {
                        cancel.sleep(Duration::from_millis(2))?;
                    }
                    Ok(())
                }),
            };
            Self { updater: Updater::new(feed.clone(), outside), feed, told, next }
        }

        fn feed(&self) -> std::sync::MutexGuard<'_, Feed> {
            self.feed.0.lock().unwrap()
        }
        /// Checks and downloads.
        fn counts(&self) -> (u32, u32) {
            let feed = self.feed();
            (feed.checks, feed.downloads)
        }
        fn check(&self) -> bool {
            self.updater.check_once(&Cancel::new()).unwrap()
        }
        fn warnings(&self) -> Vec<String> {
            self.told.warnings.lock().unwrap().clone()
        }
        /// A job that runs until what is returned is dropped.
        fn work(&self) -> mpsc::Sender<()> {
            let (job, end) = held();
            *self.told.job.lock().unwrap() = job;
            end
        }
    }

    fn a_moment() {
        thread::sleep(Duration::from_millis(50));
    }

    #[test]
    fn updates_come_from_a_folder_only_when_it_is_on_this_pc() {
        for (folder, allowed) in [
            (r"C:\feed", true),
            (r"\\server\share\feed", false),
            ("//server/share/feed", false),
            (r"\\?\UNC\server\share", false),
            ("feed", false),
            ("C:feed", false),
            (r"\feed", false),
            ("", false),
        ] {
            assert_eq!(is_on_this_pc(folder), allowed, "{folder}");
        }
    }

    #[test]
    fn a_new_version_is_downloaded_quietly_and_offered_in_the_tray() {
        let rig = Rig::new(Some("1.2.3"));
        assert_eq!(rig.updater.menu_item(), None);
        assert!(rig.check());
        assert_eq!(rig.counts(), (1, 1));
        assert_eq!(*rig.told.ready.lock().unwrap(), ["1.2.3"]);
        assert_eq!(rig.updater.menu_item().unwrap(), "Update to 1.2.3");
        assert!(rig.warnings().is_empty());
    }

    #[test]
    fn nothing_new_means_nothing_to_show() {
        let rig = Rig::new(None);
        assert!(rig.check());
        assert_eq!(rig.counts(), (1, 0));
        assert_eq!(rig.updater.menu_item(), None);
    }

    #[test]
    fn a_check_waits_until_the_job_is_done() {
        let rig = Rig::new(Some("1.2.3"));
        let first = rig.work();
        let updater = rig.updater.clone();
        let checking = Job::start(move || assert!(updater.check_once(&Cancel::new()).unwrap()));
        a_moment();
        assert_eq!(rig.feed().checks, 0);
        // The next job starts as soon as this one ends: still wait.
        let second = rig.work();
        drop(first);
        a_moment();
        assert_eq!(rig.feed().checks, 0);
        drop(second);
        checking.join();
        assert_eq!(rig.feed().checks, 1);
    }

    #[test]
    fn offline_is_logged_and_shows_nothing() {
        let rig = Rig::new(None);
        rig.feed().check_fails = Some("No such host is known.".into());
        // So "update" never claims this is the newest version.
        assert!(!rig.check() && !rig.check());
        assert!(rig.warnings().is_empty());
        assert_eq!(rig.told.log.lock().unwrap().iter().filter(|line| line.contains("in 6 hours. No such host")).count(), 2);
        assert_eq!(rig.updater.menu_item(), None);
    }

    #[test]
    fn a_failed_download_says_so_once() {
        let rig = Rig::new(Some("1.2.3"));
        rig.feed().download_fails = Some("There is not enough space on the disk.".into());
        assert!(!rig.check() && !rig.check());
        assert_eq!(rig.feed().downloads, 2);
        assert!(rig.warnings().len() == 1 && rig.warnings()[0].contains("1.2.3"));
        assert_eq!(rig.updater.menu_item(), None);

        // A later version that fails is news again.
        rig.feed().newest = Some("1.2.4".into());
        rig.check();
        assert_eq!(rig.warnings().len(), 2);
        rig.feed().download_fails = None;
        rig.check();
        assert_eq!(rig.updater.menu_item().unwrap(), "Update to 1.2.4");
    }

    #[test]
    fn asking_for_an_update_while_it_is_being_downloaded_waits_for_that_download() {
        let rig = Rig::new(Some("1.2.3"));
        let (download, end) = held();
        rig.feed().downloading = download;
        let check = || {
            let updater = rig.updater.clone();
            Later::start(move || updater.check_once(&Cancel::new()))
        };
        let background = check();
        until(|| rig.feed().downloads == 1);
        let asked = check();
        a_moment();
        assert!(!asked.job().is_done());
        assert_eq!(rig.counts().1, 1);

        drop(end);
        assert_eq!(background.wait(&Cancel::new()), Ok(Ok(true)));
        assert_eq!(asked.wait(&Cancel::new()), Ok(Ok(true)));
        assert_eq!(rig.counts().1, 1);
        assert!(rig.warnings().is_empty());
    }

    #[test]
    fn stopping_a_check_ends_it_at_once_though_the_download_goes_on() {
        let rig = Rig::new(Some("1.2.3"));
        let (download, end) = held();
        rig.feed().downloading = download;
        let stop = Cancel::new();
        let (updater, stopping) = (rig.updater.clone(), stop.clone());
        let (send, ended) = mpsc::channel();
        thread::spawn(move || send.send(updater.check_now(&stopping)));
        until(|| rig.feed().downloads == 1);
        stop.cancel();
        assert_eq!(ended.recv_timeout(Duration::from_secs(10)).unwrap(), Err(Fail::Cancelled));
        assert_eq!(rig.updater.ready_version(), None);
        // One that is stopped while it waits for that download never begins.
        assert_eq!(rig.updater.check_now(&stop), Err(Fail::Cancelled));
        drop(end);
        until(|| rig.updater.ready_version().is_some());
        assert!(rig.updater.check_now(&Cancel::new()).unwrap());
        assert_eq!(rig.counts(), (2, 1));
    }

    #[test]
    fn a_ready_version_is_not_downloaded_or_announced_again() {
        let rig = Rig::new(Some("1.2.3"));
        rig.check();
        rig.check();
        assert_eq!(rig.feed().downloads, 1);
        rig.feed().newest = Some("1.2.4".into());
        rig.check();
        assert_eq!(*rig.told.ready.lock().unwrap(), ["1.2.3", "1.2.4"]);
    }

    #[test]
    fn it_checks_at_start_and_every_six_hours() {
        let rig = Rig::new(None);
        let running = rig.updater.start();
        until(|| rig.told.waits.lock().unwrap().len() == 1);
        assert_eq!(rig.feed().checks, 1);
        rig.next.send(()).unwrap();
        until(|| rig.told.waits.lock().unwrap().len() == 2);
        assert_eq!(rig.feed().checks, 2);
        assert_eq!(*rig.told.waits.lock().unwrap(), [Duration::from_secs(6 * 3600); 2]);
        rig.updater.close();
        running.join();
    }

    #[test]
    fn an_update_downloaded_before_is_offered_at_once() {
        let rig = Rig::new(None);
        rig.feed().downloaded = Some("1.2.3".into());
        let running = rig.updater.start();
        until(|| rig.feed().checks == 1);
        assert_eq!(rig.updater.menu_item().unwrap(), "Update to 1.2.3");
        assert_eq!(rig.feed().downloads, 0);
        rig.updater.close();
        running.join();
    }

    #[test]
    fn not_installed_means_no_checks() {
        let rig = Rig::new(None);
        rig.feed().is_installed = false;
        rig.updater.start().join();
        assert_eq!(rig.feed().checks, 0);
        assert!(rig.told.log.lock().unwrap()[0].contains("not installed"));
    }

    #[test]
    fn the_tray_item_restarts_into_the_update_after_the_job() {
        let rig = Rig::new(Some("1.2.3"));
        rig.check();
        let work = rig.work();
        let updater = rig.updater.clone();
        let restarting = Job::start(move || updater.restart_into_update());
        a_moment();
        assert!(rig.feed().applied.is_empty());
        assert_eq!(*rig.told.exits.lock().unwrap(), 0);
        drop(work);
        restarting.join();
        assert_eq!(rig.feed().applied, [true]);
        assert_eq!(*rig.told.exits.lock().unwrap(), 1);
        // Quitting next must not start a second updater.
        rig.updater.apply_on_exit();
        assert_eq!(rig.feed().applied.len(), 1);
    }

    #[test]
    fn a_failed_install_answers_every_click_and_keeps_fuse_running() {
        let rig = Rig::new(Some("1.2.3"));
        rig.feed().apply_fails = Some("Update.exe not found".into());
        rig.check();
        rig.updater.restart_into_update();
        rig.updater.restart_into_update();
        assert_eq!(*rig.told.exits.lock().unwrap(), 0);
        assert!(rig.warnings().len() == 2 && rig.warnings()[0].contains("1.2.3"));
    }

    #[test]
    fn an_install_that_fails_while_quitting_is_said_at_the_next_start() {
        let rig = Rig::new(Some("1.2.3"));
        rig.feed().apply_fails = Some("Update.exe not found".into());
        rig.check();
        rig.updater.apply_on_exit();
        assert!(rig.warnings().is_empty());
        let next = rig.told.next_start.lock().unwrap();
        assert!(next.len() == 1 && next[0].contains("1.2.3"));
    }

    #[test]
    fn quitting_installs_a_ready_update_without_reopening() {
        let rig = Rig::new(None);
        rig.updater.apply_on_exit();
        assert!(rig.feed().applied.is_empty());
        rig.feed().newest = Some("1.2.3".into());
        rig.check();
        rig.updater.apply_on_exit();
        assert_eq!(rig.feed().applied, [false]);
        assert_eq!(*rig.told.exits.lock().unwrap(), 0);
    }

    #[test]
    fn a_server_that_stops_answering_is_given_up() {
        let (_never, answer) = mpsc::channel::<()>();
        let stuck = move || {
            let _ = answer.recv();
            Ok(())
        };
        assert!(within(Duration::from_millis(10), stuck).unwrap_err().contains("no answer"));
    }

    #[test]
    fn a_build_is_the_full_edition_unless_told_otherwise_and_only_the_launch_one_updates_from_github() {
        assert_eq!(edition::IS_LAUNCH, cfg!(feature = "launch"));
        assert!(!reads_github(false) && reads_github(true));
    }
}
