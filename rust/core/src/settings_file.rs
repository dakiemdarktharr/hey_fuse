//! Settings in one JSON file, the same one the C# Fuse uses, replaced atomically so a crash or power cut never leaves half a file.
//! [`SettingsFile::current`] changes as soon as a save is asked for, so a change made right after another builds on it; saves are
//! written one at a time and the newest one always ends up in the file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use fuse_contracts::{Fail, FuseSettings, Outcome, SettingsStore, UiLanguage};

use crate::screen_capture::windows_message;
use crate::win;

mod json;
#[cfg(test)]
mod tests;

type Listener = Box<dyn Fn(&FuseSettings) + Send + Sync>;
type Writer = Box<dyn Fn(&FuseSettings) -> io::Result<()> + Send + Sync>;

/// Why a save was given up: what Windows said, kept in parts because several waiting saves may share it.
#[derive(Clone, Debug)]
struct WriteError {
    is_disk_full: bool,
    detail: String,
}

struct State {
    current: FuseSettings,
    saved: FuseSettings,
    /// Numbers of the newest save asked for, the newest one in the file, and the newest one given up on.
    wanted: u64,
    written: u64,
    failed: Option<(u64, WriteError)>,
}

pub struct SettingsFile {
    path: PathBuf,
    state: Mutex<State>,
    /// Held while writing and announcing, so both happen in the order of the saves.
    writing: Mutex<()>,
    listeners: Arc<Mutex<Vec<Arc<Listener>>>>,
    write: Writer,
    unreadable_file: Option<PathBuf>,
    read_problem: Option<Fail>,
    /// How long a save keeps trying before it reports failure, and how long it waits between tries.
    write_patience: Duration,
    write_pause: Duration,
}

impl SettingsFile {
    pub fn default_path() -> PathBuf {
        win::app_data_folder().join("Fuse").join("settings.json")
    }

    /// Reads the settings. Never fails: see [`Self::unreadable_file`] and [`Self::read_problem`], which the app must show.
    pub fn open(path: impl Into<PathBuf>) -> Self {
        Self::open_knowing(path, || true)
    }

    /// `starts_with_windows` tells whether Fuse starts with Windows now. Asked only when the settings that said so are lost.
    pub fn open_knowing(path: impl Into<PathBuf>, starts_with_windows: impl Fn() -> bool) -> Self {
        Self::open_patiently(path.into(), 10, Duration::from_millis(200), starts_with_windows)
    }

    /// `tries` is how often to try reading a file another program holds, such as OneDrive or antivirus.
    fn open_patiently(path: PathBuf, tries: u32, pause: Duration, starts_with_windows: impl Fn() -> bool) -> Self {
        let path = std::path::absolute(&path).unwrap_or(path);
        let mut attempt = 1;
        let read = loop {
            match load(&path, &starts_with_windows) {
                Err(_) if attempt < tries => thread::sleep(pause),
                read => break read,
            }
            attempt += 1;
        };
        let mut unreadable_file = None;
        let mut read_problem = None;
        let current = match read {
            Ok(Loaded::Settings(settings)) => *settings,
            Ok(Loaded::Damaged { kept_at }) => {
                unreadable_file = Some(kept_at);
                // What the user had turned off is lost with the file, so nothing is shared or remembered until they say so again.
                nothing_shared(starts_with_windows() || true)
            }
            Err(e) => {
                let message = format!(
                    "Fuse could not read its settings file {} ({}), so it is using default settings and will not save over that file. OneDrive or antivirus software may be holding it: wait a moment, then open Fuse again.",
                    path.display(),
                    windows_message(&e)
                );
                read_problem = Some(Fail::new(message, e.to_string()));
                // Used for now, but never written over the user's file. What the user chose is unknown, so nothing is shared or
                // remembered, and this is not a first launch: no practice.
                FuseSettings {
                    language: Some(UiLanguage::English),
                    keep_brand: false,
                    tutorial_done: true,
                    share_usage: false,
                    start_with_windows: starts_with_windows() || true,
                    ..FuseSettings::default()
                }
            }
        };
        let target = path.clone();
        Self {
            path,
            state: Mutex::new(State { saved: current.clone(), current, wanted: 0, written: 0, failed: None }),
            writing: Mutex::default(),
            listeners: Arc::default(),
            write: Box::new(move |settings| replace(&target, settings)),
            unreadable_file,
            read_problem,
            write_patience: Duration::from_secs(3),
            write_pause: Duration::from_millis(150),
        }
    }

    /// Set when the saved settings were damaged: defaults are in use and the old file was kept here. The app must tell the user.
    pub fn unreadable_file(&self) -> Option<&Path> {
        self.unreadable_file.as_deref()
    }

    /// Set when the settings file exists but could not be read, even after waiting: what failed and what to do, with the cause for
    /// the log. Defaults are in use, with sharing and remembering off, and saving is refused, so the user's own settings are never
    /// replaced. The app must show it, and must not act on these settings outside Fuse, such as turning starting with Windows on.
    pub fn read_problem(&self) -> Option<&Fail> {
        self.read_problem.as_ref()
    }

