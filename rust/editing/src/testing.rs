//! What several tests share.

use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::{env, fs, process};

use fuse_contracts::{AppEditor, Cancel, DesignApp, EditPlan, EditStep, Fail, Outcome};

/// A 1x1 PNG.
pub const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F,
    0x15, 0xC4, 0x89, 0, 0, 0, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0xF8, 0xCF, 0x50, 0x0F, 0, 0x03, 0x86, 0x01, 0x80,
    0x5A, 0x34, 0x7D, 0x6B, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

pub fn step(action: &str, arguments: &[(&str, &str)]) -> EditStep {
    EditStep {
        description: action.into(),
        action: action.into(),
        arguments: arguments.iter().map(|(name, value)| ((*name).into(), (*value).into())).collect(),
    }
}

pub fn plan(app: DesignApp, steps: &[EditStep]) -> EditPlan {
    EditPlan { summary: "s".into(), app, steps: steps.to_vec() }
}

/// Runs a plan and returns the steps reported as done.
pub fn apply(editor: &impl AppEditor, steps: &[EditStep]) -> Outcome<Vec<EditStep>> {
    let mut done = vec![];
    editor.apply(&plan(editor.app(), steps), &Cancel::new(), &mut |step| done.push(step.clone()))?;
    Ok(done)
}

/// Runs a plan, cancelled as soon as its first step is done, and returns how many steps were done.
pub fn apply_one_then_cancel(editor: &impl AppEditor, steps: &[EditStep]) -> usize {
    let stop = Cancel::new();
    let mut seen = 0;
    let end = editor.apply(&plan(editor.app(), steps), &stop, &mut |_| {
        seen += 1;
        stop.cancel();
    });
    assert_eq!(end, Err(Fail::Cancelled));
    seen
}

/// What the user is told about a failure.
#[track_caller]
pub fn message<T>(outcome: Outcome<T>) -> String {
    match outcome {
        Err(Fail::Because { message, .. }) => message,
        Err(Fail::Cancelled) => panic!("cancelled instead of failed"),
        Ok(_) => panic!("worked instead of failed"),
    }
}

/// The folder of the whole repository.
pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..")
}

/// This test program as Windows lists it, without ".exe".
pub fn own_process_name() -> String {
    env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().into_owned()
}

/// A port nobody listens on, other than Fuse's own: the user's Fuse may be running. Below the ones Windows hands out by itself, so
/// that it never becomes the port of another test in the meantime.
pub fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let first = process::id() % 10_000;
    loop {
        let port = 20_000 + (first + NEXT.fetch_add(1, Relaxed)) % 10_000;
        if TcpListener::bind((Ipv4Addr::LOCALHOST, port as u16)).is_ok() {
            return port as u16;
        }
    }
}

/// A folder of the test's own, deleted with everything in it when dropped.
pub struct TempFolder(PathBuf);

impl TempFolder {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = env::temp_dir().join(format!("fuse-editing-tests-{}-{}", process::id(), NEXT.fetch_add(1, Relaxed)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    pub fn folder(&self, name: &str) -> PathBuf {
        let path = self.file(name);
        fs::create_dir_all(&path).unwrap();
        path
    }
    pub fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.file(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // A browser or Blender lets go of its files late.
        for _ in 0..50 {
            if fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}
