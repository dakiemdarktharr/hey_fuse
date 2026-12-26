//! Everything this crate asks of Windows and of the two speech libraries, behind safe functions. The only module with `unsafe`.

use std::io;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Globalization::{NORM_FORM, NormalizationC, NormalizationKD, NormalizeString};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows::core::{Error, Owned, PCWSTR};

pub mod library;
pub mod microphone;
pub mod onnx;
pub mod sha256;
pub mod speaker;
mod wave;
pub mod web;
pub mod whisper;

/// Wakes one waiting thread for each time it is set; sets that nobody waited for in between count as one.
struct Event(Owned<HANDLE>);

// SAFETY: event handles may be used and closed from any thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: takes no pointers; the new handle is ours to close.
        unsafe { Ok(Self(Owned::new(CreateEventW(None, false, false, PCWSTR::null())?))) }
    }

    fn set(&self) {
        // SAFETY: the handle is open for as long as `self` lives. Setting an open event of our own cannot fail.
        let _ = unsafe { SetEvent(*self.0) };
    }

    fn wait(&self) -> windows::core::Result<()> {
        // SAFETY: the handle is open for as long as `self` lives.
        match unsafe { WaitForSingleObject(*self.0, INFINITE) } {
            WAIT_OBJECT_0 => Ok(()),
            _ => Err(Error::from_thread()),
        }
    }
}

/// Unicode form C: letters and their accents in one character where one exists.
pub fn composed(text: &str) -> io::Result<String> {
    normalized(text, NormalizationC)
}

/// Unicode form KD: accents apart from their letters, and look-alikes such as "ﬁ" or "①" spelled plainly.
pub fn decomposed(text: &str) -> io::Result<String> {
    normalized(text, NormalizationKD)
}

fn normalized(text: &str, form: NORM_FORM) -> io::Result<String> {
    if text.is_ascii() {
        return Ok(text.into());
    }
    let source: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: both slices are passed with their lengths.
    let guess = unsafe { NormalizeString(form, &source, None) };
    let mut room = vec![0u16; usize::try_from(guess).unwrap_or(0).max(source.len())];
    // The first answer is only an estimate. When the room turns out too small, Windows says how much more it takes.
    for _ in 0..10 {
        // SAFETY: as above.
        let length = unsafe { NormalizeString(form, &source, Some(&mut room)) };
        if length > 0 {
            return Ok(String::from_utf16_lossy(&room[..length as usize]));
        }
        let why = io::Error::last_os_error();
        let needed = length.unsigned_abs() as usize;
        if needed <= room.len() {
            return Err(why);
        }
        room.resize(needed, 0);
    }
    Err(io::Error::other("Windows could not say how long the normalized text is."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_composed_and_taken_apart() {
        let apart = "Tie\u{302}\u{301}ng Vie\u{323}\u{302}t";
        assert_eq!(composed(apart).unwrap(), "Tiếng Việt");
        assert_eq!(decomposed("Tiếng Việt").unwrap(), apart);
        assert_eq!(decomposed("ﬁ①").unwrap(), "fi1");
        assert_eq!(decomposed(&"\u{fdfa}".repeat(50)).unwrap().chars().count(), 18 * 50); // the character that grows the most
        assert_eq!(composed("").unwrap(), "");
    }
}