    /// Reads on from "Settings could not be saved:".
    fn not_saved(&self, cause: &WriteError) -> Fail {
        let message = if cause.is_disk_full {
            "the disk is full. Free some space, then make the change again.".into()
        } else {
            format!(
                "Windows did not let Fuse write to {}. Wait a moment, then make the change again. If it still fails, restart the computer.",
                self.path.display()
            )
        };
        Fail::new(message, &cause.detail)
    }

    fn announce(&self, settings: &FuseSettings) {
        let listeners = self.listeners.lock().unwrap().clone();
        for listener in listeners {
            listener(settings);
        }
    }
}

impl SettingsStore for SettingsFile {
    fn current(&self) -> FuseSettings {
        self.state.lock().unwrap().current.clone()
    }

    /// `on` hears settings once they are in the file, in the order they were saved. Not a save that a newer one replaced before it
    /// was written. It must not save itself: the save that called it is not over yet.
    fn on_change(&self, on: Box<dyn Fn(&FuseSettings) + Send + Sync>) -> Box<dyn Send + Sync> {
        let listener = Arc::new(on);
        self.listeners.lock().unwrap().push(listener.clone());
        Box::new(Subscription { listeners: Arc::downgrade(&self.listeners), listener })
    }

    /// Waits until the settings are in the file, trying for about 3 s. When that fails, [`Self::current`] goes back to what is in
    /// the file, unless a newer save was asked for meanwhile.
    fn save(&self, settings: FuseSettings) -> Outcome<()> {
        if let Some(problem) = &self.read_problem {
            return Err(problem.clone());
        }
        let mine = {
            let mut state = self.state.lock().unwrap();
            state.current = settings;
            state.wanted += 1;
            state.wanted
        };
        let _writing = self.writing.lock().unwrap();
        let since = Instant::now();
        loop {
            let (latest, number) = {
                let state = self.state.lock().unwrap();
                // A newer save already wrote this one's change along with its own, or failed with it.
                if state.written >= mine {
                    return Ok(());
                }
                if let Some((failed, why)) = &state.failed
                    && *failed >= mine
                {
                    return Err(self.not_saved(why));
                }
                (state.current.clone(), state.wanted)
            };
            match (self.write)(&latest) {
                Ok(()) => {
                    let mut state = self.state.lock().unwrap();
                    state.saved = latest.clone();
                    state.written = number;
                    drop(state);
                    self.announce(&latest);
                    return Ok(());
                }
                // Often over in a moment: Windows still starting its encryption service, or a virus scanner holding the file.
                Err(_) if since.elapsed() < self.write_patience => thread::sleep(self.write_pause),
                Err(e) => {
                    let why = WriteError { is_disk_full: e.kind() == io::ErrorKind::StorageFull, detail: e.to_string() };
                    let mut state = self.state.lock().unwrap();
                    if state.wanted == number {
                        state.current = state.saved.clone();
                    }
                    state.failed = Some((number, why.clone()));
                    return Err(self.not_saved(&why));
                }
            }
        }
    }
}

struct Subscription {
    listeners: Weak<Mutex<Vec<Arc<Listener>>>>,
    listener: Arc<Listener>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(listeners) = self.listeners.upgrade() {
            listeners.lock().unwrap().retain(|l| !Arc::ptr_eq(l, &self.listener));
        }
    }
}

enum Loaded {
    Settings(Box<FuseSettings>),
    Damaged { kept_at: PathBuf },
}

/// Only fails when Windows does not let the file be read, or a damaged one be moved.
fn load(path: &Path, starts_with_windows: impl Fn() -> bool) -> io::Result<Loaded> {
    let bytes = match fs::read(path) {
        // Only a file that is truly not there means a first launch: one that Windows keeps from us may hold the user's choices.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let was_damaged = has_damaged_one(path)?;
            return Ok(Loaded::Settings(Box::new(if was_damaged { nothing_shared(starts_with_windows() || true) } else { FuseSettings::default() })));
        }
        read => read?,
    };
    if let Ok(mut settings) = json::read(&bytes) {
        // From before Fuse spoke only English.
        settings.language = settings.language.map(|_| UiLanguage::English);
        return Ok(Loaded::Settings(Box::new(settings)));
    }
    let now = win::local_time();
    let mut kept_at = path.as_os_str().to_owned();
    kept_at
        .push(format!(".unreadable-{:04}{:02}{:02}-{:02}{:02}{:02}", now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond));
    fs::rename(path, &kept_at)?;
    Ok(Loaded::Damaged { kept_at: kept_at.into() })
}

fn nothing_shared(start_with_windows: bool) -> FuseSettings {
    FuseSettings { keep_brand: false, share_usage: false, start_with_windows, ..FuseSettings::default() }
}

/// Whether damaged settings were put aside here and none were saved since: what the user had chosen is still unknown then.
fn has_damaged_one(path: &Path) -> io::Result<bool> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else { return Ok(false) };
    let start = format!("{}.unreadable-", name.to_string_lossy());
    let files = match fs::read_dir(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        files => files?,
    };
    for file in files {
        if file?.file_name().to_string_lossy().starts_with(&start) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Writes the whole file beside the old one and then swaps them.
fn replace(path: &Path, settings: &FuseSettings) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    // Nobody may read or change it before it is whole.
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(&temporary)?;
    file.write_all(json::write(settings)?.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)
}
