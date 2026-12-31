//! What Fuse remembers from one start to the next, in small files next to its log.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs, io};

use crate::log::{delete_file, replace_file};
use crate::win;

pub struct Starts {
    folder: PathBuf,
}

/// One line from Tia, and how long it stays when that is not as usual.
#[derive(Clone, Debug, PartialEq)]
pub struct Hello {
    pub text: String,
    pub stays: Option<Duration>,
}

/// Long enough to be read by someone who was not looking: in the launch edition it is the only guide there is.
const GUIDE_STAYS: Duration = Duration::from_secs(30);

impl Hello {
    /// There is no setup and no practice in the launch edition: one line on the island says what to do.
    pub fn first_launch() -> Self {
        Self { text: "Open a page, then click here.".into(), stays: Some(GUIDE_STAYS) }
    }

    fn after_update(version: &str, is_launch: bool) -> Self {
        if is_launch {
            Self { text: format!("Fuse {version} is Adjust page only. Open a page, then click here."), stays: Some(GUIDE_STAYS) }
        } else {
            let text = format!("Fuse is now {version}. Hold Ctrl+Win+Alt to call it; type in the box to see every command.");
            Self { text, stays: None }
        }
    }
}

impl Starts {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn failed_update(&self) -> PathBuf {
        self.folder.join("update-failed.txt")
    }

    /// An update that could not be installed while quitting is said at the next start.
    pub fn keep_failed_update(&self, message: &str) -> io::Result<()> {
        replace_file(&self.failed_update(), message.as_bytes())
    }

    pub fn take_failed_update(&self) -> io::Result<Option<String>> {
        let said = read(&self.failed_update())?;
        delete_file(&self.failed_update())?;
        Ok(said)
    }

    /// Once after each update, so the user knows Fuse is still there and what changed in how to call it.
    pub fn hello_after_update(&self, version: &str, is_tutorial_done: bool, is_launch: bool) -> io::Result<Option<Hello>> {
        let seen = self.note_version(version)?;
        // Versions from before they were kept: there is nothing to announce.
        let is_news = if seen.is_empty() { !is_tutorial_done } else { seen != version };
        Ok(is_news.then(|| Hello::after_update(version, is_launch)))
    }

    /// Remembers that this version ran. Answers with the one that ran before, empty when none is known.
    pub fn note_version(&self, version: &str) -> io::Result<String> {
        let path = self.folder.join("version.txt");
        let seen = read(&path)?.unwrap_or_default().trim().to_owned();
        if seen != version {
            replace_file(&path, version.as_bytes())?;
        }
        Ok(seen)
    }
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        read => read.map(|text| Some(String::from_utf8_lossy(&text).trim_start_matches('\u{FEFF}').to_owned())),
    }
}

/// Pasted pictures are only needed while their question or note is open, so none stay after Fuse closes.
pub fn forget_pasted_pictures() -> io::Result<()> {
    match fs::remove_dir_all(env::temp_dir().join("Fuse").join("pasted")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Where Claude Code may be: its own folder, then PATH.
pub fn claude_folders() -> Vec<PathBuf> {
    let own = env::home_dir().unwrap_or_default().join(".local").join("bin");
    let path = env::var_os("PATH").unwrap_or_default();
    std::iter::once(own).chain(env::split_paths(&path).filter(|folder| !folder.as_os_str().is_empty())).collect()
}

/// What would stop Fuse from answering.
pub fn problems(folders: &[PathBuf]) -> Vec<String> {
    if folders.iter().any(|folder| folder.join("claude.exe").is_file()) {
        return vec![];
    }
    vec!["Claude Code isn't installed, so Fuse can't answer yet. Install Claude Code, sign in, then reopen Fuse.".into()]
}

/// What starts with Windows: the installer's own Fuse.exe, which survives updates.
pub fn program_to_start(install: &Path) -> Option<PathBuf> {
    Some(install.join("Fuse.exe")).filter(|program| program.is_file())
}

/// Writes a picture the user kept and returns its path.
pub fn save_picture(folder: &Path, png: &[u8]) -> io::Result<PathBuf> {
    let folder = folder.join("Generated");
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("fuse-{}.png", win::file_time()));
    fs::write(&path, png)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    #[test]
    fn a_failed_update_is_said_once() {
        let folder = TempFolder::new();
        let starts = Starts::new(folder.join("deep"));
        assert_eq!(starts.take_failed_update().unwrap(), None);
        starts.keep_failed_update("It failed.").unwrap();
        assert_eq!(starts.take_failed_update().unwrap().as_deref(), Some("It failed."));
        assert_eq!(starts.take_failed_update().unwrap(), None);
    }

    #[test]
    fn hello_is_said_once_after_each_update() {
        let folder = TempFolder::new();
        let starts = Starts::new(folder.path().to_owned());
        let hello = |version, is_tutorial_done| starts.hello_after_update(version, is_tutorial_done, false).unwrap();
        // The first version that keeps them: someone who has used Fuse before hears nothing.
        assert_eq!(hello("1.0.0", true), None);
        assert!(hello("1.1.0", true).unwrap().text.starts_with("Fuse is now 1.1.0. Hold Ctrl+Win+Alt"));
        assert_eq!(hello("1.1.0", true), None);
        // As the C# version left it.
        fs::write(folder.join("version.txt"), "1.1.0\r\n").unwrap();
        assert_eq!(hello("1.1.0", true), None);
        let launch = starts.hello_after_update("1.2.0", false, true).unwrap().unwrap();
        assert_eq!(launch.text, "Fuse 1.2.0 is Adjust page only. Open a page, then click here.");
        assert_eq!(launch.stays, Some(GUIDE_STAYS));
    }

    #[test]
    fn the_second_start_is_not_taken_for_an_update() {
        let folder = TempFolder::new();
        let starts = Starts::new(folder.path().to_owned());
        // The first start only notes its version; the launch edition has no practice to finish.
        assert_eq!(starts.note_version("1.0.0").unwrap(), "");
        assert_eq!(starts.hello_after_update("1.0.0", false, true).unwrap(), None);
        assert!(starts.hello_after_update("1.1.0", false, true).unwrap().is_some());
    }

    #[test]
    fn someone_who_never_finished_the_practice_is_greeted_the_first_time() {
        let folder = TempFolder::new();
        assert!(Starts::new(folder.path().to_owned()).hello_after_update("1.0.0", false, false).unwrap().is_some());
    }

    #[test]
    fn a_missing_claude_code_is_a_problem_and_one_on_the_path_is_not() {
        let folder = TempFolder::new();
        let folders = [folder.join("empty"), folder.path().to_owned()];
        assert!(problems(&folders)[0].starts_with("Claude Code isn't installed"));
        fs::write(folder.join("claude.exe"), "").unwrap();
        assert!(problems(&folders).is_empty());
        assert!(claude_folders()[0].ends_with(r".local\bin"));
    }

    #[test]
    fn windows_starts_the_program_that_stays_after_an_update() {
        let folder = TempFolder::new();
        assert_eq!(program_to_start(folder.path()), None);
        fs::write(folder.join("Fuse.exe"), "").unwrap();
        assert_eq!(program_to_start(folder.path()), Some(folder.join("Fuse.exe")));
    }

    #[test]
    fn a_kept_picture_is_named_after_the_time() {
        let folder = TempFolder::new();
        let path = save_picture(folder.path(), b"png").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"png");
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("fuse-20") && name.len() == "fuse-20261227-090500.png".len(), "{name}");
    }
}
