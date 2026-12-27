use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::brand_memory::read_json;
use crate::log::{delete_file, replace_file};
use crate::win;

pub type Counts = BTreeMap<String, u32>;

/// How many reviews found each kind of flaw, kept on this PC only when the user turns it on. Holds principle names and numbers, never
/// pictures or text from the work.
pub struct SkillLog {
    path: PathBuf,
    using: Mutex<()>,
}

impl SkillLog {
    pub fn new(path: PathBuf) -> Self {
        Self { path, using: Mutex::default() }
    }

    pub fn default_path() -> PathBuf {
        win::data_folder().join("skills.json")
    }

    /// Counts so far. Empty when there is no log yet. A damaged file is reported, not silently reset.
    pub fn read(&self) -> io::Result<Counts> {
        let _using = self.using.lock().unwrap();
        read_json(&self.path, "skill log")
    }

    /// One review counts each principle once, however many flaws share it.
    pub fn record<'a>(&self, principles: impl IntoIterator<Item = &'a str>) -> io::Result<()> {
        let mut found: Vec<_> = principles.into_iter().filter(|p| !p.is_empty()).map(str::to_lowercase).collect();
        found.sort();
        found.dedup();
        if found.is_empty() {
            return Ok(());
        }
        let _using = self.using.lock().unwrap();
        let mut counts: Counts = read_json(&self.path, "skill log")?;
        for principle in found {
            let count = counts.entry(principle).or_default();
            *count = count.saturating_add(1);
        }
        replace_file(&self.path, &serde_json::to_vec(&counts)?)
    }

    pub fn delete(&self) -> io::Result<()> {
        let _using = self.using.lock().unwrap();
        delete_file(&self.path)
    }
}
