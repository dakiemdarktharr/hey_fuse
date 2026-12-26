//! Everything this crate asks of Windows, behind safe functions. The only module with `unsafe`.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::{ptr, slice};

use windows::Win32::Foundation::{HANDLE, HLOCAL, LPARAM, LocalFree};
use windows::Win32::Graphics::Gdi::{DEFAULT_CHARSET, EnumFontFamiliesExW, GetDC, LOGFONTW, ReleaseDC, TEXTMETRICW};
use windows::Win32::Security::Cryptography::{
    BCRYPT_HMAC_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptDeriveKeyPBKDF2, BCryptGenRandom, BCryptHash, CRYPT_INTEGER_BLOB,
    CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject};
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::TerminateProcess;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_Windows, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{GUID, HSTRING, PCWSTR, w};

pub mod com;

pub fn local_app_data_folder() -> PathBuf {
    known_folder(&FOLDERID_LocalAppData)
}
pub fn program_files_folder() -> PathBuf {
    known_folder(&FOLDERID_ProgramFiles)
}
pub fn windows_folder() -> PathBuf {
    known_folder(&FOLDERID_Windows)
}

fn known_folder(id: &GUID) -> PathBuf {
    // SAFETY: Windows allocates the string and we free it after copying.
    unsafe {
        let Ok(path) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) else { return PathBuf::new() };
        let folder = PathBuf::from(String::from_utf16_lossy(path.as_wide()));
        CoTaskMemFree(Some(path.0 as *const c_void));
        folder
    }
}

/// The ids of the running programs with this name, given without ".exe".
pub fn processes_named(name: &str) -> Vec<u32> {
    let wanted = format!("{name}.exe").to_lowercase();
    let mut found = vec![];
    // SAFETY: the snapshot handle is owned and closed once; `entry` says its size and outlives the calls.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let _close = OwnedHandle::from_raw_handle(snapshot.0);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            if from_wide(&entry.szExeFile).to_lowercase() == wanted {
                found.push(entry.th32ProcessID);
            }
            next = Process32NextW(snapshot, &mut entry);
        }
    }
    found
}

/// Text up to the first zero.
fn from_wide(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default())
}

/// PowerPoint silently substitutes a missing font, so the caller must ask first.
pub fn has_font(family: &str) -> bool {
    let name: Vec<u16> = family.encode_utf16().collect();
    if name.is_empty() || name.len() > 31 {
        return false;
    }
    let mut query = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
    query.lfFaceName[..name.len()].copy_from_slice(&name);
    let mut is_found = false;

    unsafe extern "system" fn found(_: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, is_found: LPARAM) -> i32 {
        // SAFETY: the address of `is_found` below, which outlives the enumeration.
        unsafe { *(is_found.0 as *mut bool) = true };
        0
    }
    // SAFETY: the callback only runs during the call; the screen's device context is given back.
    unsafe {
        let screen = GetDC(None);
        EnumFontFamiliesExW(screen, &query, Some(found), LPARAM(&raw mut is_found as isize), 0);
        ReleaseDC(None, screen);
    }
    is_found
}

// Cryptography. Windows documents no failure of these three for the fixed sizes used here. Going on without them would let
// strangers in, so the asserts stop Fuse instead.

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    // SAFETY: the buffer is valid for writes.
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    assert!(status.is_ok(), "Windows gave no random numbers: {status:?}");
    bytes
}

pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut mac = [0; 32];
    // SAFETY: all buffers are valid and the algorithm handle is a constant.
    let status = unsafe { BCryptHash(BCRYPT_HMAC_SHA256_ALG_HANDLE, Some(key), message, &mut mac) };
    assert!(status.is_ok(), "Windows made no HMAC: {status:?}");
    mac
}

pub fn pbkdf2_sha256(password: &[u8], salt: &[u8], rounds: u64) -> [u8; 32] {
    let mut key = [0; 32];
    // SAFETY: as above.
    let status = unsafe { BCryptDeriveKeyPBKDF2(BCRYPT_HMAC_SHA256_ALG_HANDLE, Some(password), Some(salt), rounds, &mut key, 0) };
    assert!(status.is_ok(), "Windows derived no key: {status:?}");
    key
}

