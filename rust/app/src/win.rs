//! Everything the app itself asks of Windows, behind safe functions. The only module with `unsafe`. The process is per-monitor DPI
//! aware, so places are physical pixels.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fuse_contracts::PixelPoint;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::{POINT, SYSTEMTIME};
use windows::Win32::Globalization::{NormalizationC, NormalizationD, NormalizeString};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, BCryptHash};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::System::SystemInformation::{GetLocalTime, OSVERSIONINFOW};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows::Win32::System::WindowsProgramming::{DRIVE_REMOTE, GetUserNameW};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, MB_ICONWARNING, MB_OK, MessageBoxW, SM_CMONITORS, SW_SHOWNORMAL,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

pub mod access;
pub mod desktop;
pub mod registry;
pub mod single;
pub mod tray;
pub mod web;

/// Names a folder for a second Fuse, to try one beside the installed one: it has its own settings and files, and leaves starting with
/// Windows alone.
const TRIAL_VARIABLE: &str = "FUSE_TRIAL";

pub fn trial_folder() -> Option<PathBuf> {
    std::env::var_os(TRIAL_VARIABLE).filter(|folder| !folder.is_empty()).map(PathBuf::from)
}

/// Ends Fuse at once, after everything was closed and saved. Threads that still wait for another program do not keep it open.
pub fn leave() -> ! {
    // Not std::process::exit: this thread's Direct2D and COM objects would be let go while Windows unloads the libraries they are from,
    // and Fuse would end as a crash.
    // SAFETY: our own process.
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::abort()
}

/// Where Fuse keeps its own files on this PC.
pub fn data_folder() -> PathBuf {
    if let Some(folder) = trial_folder() {
        return folder;
    }
    // SAFETY: Windows allocates the string, also when it fails, and we free it after copying.
    let folder = unsafe {
        SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None).ok().map(|path| {
            let folder = PathBuf::from(String::from_utf16_lossy(path.as_wide()));
            CoTaskMemFree(Some(path.0 as *const c_void));
            folder
        })
    };
    folder.unwrap_or_default().join("Fuse")
}

fn now() -> SYSTEMTIME {
    // SAFETY: takes nothing.
    unsafe { GetLocalTime() }
}

/// Like 2026-12-27 09:05:00, in the user's time.
pub fn log_time() -> String {
    let t = now();
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Like 20261227-090500, for a file's name.
pub fn file_time() -> String {
    log_time().replace(['-', ':'], "").replace(' ', "-")
}

/// Now in UTC as .NET writes it, like 2026-12-27T02:05:00.1234567+00:00.
pub fn utc_now() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (days, seconds) = ((since.as_secs() / 86_400) as i64, since.as_secs() % 86_400);
    let (year, month, day) = date_of(days);
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:07}+00:00", since.subsec_nanos() / 100)
}

/// The date this many days after 1970-01-01. Years are counted from March, so the odd day of February comes last.
fn date_of(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month <= 2), month, day)
}

/// Like 10.0.26300.
pub fn windows_version() -> String {
    let (major, minor, build) = os();
    format!("{major}.{minor}.{build}")
}

pub fn windows_build() -> u32 {
    os().2
}

