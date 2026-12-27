//! What several tests need.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use crate::jobs::Job;

/// A folder of its own, deleted with everything in it.
pub struct TempFolder(PathBuf);

impl TempFolder {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("fuse-app-tests-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Waits for something another thread does.
#[track_caller]
pub fn until(is_done: impl Fn() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !is_done() {
        assert!(Instant::now() < limit, "it never happened");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A job that runs until what comes with it is dropped.
pub fn held() -> (Job, Sender<()>) {
    let (end, ended) = channel::<()>();
    let job = Job::start(move || {
        let _ = ended.recv();
    });
    (job, end)
}

/// What a stand-in saw and how it is to behave. Read and changed inside a closure, so no test ever holds the lock twice.
#[derive(Default)]
pub struct Shared<T>(Mutex<T>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Mutex::new(value))
    }
    pub fn with<R>(&self, look: impl FnOnce(&mut T) -> R) -> R {
        look(&mut self.0.lock().unwrap())
    }
}
