//! The connection code, kept in a file only this Windows user can read.

use std::fs;
use std::io;
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use fuse_contracts::{Fail, Outcome};

use super::proof::CODE_LENGTH;
use crate::win;

const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"; // without the ones that look alike
const PROTECTED: &str = "dpapi:";

pub fn read_or_make(file: &Path) -> Outcome<String> {
    try_read_or_make(file).map_err(|e| {
        let message = format!("Fuse couldn't keep its Figma code in {}. Check the free disk space and try again.", file.display());
        Fail::new(message, e.to_string())
    })
}

fn try_read_or_make(file: &Path) -> io::Result<String> {
    let kept = match fs::read(file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').trim().to_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e), // never replaced: the plugin may know the code in it
    };
    if let Some(code) = unprotect(&kept).filter(|code| is_code(code)) {
        return Ok(code);
    }
    // Else it was written in plain text by an older Fuse.
    let code = if is_code(&kept) { kept } else { new_code() };
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // Replaced in one go, so a crash never loses the code the plugin already knows.
    let mut fresh = file.as_os_str().to_owned();
    fresh.push(".new");
    fs::write(&fresh, PROTECTED.to_owned() + &BASE64_STANDARD.encode(win::protect(code.as_bytes())?))?;
    fs::rename(&fresh, file)?;
    Ok(code)
}

fn new_code() -> String {
    // 32 letters, so the low five bits of a random byte pick one evenly.
    win::random::<CODE_LENGTH>().iter().map(|b| char::from(LETTERS[usize::from(b % 32)])).collect()
}

fn is_code(text: &str) -> bool {
    text.len() == CODE_LENGTH && text.bytes().all(|b| LETTERS.contains(&b))
}

/// `None` when it is not protected, or not by this Windows user. Fuse then makes a new code and the plugin asks for it.
fn unprotect(kept: &str) -> Option<String> {
    let bytes = BASE64_STANDARD.decode(kept.strip_prefix(PROTECTED)?).ok()?;
    String::from_utf8(win::unprotect(&bytes).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempFolder, message};

    #[test]
    fn the_code_is_kept_but_not_in_plain_text() {
        let folder = TempFolder::new();
        let file = folder.file(r"sub\code.txt");
        let code = read_or_make(&file).unwrap();
        assert!(is_code(&code));
        assert!(!fs::read_to_string(&file).unwrap().contains(&code));
        assert_eq!(read_or_make(&file).unwrap(), code);
        assert_ne!(read_or_make(&folder.file("other.txt")).unwrap(), code);
    }

    #[test]
    fn a_plain_code_from_an_older_fuse_keeps_working_and_gets_protected() {
        let folder = TempFolder::new();
        let file = folder.write(r"sub\code.txt", b"ABCDEFGH2345\r\n");
        assert_eq!(read_or_make(&file).unwrap(), "ABCDEFGH2345");
        assert!(!fs::read_to_string(&file).unwrap().contains("ABCDEFGH2345"));
        assert_eq!(read_or_make(&file).unwrap(), "ABCDEFGH2345");
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_file_gives_a_new_code() {
        let folder = TempFolder::new();
        for damaged in ["", "ABCD", "dpapi:", "dpapi:AAAA", "dpapi:not base64", "ABCDEFGH234\u{0110}"] {
            let file = folder.write("code.txt", damaged.as_bytes());
            let code = read_or_make(&file).unwrap();
            assert!(is_code(&code), "{damaged}");
            assert_eq!(read_or_make(&file).unwrap(), code, "{damaged}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_replaced() {
        let folder = TempFolder::new();
        let in_the_way = folder.folder("code.txt");
        assert!(message(read_or_make(&in_the_way)).contains("Figma code"));
        assert!(in_the_way.is_dir());
    }
}
