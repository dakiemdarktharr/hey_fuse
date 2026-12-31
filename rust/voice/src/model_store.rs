use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use fuse_contracts::{Cancel, Fail, Outcome};

use crate::win::sha256::Sha256;
use crate::win::web::Web;

#[cfg(test)]
mod tests;

/// Progress of the whole model download, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceDownload {
    pub file: String,
    pub bytes_done: u64,
    pub total_bytes: u64,
    /// It ended before everything was here: turned off, or failed.
    pub has_stopped: bool,
}

pub struct ModelFile {
    /// Below the model folder, with forward slashes.
    pub path: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// Every file voice needs, pinned to one revision. Whisper: MIT. Supertonic 3 weights: OpenRAIL-M (the licence is downloaded with them).
pub fn shipped_models() -> Vec<ModelFile> {
    const WHISPER: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/";
    const SUPERTONIC: &str = "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/";
    let file = |folder: &str, root: &str, name: &str, size, sha256: &str| ModelFile {
        path: format!("{folder}/{name}"),
        url: format!("{root}{name}"),
        size,
        sha256: sha256.into(),
    };
    let whisper = |name, size, hash| file("whisper", WHISPER, name, size, hash);
    let tts = |name, size, hash| file("supertonic", SUPERTONIC, name, size, hash);
    vec![
        whisper("ggml-small.bin", 487601967, "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b"),
        whisper("ggml-tiny.bin", 77691713, "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21"),
        tts("LICENSE", 15007, "0d944a9110fed9a9602d60e0423a272903e7bd21ab060490774efc77c2275e9f"),
        tts("onnx/duration_predictor.onnx", 3700147, "c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db"),
        tts("onnx/text_encoder.onnx", 36416150, "c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff"),
        tts("onnx/tts.json", 8253, "42078d3aef1cd43ab43021f3c54f47d2d75ceb4e75f627f118890128b06a0d09"),
        tts("onnx/unicode_indexer.json", 277676, "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f"),
        tts("onnx/vector_estimator.onnx", 256534781, "883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c"),
        tts("onnx/vocoder.onnx", 101424195, "085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba"),
        tts("voice_styles/F1.json", 292046, "bbdec6ee00231c2c742ad05483df5334cab3b52fda3ba38e6a07059c4563dbc2"),
    ]
}

/// A connection that sends nothing for this long is given up on; what was downloaded is kept for the next try.
pub const SILENCE: Duration = Duration::from_secs(30);

type Progress<'a> = &'a dyn Fn(VoiceDownload);

/// Downloads missing model files and refuses any file whose SHA-256 is not the pinned one.
pub struct ModelStore {
    pub folder: PathBuf,
    pub files: Vec<ModelFile>,
    pub web: Arc<dyn Web>,
    pub silence: Duration,
}

/// What can stop a download: a failure with its own words, or one of the network's or the disk's.
enum Trouble {
    Fail(Fail),
    Io(io::Error),
}

impl From<Fail> for Trouble {
    fn from(fail: Fail) -> Self {
        Self::Fail(fail)
    }
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl ModelStore {
    pub fn path_of(&self, relative: &str) -> PathBuf {
        self.folder.join(relative)
    }

    /// Returns when every file is there and is the right one.
    pub fn ensure(&self, progress: Progress, cancel: &Cancel) -> Outcome<()> {
        let mut current = "";
        self.ensure_each(&mut current, progress, cancel).map_err(|trouble| match trouble {
            Trouble::Fail(fail) => fail,
            Trouble::Io(e) => Fail::new(
                format!("Could not download a voice model ({current}). Check the network and disk space, then turn voice on again."),
                e.to_string(),
            ),
        })
    }

    fn ensure_each<'a>(&'a self, current: &mut &'a str, progress: Progress, cancel: &Cancel) -> Result<(), Trouble> {
        let total = self.files.iter().map(|f| f.size).sum();
        let mut done = 0;
        let mut missing = vec![];
        for file in &self.files {
            *current = &file.path;
            if is_match(&self.path_of(&file.path), file, cancel)? {
                done += file.size;
            } else {
                missing.push(file);
            }
        }
        let tell = |file: &str, bytes_done, has_stopped| progress(VoiceDownload { file: file.into(), bytes_done, total_bytes: total, has_stopped });
        for file in missing {
            *current = &file.path;
            if let Err(why) = self.download(file, &|written| tell(&file.path, done + written, false), cancel) {
                tell(&file.path, done, true);
                return Err(why);
            }
            done += file.size;
        }
        Ok(())
    }

