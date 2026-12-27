use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::win;

const MAX_BYTES: u64 = 1024 * 1024;

/// Something said to the log, or to whoever else takes a line of text.
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

/// A text log on this PC for finding problems. It starts over at 1 MB, keeping one older file.
pub struct Log {
    path: PathBuf,
    writing: Mutex<()>,
}

impl Log {
    pub const fn new(path: PathBuf) -> Self {
        Self { path, writing: Mutex::new(()) }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write(&self, message: &str) {
        // Also used while Fuse goes down, when another thread may have died holding it.
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = self.append(message) {
            // A full disk must not stop an answer.
            win::trace(&format!("Fuse could not write its log: {e}"));
        }
    }

    fn append(&self, message: &str) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        if fs::metadata(&self.path).is_ok_and(|file| file.len() > MAX_BYTES) {
            fs::rename(&self.path, with_suffix(&self.path, ".old"))?;
        }
        // One write, so a second Fuse that is just starting cannot break into the line.
        let line = format!("{} {message}\r\n", win::log_time());
        OpenOptions::new().create(true).append(true).open(&self.path)?.write_all(line.as_bytes())
    }
}

/// Replaces a file whole: whoever reads it sees the old or the new, never a half.
pub fn replace_file(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temp = with_suffix(path, ".tmp");
    fs::write(&temp, content)?;
    fs::rename(&temp, path)
}

/// Deletes a file; one that is not there is fine.
pub fn delete_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    #[test]
    fn it_starts_over_at_1_mb_and_keeps_one_older_file() {
        let folder = TempFolder::new();
        let log = Log::new(folder.join("deep").join("log.txt"));
        log.write("first");
        let line = fs::read_to_string(log.path()).unwrap();
        assert!(regex::Regex::new(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d first\r\n$").unwrap().is_match(&line), "{line}");
        fs::write(log.path(), vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        log.write("second");
        assert!(fs::read_to_string(log.path()).unwrap().ends_with(" second\r\n"));
        assert_eq!(fs::metadata(folder.join("deep").join("log.txt.old")).unwrap().len(), MAX_BYTES + 1);
    }
}
