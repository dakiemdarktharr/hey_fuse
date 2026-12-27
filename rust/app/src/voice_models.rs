//! Where the voice models live. An update replaces the whole program folder, so in an installed Fuse they sit next to it, on the same
//! drive, and go only when Fuse is uninstalled.

use std::path::{Path, PathBuf};
use std::{fs, io};

pub const FOLDER_VARIABLE: &str = "FUSE_VOICE_MODELS";

/// `chosen` is the FUSE_VOICE_MODELS value, which always wins; `program` the folder Fuse.exe runs from; `install` the installation that
/// holds it, or None when Fuse is not installed.
pub fn folder(chosen: Option<PathBuf>, program: &Path, install: Option<&Path>) -> PathBuf {
    chosen.unwrap_or_else(|| install.unwrap_or(program).join("models"))
}

/// Moves models downloaded by an earlier version into the program folder to `folder`, which takes no copying on the same drive. Returns
/// the folder to use: the old one if moving failed, so nothing is downloaded twice.
pub fn move_old(program: &Path, folder: PathBuf, log: &dyn Fn(&str)) -> PathBuf {
    let old = program.join("models");
    if old == folder || !has_files(&old) {
        return folder;
    }
    let (from, to) = (old.display(), folder.display());
    if has_files(&folder) {
        log(&format!("Voice models: both {from} and {to} hold models; using {to}."));
        return folder;
    }
    match take_place(&old, &folder) {
        Ok(()) => {
            log(&format!("Voice models: moved from {from} to {to}."));
            folder
        }
        Err(e) => {
            log(&format!(
                "Voice models: could not move them from {from} to {to}, so the old folder is used, and the next update will remove it. {e}"
            ));
            old
        }
    }
}

fn take_place(old: &Path, folder: &Path) -> io::Result<()> {
    if folder.exists() {
        fs::remove_dir(folder)?;
    }
    fs::rename(old, folder)
}

fn has_files(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut files| files.next().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;
    use std::cell::RefCell;
    use std::os::windows::fs::OpenOptionsExt;

    struct Desk {
        root: TempFolder,
        log: RefCell<Vec<String>>,
    }

    impl Desk {
        fn new() -> Self {
            Self { root: TempFolder::new(), log: RefCell::default() }
        }
        fn program(&self) -> PathBuf {
            self.root.join("current")
        }
        fn target(&self) -> PathBuf {
            self.root.join("models")
        }
        fn move_to(&self, folder: PathBuf) -> PathBuf {
            move_old(&self.program(), folder, &|line| self.log.borrow_mut().push(line.into()))
        }
    }

    #[test]
    fn installed_models_live_next_to_the_program_folder() {
        let (program, install) = (Path::new(r"C:\Fuse\current"), Path::new(r"C:\Fuse"));
        assert_eq!(folder(None, program, Some(install)), install.join("models"));
        assert_eq!(folder(None, program, None), program.join("models"));
        assert_eq!(folder(Some(r"E:\voice".into()), program, Some(install)), Path::new(r"E:\voice"));
    }

    #[test]
    fn models_from_an_older_version_are_moved_out_of_the_program_folder() {
        let desk = Desk::new();
        fs::create_dir_all(desk.program().join("models").join("whisper")).unwrap();
        fs::write(desk.program().join("models").join("whisper").join("model.bin"), "weights").unwrap();
        fs::create_dir(desk.target()).unwrap(); // empty, as left by an interrupted download
        assert_eq!(desk.move_to(desk.target()), desk.target());
        assert_eq!(fs::read_to_string(desk.target().join("whisper").join("model.bin")).unwrap(), "weights");
        assert!(!desk.program().join("models").exists());
    }

    #[test]
    fn models_already_in_place_are_kept() {
        let desk = Desk::new();
        fs::create_dir_all(desk.program().join("models")).unwrap();
        fs::write(desk.program().join("models").join("old.bin"), "old").unwrap();
        fs::create_dir(desk.target()).unwrap();
        fs::write(desk.target().join("new.bin"), "new").unwrap();
        assert_eq!(desk.move_to(desk.target()), desk.target());
        assert!(desk.target().join("new.bin").exists());
        assert_eq!(desk.log.borrow().len(), 1);
    }

    #[test]
    fn nothing_to_move_when_not_installed_or_no_models() {
        let desk = Desk::new();
        let in_place = desk.program().join("models");
        assert_eq!(desk.move_to(in_place.clone()), in_place);
        assert_eq!(desk.move_to(desk.target()), desk.target());
        assert!(desk.log.borrow().is_empty());
    }

    #[test]
    fn a_folder_that_cannot_be_moved_is_used_where_it_is() {
        let desk = Desk::new();
        let old = desk.program().join("models");
        fs::create_dir_all(&old).unwrap();
        let _locked = fs::OpenOptions::new().create(true).write(true).truncate(true).share_mode(0).open(old.join("model.bin")).unwrap();
        assert_eq!(desk.move_to(desk.target()), old);
        assert!(desk.log.borrow().len() == 1 && desk.log.borrow()[0].contains("could not move"));
    }
}