    fn download(&self, file: &ModelFile, written: &dyn Fn(u64), cancel: &Cancel) -> Result<(), Trouble> {
        let target = self.path_of(&file.path);
        let part = self.path_of(&format!("{}.part", file.path));
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)?;
        }
        // Finished, but never given its name, for example because a virus scanner was holding it.
        if is_match(&part, file, cancel)? {
            fs::rename(part, target)?;
            written(file.size);
            return Ok(());
        }

        // Cancelled when the network says nothing for too long.
        let quiet = cancel.child();
        let fetched = while_heard(self.silence, &quiet, |heard| self.fetch(file, &part, written, &quiet, heard));
        if quiet.is_cancelled() && fetched.is_err() {
            cancel.check()?;
            let message = format!(
                "The network stopped sending, so the voice model download ({}) was stopped. What was downloaded is kept; check the network \
                 and turn voice on again to continue.",
                file.path
            );
            return Err(Fail::new(message, format!("Nothing arrived for {:?}.", self.silence)).into());
        }
        fetched?;

        if !is_match(&part, file, cancel)? {
            fs::remove_file(&part)?;
            let message =
                format!("A voice model file is damaged or not the expected one ({}). Turn voice on again to download it again.", file.path);
            return Err(Fail::new(message, "Its size or SHA-256 is not the pinned one.").into());
        }
        fs::rename(part, target)?;
        Ok(())
    }

    /// Adds what is missing to the `.part` file. `heard` is called for every piece that arrives.
    fn fetch(&self, file: &ModelFile, part: &Path, report: &dyn Fn(u64), quiet: &Cancel, heard: &dyn Fn()) -> io::Result<()> {
        let have = fs::metadata(part).map(|m| m.len()).ok().filter(|have| *have > 0 && *have < file.size);
        let mut reply = self.web.get(&file.url, have, quiet)?;
        if !(200..300).contains(&reply.status) {
            return Err(io::Error::other(format!("The server answered with status {}.", reply.status)));
        }
        let continues = have.filter(|_| reply.status == 206);
        let mut sink = match continues {
            Some(_) => OpenOptions::new().append(true).open(part)?,
            None => File::create(part)?,
        };
        let mut written = continues.unwrap_or(0);
        let mut reported = written;
        let mut buffer = vec![0; 1 << 16];
        loop {
            let read = reply.body.read(&mut buffer)?;
            if read == 0 {
                return Ok(());
            }
            heard();
            sink.write_all(&buffer[..read])?;
            written += read as u64;
            if written - reported >= 1 << 20 || written == file.size {
                reported = written;
                report(written);
            }
        }
    }
}

fn is_match(path: &Path, file: &ModelFile, cancel: &Cancel) -> Result<bool, Trouble> {
    match fs::metadata(path) {
        Ok(found) if found.is_file() && found.len() == file.size => {}
        _ => return Ok(false),
    }
    let mut stream = File::open(path)?;
    let mut hash = Sha256::new()?;
    let mut buffer = vec![0; 1 << 20];
    loop {
        cancel.check()?;
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            return Ok(hash.finish()? == file.sha256);
        }
        hash.add(&buffer[..read])?;
    }
}

/// Runs `work` and cancels `quiet` when `work` has not called the function it is given for `silence`. The thread that watches sleeps
/// until the time is up and ends with the work.
fn while_heard<T>(silence: Duration, quiet: &Cancel, work: impl FnOnce(&dyn Fn()) -> T) -> T {
    /// Until when silence is fine; `None` once the work is done.
    struct Until(Mutex<Option<Instant>>, Condvar);
    /// Lets the watcher go, also when the work panics.
    struct Done<'a>(&'a Until);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            *self.0.0.lock().unwrap() = None;
            self.0.1.notify_all();
        }
    }

    let until = Until(Mutex::new(Some(Instant::now() + silence)), Condvar::new());
    thread::scope(|scope| {
        let _done = Done(&until);
        scope.spawn(|| {
            let mut deadline = until.0.lock().unwrap();
            while let Some(at) = *deadline {
                let left = at.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    drop(deadline);
                    quiet.cancel();
                    return;
                }
                deadline = until.1.wait_timeout(deadline, left).unwrap().0;
            }
        });
        work(&|| *until.0.lock().unwrap() = Some(Instant::now() + silence))
    })
}
