//! Who may change Fuse's own program files. The usual folder is the user's alone, but one chosen on another drive can be open to every
//! account on the PC, and whoever changes Fuse.exe there runs as this user the next time Windows starts.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;

use windows::Win32::Foundation::{ERROR_SUCCESS, GENERIC_ALL, GENERIC_WRITE, HANDLE, HLOCAL, LocalFree, WIN32_ERROR};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorDacl, GetTokenInformation, IsWellKnownSid,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, TOKEN_QUERY, TOKEN_USER, TokenUser, WinAuthenticatedUserSid,
    WinBuiltinUsersSid, WinWorldSid,
};
use windows::Win32::Storage::FileSystem::{DELETE, FILE_APPEND_DATA, FILE_DELETE_CHILD, FILE_WRITE_DATA, WRITE_DAC, WRITE_OWNER};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{BOOL, HSTRING, PWSTR};

const ACCESS_ALLOWED: u8 = 0;

/// What lets someone put other files in the place of Fuse's, or give themselves the right to.
const CHANGES: u32 =
    FILE_WRITE_DATA.0 | FILE_APPEND_DATA.0 | FILE_DELETE_CHILD.0 | DELETE.0 | WRITE_DAC.0 | WRITE_OWNER.0 | GENERIC_ALL.0 | GENERIC_WRITE.0;

/// Memory Windows gave us to free.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: from a function that says to free it this way, and freed only here. Null is fine.
        unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

fn checked(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(code.0 as i32)) }
}

pub fn is_open_to_others(folder: &Path) -> io::Result<bool> {
    let (mut acl, mut descriptor) = (std::ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
    let name = HSTRING::from(folder);
    // SAFETY: both pointers are valid for writes; the list lies inside the descriptor, which is freed at the end.
    unsafe {
        let read =
            GetNamedSecurityInfoW(&name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(&mut acl), None, &mut descriptor);
        let _free = Local(descriptor.0);
        checked(read)?;
        // No list at all lets everyone do everything.
        let Some(list) = acl.as_ref() else { return Ok(true) };
        for i in 0..u32::from(list.AceCount) {
            let mut entry = std::ptr::null_mut();
            GetAce(acl, i, &mut entry)?;
            if (*entry.cast::<ACE_HEADER>()).AceType != ACCESS_ALLOWED {
                continue;
            }
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
            let who = PSID((&raw mut (*entry).SidStart).cast());
            let everyone = [WinWorldSid, WinAuthenticatedUserSid, WinBuiltinUsersSid];
            if (*entry).Mask & CHANGES != 0 && everyone.iter().any(|kind| IsWellKnownSid(who, *kind).as_bool()) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Leaves the folder and all in it to this user, administrators and Windows.
pub fn keep_to_user(folder: &Path) -> io::Result<()> {
    apply(folder, &format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)", user_sid()?))
}

/// Replaces who may do what with the rules written in `sddl`, for the folder and all that takes its rules from it.
fn apply(folder: &Path, sddl: &str) -> io::Result<()> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let (mut is_there, mut is_default, mut acl) = (BOOL::default(), BOOL::default(), std::ptr::null_mut::<ACL>());
    // SAFETY: every pointer is valid for writes; the list lies inside the descriptor, which lives until the end.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(sddl), SDDL_REVISION_1, &mut descriptor, None)?;
        let _free = Local(descriptor.0);
        GetSecurityDescriptorDacl(descriptor, &mut is_there, &mut acl, &mut is_default)?;
        let what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
        checked(SetNamedSecurityInfoW(&HSTRING::from(folder), SE_FILE_OBJECT, what, None, None, Some(acl), None))
    }
}

fn user_sid() -> io::Result<String> {
    let mut token = HANDLE::default();
    // Room for the longest there is, lined up for the structure at its start.
    let mut user = [0u64; 32];
    let (mut size, mut text) = (0, PWSTR::null());
    // SAFETY: every pointer is valid for writes and the buffer's length is given; what Windows allocated is freed.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let _close = OwnedHandle::from_raw_handle(token.0);
        GetTokenInformation(token, TokenUser, Some(user.as_mut_ptr().cast()), size_of_val(&user) as u32, &mut size)?;
        ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let _free = Local(text.0.cast());
        Ok(String::from_utf16_lossy(text.as_wide()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    #[test]
    fn a_folder_every_account_can_change_is_found_and_closed_with_the_files_in_it() {
        let folder = TempFolder::new();
        let file = folder.join("Fuse.exe");
        std::fs::write(&file, "program").unwrap();
        // Modify, for whoever is signed in.
        apply(folder.path(), &format!("D:(A;OICI;FA;;;{})(A;OICI;0x1301bf;;;AU)", user_sid().unwrap())).unwrap();
        assert!(is_open_to_others(folder.path()).unwrap() && is_open_to_others(&file).unwrap());

        keep_to_user(folder.path()).unwrap();
        assert!(!is_open_to_others(folder.path()).unwrap() && !is_open_to_others(&file).unwrap());
        std::fs::write(&file, "still mine").unwrap();
        assert!(is_open_to_others(&folder.join("missing")).is_err());
    }
}