/// Makes the bytes readable only by this Windows user.
pub fn protect(bytes: &[u8]) -> windows::core::Result<Vec<u8>> {
    let (input, mut output) = (blob(bytes), CRYPT_INTEGER_BLOB::default());
    // SAFETY: the input is only read during the call; Windows fills the output, which `taken` frees.
    unsafe {
        CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)?;
        Ok(taken(output))
    }
}

/// Fails when the bytes are damaged or were protected by another Windows user.
pub fn unprotect(bytes: &[u8]) -> windows::core::Result<Vec<u8>> {
    let (input, mut output) = (blob(bytes), CRYPT_INTEGER_BLOB::default());
    // SAFETY: as in `protect`.
    unsafe {
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)?;
        Ok(taken(output))
    }
}

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() }
}

/// Copies what Windows allocated and frees it.
///
/// # Safety
/// The blob must come from a call that succeeded, and must not be used again.
unsafe fn taken(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if blob.pbData.is_null() {
        return vec![];
    }
    // SAFETY: Windows wrote `cbData` bytes there and leaves freeing them to the caller.
    unsafe {
        let bytes = slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(blob.pbData.cast())));
        bytes
    }
}

/// The unnamed value of a key under HKEY_CLASSES_ROOT.
pub fn class_registration(key: &str) -> Option<String> {
    let key = HSTRING::from(key);
    let mut text = [0u16; 2048];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: Windows writes at most `size` bytes and ends the text with a zero.
    let status = unsafe {
        RegGetValueW(HKEY_CLASSES_ROOT, &key, PCWSTR::null(), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size))
    };
    status.is_ok().then(|| from_wide(&text)).filter(|t| !t.is_empty())
}

/// The first two parts of the product version written in a program file.
pub fn product_version(file: &Path) -> Option<(u32, u32)> {
    let file = HSTRING::from(file);
    // SAFETY: the buffer has the size Windows asked for; the answer points into it and is copied before it goes.
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut found, mut length) = (ptr::null_mut(), 0);
        let is_found = VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut found, &mut length).as_bool();
        if !is_found || found.is_null() || (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let info = found.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some((info.dwProductVersionMS >> 16, info.dwProductVersionMS & 0xFFFF))
    }
}

/// A started program with everything it starts itself, so that all of it can be ended.
pub struct ProcessTree {
    process: OwnedHandle,
    job: Option<OwnedHandle>,
}

impl ProcessTree {
    pub fn of(process: BorrowedHandle<'_>) -> std::io::Result<Self> {
        let process = process.try_clone_to_owned()?;
        // SAFETY: the job handle is owned from here on; both handles are open.
        let job = unsafe {
            CreateJobObjectW(None, PCWSTR::null()).ok().map(|job| OwnedHandle::from_raw_handle(job.0)).filter(|job| {
                // Refused when the program has already ended. Then there is nothing to end either.
                AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(process.as_raw_handle())).is_ok()
            })
        };
        Ok(Self { process, job })
    }

    pub fn kill(&self) {
        // SAFETY: the handles are open. Ending something that has ended only gives an error.
        unsafe {
            if let Some(job) = &self.job {
                let _ = TerminateJobObject(HANDLE(job.as_raw_handle()), 1);
            }
            let _ = TerminateProcess(HANDLE(self.process.as_raw_handle()), 1);
        }
    }
}

/// Text as Windows counts it, in UTF-16 units.
pub fn utf16_length(text: &str) -> usize {
    std::ffi::OsStr::new(text).encode_wide().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn knows_which_fonts_are_installed() {
        assert!(has_font("Arial"));
        assert!(!has_font("Fuse No Such Font"));
        assert!(!has_font(""));
        assert!(!has_font(&"a".repeat(32)));
    }

    #[test]
    fn the_hashes_are_the_published_ones() {
        // RFC 4231, case 2, and the usual SHA-256 vector for PBKDF2.
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(hex(&pbkdf2_sha256(b"password", b"salt", 2)), "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43");
        assert_ne!(random::<32>(), random::<32>());
    }

    #[test]
    fn reads_the_version_of_a_program() {
        let explorer = product_version(&windows_folder().join("explorer.exe")).unwrap();
        assert_eq!(explorer.0, 10);
        assert_eq!(product_version(Path::new(r"C:\no such file.exe")), None);
        assert_eq!(class_registration(".txt-no-such-kind"), None);
    }
}