fn os() -> (u32, u32, u32) {
    let mut info = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    // SAFETY: `info` is valid for writes and says its size. Windows documents no failure.
    let _ = unsafe { RtlGetVersion(&mut info) };
    (info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
}

/// The name the user is signed in to Windows with, or "" when Windows does not say.
pub fn user_name() -> String {
    let mut name = [0u16; 257];
    let mut length = name.len() as u32;
    // SAFETY: the buffer is valid for writes and its length is given.
    let is_known = unsafe { GetUserNameW(Some(PWSTR(name.as_mut_ptr())), &mut length) }.is_ok();
    if is_known { String::from_utf16_lossy(&name[..length.saturating_sub(1) as usize]) } else { String::new() }
}

pub fn screens() -> i32 {
    // SAFETY: takes no pointers.
    unsafe { GetSystemMetrics(SM_CMONITORS) }
}

/// The size of things on the main screen, in percent.
pub fn scale_percent() -> u32 {
    // SAFETY: takes nothing.
    (unsafe { GetDpiForSystem() } * 100 + 48) / 96
}

pub fn cursor() -> PixelPoint {
    let mut at = POINT::default();
    // SAFETY: `at` is valid for writes. On the lock screen it fails and leaves the corner.
    let _ = unsafe { GetCursorPos(&mut at) };
    PixelPoint::new(at.x, at.y)
}

/// For what goes wrong where nobody can be told. Seen with a debugger attached.
pub fn trace(text: &str) {
    // SAFETY: the string outlives the call.
    unsafe { OutputDebugStringW(&HSTRING::from(text)) };
}

// Windows documents no failure of these two for the sizes used here; without them ids would repeat and projects be mixed up.

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hash = [0; 32];
    // SAFETY: both buffers are valid and the algorithm handle is a constant.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) };
    assert!(status.is_ok(), "Windows made no hash: {status:?}");
    hash
}

/// A random id of 32 lower-case hexadecimal digits, a version 4 UUID.
pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    // SAFETY: the buffer is valid for writes.
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    assert!(status.is_ok(), "Windows gave no random numbers: {status:?}");
    bytes[6] = bytes[6] & 0x0F | 0x40;
    bytes[8] = bytes[8] & 0x3F | 0x80;
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Letters apart from their marks, or put together again.
pub fn normalize(text: &str, apart: bool) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    let form = if apart { NormalizationD } else { NormalizationC };
    let source: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: the slices carry their lengths. The first call only guesses the room needed; each later one says how much it lacked.
    let mut room = unsafe { NormalizeString(form, &source, None) }.max(0) as usize;
    for _ in 0..8 {
        let mut made = vec![0u16; room];
        // SAFETY: as above.
        let length = unsafe { NormalizeString(form, &source, Some(&mut made)) };
        if length > 0 {
            made.truncate(length as usize);
            return String::from_utf16_lossy(&made);
        }
        room = (length.unsigned_abs() as usize).max(room * 2).max(16);
    }
    // Not reached for text that came from a string; its own form is better than none.
    text.to_owned()
}

/// Opens a page, or a file, with the program the user chose for it.
pub fn open(what: &str) -> Result<(), String> {
    // SAFETY: the strings outlive the call.
    let code = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(what), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) }.0 as usize;
    // Anything up to 32 is an error.
    if code > 32 { Ok(()) } else { Err(format!("Windows could not open it (code {code}).")) }
}

/// For when Fuse cannot show anything itself. Waits for OK.
pub fn message(text: &str) {
    // SAFETY: the strings outlive the call.
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Fuse"), MB_OK | MB_ICONWARNING) };
}

/// Whether the drive a full path starts with is another computer's.
pub fn is_network_drive(letter: char) -> bool {
    // SAFETY: the string outlives the call.
    unsafe { GetDriveTypeW(&HSTRING::from(format!("{letter}:\\"))) == DRIVE_REMOTE }
}

/// The folder Fuse.exe runs from.
pub fn program_folder() -> PathBuf {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_owned)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_become_dates() {
        for (days, date) in
            [(0, (1970, 1, 1)), (59, (1970, 3, 1)), (11_016, (2000, 2, 29)), (20_814, (2026, 12, 27)), (47_540, (2100, 2, 28))]
        {
            assert_eq!(date_of(days), date);
        }
        let now = utc_now();
        assert!(now.starts_with("20") && now.len() == "2026-12-27T02:05:00.1234567+00:00".len(), "{now}");
        assert_eq!(file_time().len(), "20261227-090500".len());
    }

    #[test]
    fn hashes_ids_and_forms_are_right() {
        assert_eq!(sha256(b"abc")[..4], [0xba, 0x78, 0x16, 0xbf]);
        let (one, other) = (new_id(), new_id());
        assert!(one != other && one.len() == 32 && one.as_bytes()[12] == b'4');
        assert_eq!(normalize("tiếng", true).chars().count(), 7);
        assert_eq!(normalize(&normalize("Đặt tiêu đề", true), false), "Đặt tiêu đề");
    }
}
