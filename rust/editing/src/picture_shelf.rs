//! Pictures a plan may insert: ones Fuse made or the user dropped in. Plans name a picture on the shelf and never a path,
//! so a manipulated model cannot pull in other files or reach a network share.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use fuse_contracts::{Fail, Outcome};

const MAX_BYTES: u64 = 50 * 1024 * 1024;

/// Shared by the app, which fills it, and the editors, which take from it.
#[derive(Default)]
pub struct PictureShelf {
    /// By name in lower case, because Windows does not tell the cases apart.
    pictures: Mutex<BTreeMap<String, (String, PathBuf)>>,
}

impl PictureShelf {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn names(&self) -> Vec<String> {
        self.pictures.lock().unwrap().values().map(|(name, _)| name.clone()).collect()
    }

    /// The names in quotes, or "none", for the description a model reads.
    pub(crate) fn list(&self) -> String {
        let names: Vec<_> = self.names().iter().map(|n| format!("\"{n}\"")).collect();
        if names.is_empty() { "none".into() } else { names.join(", ") }
    }

    /// Returns the name plans use. Fails when the file is not a local PNG or JPEG.
    pub fn add(&self, path: impl AsRef<Path>) -> Outcome<String> {
        let path = path.as_ref();
        let refuse = |message: &str| Fail::new(message, format!("Not put on the shelf: {}", path.display()));
        let full = std::path::absolute(path).map_err(|e| Fail::new(format!("There is no file {}.", path.display()), e.to_string()))?;
        if full.to_string_lossy().starts_with(r"\\") {
            return Err(refuse("Pictures must be on this computer."));
        }
        if !full.is_file() {
            return Err(refuse(&format!("There is no file {}.", full.display())));
        }
        let mut file = File::open(&full).map_err(unreadable(&full))?;
        if file.metadata().map_err(unreadable(&full))?.len() > MAX_BYTES {
            return Err(refuse("The picture is larger than 50 MB."));
        }
        let mut head = vec![];
        file.by_ref().take(8).read_to_end(&mut head).map_err(unreadable(&full))?;
        if !head.starts_with(&[0x89, 0x50, 0x4E, 0x47]) && !head.starts_with(&[0xFF, 0xD8, 0xFF]) {
            return Err(refuse("Only PNG and JPEG pictures can be inserted."));
        }

        let part = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
        let extension = full.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let mut name = part(full.file_name());
        let mut pictures = self.pictures.lock().unwrap();
        for i in 2.. {
            match pictures.get(&name.to_lowercase()) {
                Some((_, other)) if !is_same(other, &full) => name = format!("{} {i}{extension}", part(full.file_stem())),
                Some(_) => break,
                None => {
                    pictures.insert(name.to_lowercase(), (name.clone(), full));
                    break;
                }
            }
        }
        Ok(name)
    }

    /// The file, if the name is on the shelf and the file is still there.
    pub(crate) fn find(&self, name: &str) -> Outcome<PathBuf> {
        let path = self.pictures.lock().unwrap().get(&name.to_lowercase()).map(|(_, path)| path.clone());
        path.filter(|p| p.is_file()).ok_or_else(|| {
            Fail::new(format!("Fuse has no picture \"{name}\" to insert. Drop it into Fuse and try again."), format!("No picture {name}."))
        })
    }
}

fn unreadable(path: &Path) -> impl Fn(std::io::Error) -> Fail {
    move |e| Fail::new(format!("Fuse couldn't read {}. Check the file and try again.", path.display()), e.to_string())
}

fn is_same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{PNG, TempFolder, message};

    #[test]
    fn finds_pictures_by_name_and_never_by_path() {
        let folder = TempFolder::new();
        let shelf = PictureShelf::new();
        let path = folder.write("cat.png", PNG);
        assert_eq!(shelf.add(&path).unwrap(), "cat.png");
        assert_eq!(shelf.find("CAT.png").unwrap(), path);
        assert!(shelf.find(path.to_str().unwrap()).is_err());
        assert!(shelf.find(r"..\cat.png").is_err());
        assert_eq!(shelf.list(), "\"cat.png\"");
    }

    #[test]
    fn same_name_from_another_folder_gets_its_own_name() {
        let folder = TempFolder::new();
        let shelf = PictureShelf::new();
        let first = folder.write("cat.png", PNG);
        let second = folder.write(r"b\cat.png", PNG);
        shelf.add(&first).unwrap();
        assert_eq!(shelf.add(&second).unwrap(), "cat 2.png");
        assert_eq!(shelf.add(&second).unwrap(), "cat 2.png");
        assert_eq!(shelf.find("cat.png").unwrap(), first);
        assert_eq!(shelf.names(), ["cat 2.png", "cat.png"]);
    }

    #[test]
    fn refuses_other_files_and_network_paths() {
        let folder = TempFolder::new();
        let shelf = PictureShelf::new();
        assert!(message(shelf.add(folder.write("fake.png", b"not a picture"))).contains("Only PNG and JPEG"));
        assert!(message(shelf.add(folder.file("missing.png"))).contains("There is no file"));
        assert!(message(shelf.add(r"\\server\share\cat.png")).contains("on this computer"));
        let big = folder.write("big.png", PNG);
        File::options().write(true).open(&big).unwrap().set_len(MAX_BYTES + 1).unwrap();
        assert!(message(shelf.add(&big)).contains("50 MB"));
    }
}
