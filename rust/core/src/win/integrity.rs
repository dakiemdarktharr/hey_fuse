//! Tells when Windows keeps a window's input from Fuse because its app has more rights, such as one run as administrator.

use std::ffi::c_void;
use std::sync::LazyLock;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{Error, Owned, Result};

static OURS: LazyLock<Option<u32>> = LazyLock::new(|| level(std::process::id()).ok());

pub fn is_front_window_above_us() -> bool {
    let mut process = 0;
    // SAFETY: `process` is valid for writes; a missing or stale window leaves it 0.
    unsafe {
        let front = GetForegroundWindow();
        if !front.is_invalid() {
            GetWindowThreadProcessId(front, Some(&mut process));
        }
    }
    process != 0 && is_above_us(process)
}

/// A process that refuses to be looked at has more rights too. One that is gone, or can't be judged, does not count.
pub fn is_above_us(process: u32) -> bool {
    match level(process) {
        Ok(level) => OURS.is_some_and(|ours| level > ours),
        Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
}

/// The process's integrity level: medium is 0x2000, administrator 0x3000.
fn level(process: u32) -> Result<u32> {
    // SAFETY: both handles are ours to close. The buffer is as large as Windows asked and aligned for the label at its start;
    // the label's SID lies inside the buffer, which outlives its use, and always has at least one part.
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)?);
        let mut token = HANDLE::default();
        OpenProcessToken(*process, TOKEN_QUERY, &mut token)?;
        let token = Owned::new(token);

        let mut size = 0;
        let asked = GetTokenInformation(*token, TokenIntegrityLevel, None, 0, &mut size);
        if size == 0 {
            return Err(asked.err().unwrap_or_else(Error::empty));
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        GetTokenInformation(*token, TokenIntegrityLevel, Some(buffer.as_mut_ptr() as *mut c_void), size, &mut size)?;
        let sid = (*(buffer.as_ptr() as *const TOKEN_MANDATORY_LABEL)).Label.Sid;
        let parts = u32::from(*GetSidSubAuthorityCount(sid));
        Ok(*GetSidSubAuthority(sid, parts - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_with_more_rights_are_recognised() {
        let own = std::process::id();
        assert!(!is_above_us(own));
        assert!(level(own).unwrap() >= 0x1000);
        assert!(is_above_us(4)); // the System process
        assert!(!is_above_us(i32::MAX as u32 - 3)); // no such process
    }
}
