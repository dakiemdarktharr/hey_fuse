//! Starting with Windows: one value under the user's own Run key.

use std::path::Path;

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_ANY, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("Fuse");

pub fn start_with_windows(program: &Path) -> Result<(), String> {
    let line = HSTRING::from(format!("\"{}\"", program.display()));
    let bytes = (line.len() + 1) * size_of::<u16>();
    // SAFETY: the string ends with a zero, which the length includes, and outlives the call.
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr().cast()), bytes as u32) }
        .ok()
        .map_err(|e| e.message())
}

/// What the user chose, when the settings that said so are lost.
pub fn starts_with_windows() -> bool {
    // SAFETY: the strings are constants, and nothing is asked for but whether it is there.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_ANY, None, None, None) }.is_ok()
}

/// Fine when it was not set.
pub fn do_not_start_with_windows() -> Result<(), String> {
    // SAFETY: the strings are constants.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        done => done.ok().map_err(|e| e.message()),
    }
}
