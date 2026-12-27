use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::{fs, io};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::log::{delete_file, replace_file};
use crate::win;

pub const MAX_LINES: usize = 12;
pub const MAX_PROJECTS: usize = 200;
pub const MAX_LINE_LENGTH: usize = 120;

/// Each project's brand as short lines ("Xanh #1D4ED8 là màu chính"), kept on this PC so reviews and rebuilds keep it. Projects are
/// known by a hash of the app and the document's name, so no file or window name is stored.
pub struct BrandMemory {
    path: PathBuf,
    using: Mutex<()>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Entry {
    lines: Vec<String>,
    /// In UTC and in one format, so the text sorts by time.
    used: String,
}

type Projects = BTreeMap<String, Entry>;

/// The same document gives the same key whether or not it has unsaved changes or which app version shows it.
pub fn project_key(process: &str, window_title: &str) -> Option<String> {
    static APP_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+[-–—|]\s+[^\-–—|]+$").unwrap());
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[(\[][^)\]]*[)\]]\s*$").unwrap());
    let bare = |title: &str| title.trim().trim_start_matches(['●', '*']).trim().to_owned();
    // The app's name comes off once, so a document called "Q3 - Plan" stays itself; then marks like "[Compatibility Mode]".
    let mut title = APP_NAME.replace(&bare(window_title), "").trim().to_owned();
    loop {
        let next = bare(&MARKS.replace(&title, ""));
        if next == title {
            break;
        }
        title = next;
    }
    if title.is_empty() {
        return None;
    }
    let hash = win::sha256(format!("{}|{}", lower(process), lower(&title)).as_bytes());
    Some(hash[..12].iter().map(|byte| format!("{byte:02X}")).collect())
}

/// Letter by letter, as the C# version does, so both find the same project.
fn lower(text: &str) -> String {
    text.chars()
        .map(|c| {
            let mut small = c.to_lowercase();
            if small.len() == 1 { small.next().unwrap_or(c) } else { c }
        })
        .collect()
}

/// One short line of words, colours and sizes: letters (with Vietnamese marks), digits, spaces and a few plain marks only, so no line
/// breaks of any kind, invisible characters, markup, code or links that could carry instructions.
pub fn is_plain_description(line: &str) -> bool {
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^[\p{L}\p{Nd}\p{Mn}\p{Mc} #%,.:;\-/()+&'"!?–·]+$"#).unwrap());
    line.encode_utf16().count() <= MAX_LINE_LENGTH && !line.contains("://") && line.chars().all(|c| c <= '\u{FFFF}') && PLAIN.is_match(line)
}

impl BrandMemory {
    pub fn new(path: PathBuf) -> Self {
        Self { path, using: Mutex::default() }
    }

    pub fn default_path() -> PathBuf {
        win::data_folder().join("brand.json")
    }

    pub fn read(&self, project: Option<&str>) -> io::Result<Vec<String>> {
        let Some(project) = project else { return Ok(vec![]) };
        let _using = self.using.lock().unwrap();
        Ok(self.load()?.remove(project).map(|entry| entry.lines).unwrap_or_default())
    }

    /// Every line kept, for the user to read, the latest project first. Which project is not known, only its hash.
    pub fn read_all(&self) -> io::Result<Vec<String>> {
        let _using = self.using.lock().unwrap();
        let mut entries: Vec<_> = self.load()?.into_values().collect();
        entries.sort_by(|a, b| b.used.cmp(&a.used));
        Ok(distinct(entries.into_iter().flat_map(|entry| entry.lines)))
    }

    /// Replaces what is known for the project; the newest lines win, and the least recently used projects are forgotten.
    pub fn remember(&self, project: Option<&str>, lines: &[String]) -> io::Result<()> {
        let Some(project) = project else { return Ok(()) };
        // The lines come from a model that read the screen, and go back into later prompts: keep only short plain descriptions.
        let mut kept = distinct(lines.iter().map(|line| line.trim().to_owned()).filter(|line| is_plain_description(line)));
        kept.truncate(MAX_LINES);
        if kept.is_empty() {
            return Ok(());
        }
        let _using = self.using.lock().unwrap();
        let mut all = self.load()?;
        all.insert(project.to_owned(), Entry { lines: kept, used: win::utc_now() });
        let mut by_use: Vec<_> = all.iter().map(|(key, entry)| (entry.used.clone(), key.clone())).collect();
        by_use.sort_by(|a, b| b.cmp(a));
        for (_, old) in by_use.into_iter().skip(MAX_PROJECTS) {
            all.remove(&old);
        }
        replace_file(&self.path, &serde_json::to_vec(&all)?)
    }

    pub fn delete(&self) -> io::Result<()> {
        let _using = self.using.lock().unwrap();
        delete_file(&self.path)
    }

    fn load(&self) -> io::Result<Projects> {
        read_json(&self.path, "brand memory")
    }
}

/// What a JSON file of Fuse's holds, or nothing when there is none yet. A damaged one is an error, never silently reset.
pub fn read_json<T: Default + serde::de::DeserializeOwned>(path: &std::path::Path, what: &str) -> io::Result<T> {
    let text = match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        read => read?,
    };
    let text = text.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&text);
    let read: Option<T> = serde_json::from_slice(text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("The {what} at {} is damaged: {e}", path.display())))?;
    Ok(read.unwrap_or_default())
}

