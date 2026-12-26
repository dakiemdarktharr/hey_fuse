//! Pictures pasted into a text box become files beside the question, saved as PNG in a folder of Fuse's own, because the brain reads
//! files. Text on the clipboard always wins, so pasting words never turns into a picture.

use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use fuse_ui::*;
use windows::Win32::System::SystemInformation::GetLocalTime;

use super::controls::{Look, PaperButton, spec, tip};
use super::words;
use crate::drawing::ink;

/// What Ctrl+V would bring: a picture, or files copied in Explorer.
#[derive(Default)]
pub struct Pasted {
    pub image: Option<Image>,
    pub files: Vec<PathBuf>,
}

pub struct Pasting {
    /// None when the text box should paste text as usual.
    read: Box<dyn Fn() -> Option<Pasted>>,
    folder: PathBuf,
}

const ENDINGS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff"];

pub fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|e| ENDINGS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

impl Pasting {
    pub fn new(read: impl Fn() -> Option<Pasted> + 'static, folder: PathBuf) -> Rc<Self> {
        Rc::new(Self { read: Box::new(read), folder })
    }
    pub fn from_clipboard() -> Rc<Self> {
        Self::new(read_clipboard, std::env::temp_dir().join("Fuse").join("pasted"))
    }

    /// Ctrl+V in the text box adds pictures and files through `add`, or says what failed through `failed`; None clears what it said of
    /// the paste before.
    pub fn attach(self: &Rc<Self>, input: &Input, add: impl Fn(PathBuf) + 'static, failed: impl Fn(Option<String>) + 'static) {
        let me = self.clone();
        input.on_paste(move || {
            let Some(pasted) = (me.read)() else { return false };
            failed(None);
            pasted.files.into_iter().for_each(&add);
            match pasted.image.map(|image| me.save(&image)) {
                Some(Ok(file)) => add(file),
                Some(Err(e)) => failed(Some(words::fill("PasteFailed", &[&me.folder.display(), &e]))),
                None => {}
            }
            true
        });
    }

    /// Writes the picture as a new PNG file and gives its full path.
    pub fn save(&self, image: &Image) -> io::Result<PathBuf> {
        let png = image.encode_png().map_err(io::Error::other)?;
        std::fs::create_dir_all(&self.folder)?;
        let stamp = stamp();
        let any = RandomState::new().hash_one(&stamp) & 0xFF_FFFF;
        let path = self.folder.join(format!("pasted-{stamp}-{any:06x}.png"));
        std::fs::write(&path, png)?;
        Ok(path)
    }
}

/// This moment, for the name of a file.
pub fn stamp() -> String {
    // SAFETY: a plain call that only gives back the time.
    let t = unsafe { GetLocalTime() };
    let day = format!("{:04}{:02}{:02}", t.wYear, t.wMonth, t.wDay);
    format!("{day}-{:02}{:02}{:02}-{:03}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds)
}

/// None when the clipboard holds text, or nothing Fuse would take as a picture or a file, or another app holds it this moment.
fn read_clipboard() -> Option<Pasted> {
    let clipboard = Clipboard::open().ok()?;
    if clipboard.has_text() {
        return None;
    }
    if let Some(files) = clipboard.files() {
        let files: Vec<_> = files.into_iter().filter(|f| f.is_file()).collect();
        return (!files.is_empty()).then_some(Pasted { image: None, files });
    }
    clipboard.picture().map(|image| Pasted { image: Some(image), files: vec![] })
}

enum Read {
    Picture(Image),
    /// A kind of picture Windows knows, and the file is cut off or wrong inside.
    Damaged,
    /// Not a picture, not there, or a kind Windows does not know, which is not called damaged.
    Other,
}

fn read(path: &Path, most_high: u32) -> Read {
    let Some(file) = is_picture(path).then(|| std::fs::read(path).ok()).flatten() else { return Read::Other };
    match Image::decode(&file, Some(most_high)) {
        Ok(image) => Read::Picture(image),
        Err(e) if is_damaged(&e) => Read::Damaged,
        Err(_) => Read::Other,
    }
}

/// Takes damaged pictures off the list, which Claude could not read either, and says which; None when there is none.
pub fn drop_damaged(files: &mut Vec<PathBuf>) -> Option<String> {
    let damaged: Vec<_> = files.extract_if(.., |f| matches!(read(f, 56), Read::Damaged)).map(|f| name(&f)).collect();
    (!damaged.is_empty()).then(|| words::fill("PictureDamaged", &[&damaged.join(", ")]))
}

pub fn name(file: &Path) -> String {
    file.file_name().unwrap_or(file.as_os_str()).to_string_lossy().into_owned()
}

/// A small picture of a file for its line in a list, or None when it is not a picture or cannot be read.
pub fn thumbnail(path: &Path, height: f64) -> Option<El> {
    let Read::Picture(picture) = read(path, (height * 2.0) as u32) else { return None };
    Some(image(picture).height(height).max_width(height * 2.0).margin(edges(0.0, 0.0, 8.0, 0.0)))
}

/// A file in a list: its picture, its name and a cross that takes it off. `number`: from 1.
pub fn file_row(number: usize, file: &Path, height: f64, remove: impl Fn() + 'static) -> El {
    let (name, whole) = (name(file), file.display().to_string());
    let remove = PaperButton::new(Look::Close, &words::fill("RemoveFile", &[&name]), remove).id(&format!("RemoveFile{number}"));
    let said = TextSpec { max_lines: Some(1), ..spec(&name, Font { weight: 600, ..ink::body(12.0) }, true) };
    let said = text(said).down(Place::Center).slot((1, 0)).hit(HitTest::All).tip(move || tip(&whole));
    let all = thumbnail(file, height).into_iter().chain([said, remove.el.slot((2, 0))]);
    grid(&[Track::Auto, Track::Share(1.0), Track::Auto], &[], all)
}

/// The same file, however its name is written.
pub fn has(files: &[PathBuf], file: &Path) -> bool {
    let folded = |p: &Path| p.to_string_lossy().to_lowercase();
    files.iter().any(|f| folded(f) == folded(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("fuse-pasting-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }
    fn dot() -> Image {
        Image::new(4, 4, vec![255; 64])
    }

    #[test]
    fn a_pasted_picture_is_a_new_file_each_time_and_a_folder_that_cannot_be_made_is_said() {
        let folder = folder("saved");
        let pasting = Pasting::new(|| Some(Pasted { image: Some(dot()), files: vec![] }), folder.clone());
        let (one, two) = (pasting.save(&dot()).unwrap(), pasting.save(&dot()).unwrap());
        assert!(one != two && is_picture(&one) && thumbnail(&one, 28.0).is_some());
        let blocked = Pasting::new(|| None, one.join("under a file"));
        assert!(blocked.save(&dot()).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_a_picture_that_is_cut_off_is_damaged() {
        let folder = folder("damaged");
        std::fs::create_dir_all(&folder).unwrap();
        let png = dot().encode_png().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = folder.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let (good, cut) = (write("good.png", &png), write("cut.PNG", &png[..40]));
        let (words, gone) = (write("notes.txt", b"hello"), folder.join("gone.png"));
        let mut files = vec![good.clone(), cut, words.clone(), gone.clone()];
        let said = drop_damaged(&mut files).unwrap();
        assert!(said.starts_with("cut.PNG is damaged"), "{said}");
        assert_eq!(files, [good, words, gone]);
        assert_eq!(drop_damaged(&mut files), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