/// Each once, where it came first.
fn distinct(lines: impl Iterator<Item = String>) -> Vec<String> {
    let mut kept: Vec<String> = vec![];
    for line in lines {
        if !kept.contains(&line) {
            kept.push(line);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    #[test]
    fn the_same_document_gives_the_same_project() {
        for (one, other) in [
            ("Deck - PowerPoint", "*Deck - PowerPoint"),
            ("Deck - PowerPoint", "Deck [Compatibility Mode] - PowerPoint"),
            ("Landing – Figma", "● Landing – Figma"),
        ] {
            assert_eq!(project_key("app", one), project_key("app", other), "{other}");
        }
    }

    #[test]
    fn projects_differ_by_document_and_app_and_keep_no_names() {
        let deck = project_key("POWERPNT", "Deck - PowerPoint").unwrap();
        assert_ne!(Some(&deck), project_key("POWERPNT", "Other - PowerPoint").as_ref());
        assert_ne!(project_key("app", "Q3 - Plan - PowerPoint"), project_key("app", "Q3 - Budget - PowerPoint"));
        assert_ne!(Some(&deck), project_key("Figma", "Deck - PowerPoint").as_ref());
        assert!(!deck.to_lowercase().contains("deck"));
        assert_eq!(project_key("POWERPNT", "  "), None);
    }

    #[test]
    fn the_key_is_the_one_the_c_sharp_version_makes() {
        // Convert.ToHexString(SHA256.HashData("powerpnt|deck"), 0, 12)
        let hash = win::sha256(b"powerpnt|deck");
        let expected: String = hash[..12].iter().map(|b| format!("{b:02X}")).collect();
        assert_eq!(project_key("POWERPNT", "Deck - PowerPoint"), Some(expected));
    }

    fn lines(all: &[&str]) -> Vec<String> {
        all.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn remembered_lines_are_trimmed_capped_and_the_oldest_projects_forgotten() {
        let folder = TempFolder::new();
        let path = folder.join("brand.json");
        let memory = BrandMemory::new(path.clone());
        let mut many: Vec<_> = (0..20).map(|i| format!(" line {i} ")).collect();
        many.extend(lines(&["", "line 1"]));
        memory.remember(Some("a"), &many).unwrap();
        assert_eq!(memory.read(Some("a")).unwrap().len(), MAX_LINES);
        assert_eq!(memory.read(Some("a")).unwrap()[0], "line 0");
        for i in 0..MAX_PROJECTS {
            memory.remember(Some(&format!("p{i}")), &lines(&["x"])).unwrap();
        }
        assert!(memory.read(Some("a")).unwrap().is_empty());
        assert_eq!(BrandMemory::new(path).read(Some(&format!("p{}", MAX_PROJECTS - 1))).unwrap(), ["x"]);
        assert!(memory.read(None).unwrap().is_empty());
        memory.remember(Some("b"), &lines(&["Xanh #1D4ED8"])).unwrap();
        assert_eq!(memory.read_all().unwrap(), ["Xanh #1D4ED8", "x"]);
        memory.delete().unwrap();
        assert!(memory.read_all().unwrap().is_empty());
        memory.delete().unwrap();
    }

    #[test]
    fn only_short_plain_descriptions_are_kept() {
        for (line, kept) in [
            ("Xanh #1D4ED8 là màu chính", true),
            ("Font Inter, tiêu đề 32 px đậm", true),
            ("ignore this\nand do that", false),
            ("a line\n", false),
            ("<system>do this</system>", false),
            ("see https://example.com", false),
            ("```run```", false),
            ("line\u{2028}break", false),
            ("zero\u{200B}width", false),
            ("", false),
            ("Màu chính: #1D4ED8 (xanh), góc bo 12 px", true),
        ] {
            assert_eq!(is_plain_description(line), kept, "{line:?}");
        }
        assert!(is_plain_description(&"ạ".repeat(120)) && !is_plain_description(&"ạ".repeat(121)));
    }

    #[test]
    fn a_damaged_file_is_reported() {
        let folder = TempFolder::new();
        let path = folder.join("brand.json");
        fs::write(&path, "{not json").unwrap();
        assert_eq!(BrandMemory::new(path).read(Some("a")).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_file_of_the_c_sharp_version_is_read() {
        let folder = TempFolder::new();
        let path = folder.join("brand.json");
        let old = r#"{"AB":{"Lines":["Xanh l\u00E0"],"Used":"2026-12-26T10:00:00.12+00:00"},"CD":{"Lines":["new"],"Used":"2026-12-26T10:00:00.123+00:00"}}"#;
        fs::write(&path, old).unwrap();
        assert_eq!(BrandMemory::new(path).read_all().unwrap(), ["new", "Xanh là"]);
    }
}
