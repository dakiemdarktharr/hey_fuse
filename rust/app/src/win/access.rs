//! Who may change Fuse's own program files. The usual folder is the user's alone, but one chosen on another drive can be open to every
//! account on the PC, and whoever changes Fuse.exe there runs as this user the next time Windows starts.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;

use windows::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows::Wdk::Storage::FileSystem::{FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_REPARSE_POINT, NtOpenFile};
use windows::Win32::Foundation::{
    ERROR_SUCCESS, GENERIC_ALL, GENERIC_WRITE, HANDLE, HLOCAL, LocalFree, OBJ_CASE_INSENSITIVE, RtlNtStatusToDosError, UNICODE_STRING,
    WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetSecurityInfo,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner,
    GetTokenInformation, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SetKernelObjectSecurity, TOKEN_QUERY, TOKEN_USER, TokenUser, UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_APPEND_DATA, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_DELETE_CHILD, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_DATA, FileAttributeTagInfo, GetFileInformationByHandleEx,
    READ_CONTROL, WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::IO::IO_STATUS_BLOCK;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{BOOL, HSTRING, PWSTR};

const ACCESS_ALLOWED: u8 = 0;
/// The plain one, and those for objects, for callbacks and for both.
const ACCESS_DENIED: [u8; 4] = [1, 6, 10, 12];

/// Who may change Fuse besides the user: Windows, administrators, Windows' own installer, and whoever made or owns a file, which only
/// those can have done.
const TRUSTED: [&str; 5] =
    ["S-1-5-18", "S-1-5-32-544", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464", "S-1-3-0", "S-1-3-4"];

/// What lets someone put other files in the place of Fuse's, or give themselves the right to.
const CHANGES: u32 =
    FILE_WRITE_DATA.0 | FILE_APPEND_DATA.0 | FILE_DELETE_CHILD.0 | DELETE.0 | WRITE_DAC.0 | WRITE_OWNER.0 | GENERIC_ALL.0 | GENERIC_WRITE.0;

/// Sandboxed apps. Windows asks for the rights of the account they run as too, so such an entry lets no other account in.
const SANDBOXED: &str = "S-1-15-";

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

/// One file or folder, held open: what is asked and changed is what was looked at, also when something else takes its place meanwhile.
struct Item {
    handle: OwnedHandle,
    is_link: bool,
}

impl Item {
    /// `rights` besides reading who may do what. A link is opened itself and not followed, unless it is the install folder: that one the
    /// user chose.
    fn open(path: &Path, rights: u32, is_install_folder: bool) -> io::Result<Self> {
        let itself = if is_install_folder { Default::default() } else { FILE_OPEN_REPARSE_POINT };
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let full = std::path::absolute(path)?.to_string_lossy().into_owned();
        let kernel = match (full.strip_prefix(r"\\?\"), full.strip_prefix(r"\\")) {
            (Some(rest), _) => format!(r"\??\{rest}"),
            (_, Some(server)) => format!(r"\??\UNC\{server}"),
            _ => format!(r"\??\{full}"),
        };
        let mut name: Vec<u16> = kernel.encode_utf16().collect();
        let length = u16::try_from(name.len() * 2).map_err(|_| io::ErrorKind::InvalidFilename)?;
        let name = UNICODE_STRING { Length: length, MaximumLength: length, Buffer: PWSTR(name.as_mut_ptr()) };
        let what = OBJECT_ATTRIBUTES {
            Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
            ObjectName: &name,
            Attributes: OBJ_CASE_INSENSITIVE,
            ..Default::default()
        };
        let (mut handle, mut done) = (HANDLE::default(), IO_STATUS_BLOCK::default());
        let mut about = FILE_ATTRIBUTE_TAG_INFO::default();
        // Not CreateFileW: it always asks to wait on the file too, which rules that shut everyone out do not leave even to the owner.
        // SAFETY: the name and all that points at it live through the call; the handle is a new one that only the OwnedHandle closes; the
        // structure is valid for writes and its size is given.
        unsafe {
            let options = (FILE_OPEN_FOR_BACKUP_INTENT | itself).0;
            let opened = NtOpenFile(&mut handle, rights | FILE_READ_ATTRIBUTES.0, &what, &mut done, share.0, options);
            if opened.is_err() {
                return Err(io::Error::from_raw_os_error(RtlNtStatusToDosError(opened) as i32));
            }
            let owned = OwnedHandle::from_raw_handle(handle.0);
            let size = size_of_val(&about) as u32;
            GetFileInformationByHandleEx(handle, FileAttributeTagInfo, (&raw mut about).cast(), size)?;
            let is_link = !is_install_folder && about.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0;
            Ok(Self { handle: owned, is_link })
        }
    }

    /// To change it. Fails for a link.
    fn to_change(path: &Path, rights: u32, is_install_folder: bool) -> io::Result<Self> {
        let item = Self::open(path, rights, is_install_folder)?;
        if item.is_link { Err(leads_away(path)) } else { Ok(item) }
    }

    fn raw(&self) -> HANDLE {
        HANDLE(self.handle.as_raw_handle())
    }
}

/// Not deleted: it may be the user's own, such as models kept on another drive.
fn leads_away(link: &Path) -> io::Error {
    let name = link.file_name().unwrap_or_default().to_string_lossy();
    io::Error::other(format!("Fuse can't lock its folder: \"{name}\" in it leads to another place. Remove it, then try again."))
}

/// Whether someone else can change the folder or anything in it.
pub fn is_open_to_others(folder: &Path) -> io::Result<bool> {
    let me = user_sid()?;
    // Fuse puts no links in there, and what one leads to may be anyone's.
    let answer = walk(folder, &mut |item, is_link| match if is_link { Ok(true) } else { is_open(item, &me, item == folder) } {
        // Gone since it was listed, as during an update. The folder itself has to be there.
        Err(e) if e.kind() == io::ErrorKind::NotFound && item != folder => Ok(false),
        open => open,
    });
    match answer {
        // Not even to be read by this user, so someone else decides about it.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(true),
        answer => answer,
    }
}

/// Visits the folder and then all in it, each before what it holds, until `visit` says true. Links are not followed.
fn walk(folder: &Path, visit: &mut dyn FnMut(&Path, bool) -> io::Result<bool>) -> io::Result<bool> {
    if visit(folder, false)? {
        return Ok(true);
    }
    let mut to_open = vec![folder.to_owned()];
    while let Some(next) = to_open.pop() {
        for item in std::fs::read_dir(next)? {
            let (path, kind) = item.and_then(|item| Ok((item.path(), item.file_type()?)))?;
            if visit(&path, kind.is_symlink())? {
                return Ok(true);
            }
            if kind.is_dir() {
                to_open.push(path);
            }
        }
    }
    Ok(false)
}

fn is_open(item: &Path, me: &str, is_install_folder: bool) -> io::Result<bool> {
    let item = Item::open(item, READ_CONTROL.0, is_install_folder)?;
    if item.is_link {
        return Ok(true);
    }
    let (mut acl, mut owner, mut descriptor) = (std::ptr::null_mut::<ACL>(), PSID::default(), PSECURITY_DESCRIPTOR::default());
    let is_trusted = |who: &str| who == me || TRUSTED.contains(&who) || who.starts_with(SANDBOXED);
    let what = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    // SAFETY: the pointers are valid for writes; the owner and the list lie inside the descriptor, which is freed at the end.
    unsafe {
        let read = GetSecurityInfo(item.raw(), SE_FILE_OBJECT, what, Some(&mut owner), None, Some(&mut acl), None, Some(&mut descriptor));
        let _free = Local(descriptor.0);
        checked(read)?;
        // An owner may always change who may do what.
        if !is_trusted(&text_of(owner)?) {
            return Ok(true);
        }
        // No list at all lets everyone do everything.
        let Some(list) = acl.as_ref() else { return Ok(true) };
        for i in 0..u32::from(list.AceCount) {
            let mut entry = std::ptr::null_mut();
            GetAce(acl, i, &mut entry)?;
            match (*entry.cast::<ACE_HEADER>()).AceType {
                ACCESS_ALLOWED => {}
                kind if ACCESS_DENIED.contains(&kind) => continue,
                // Unusual here, and nothing Fuse can read as safe.
                _ => return Ok(true),
            }
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
            let who = PSID((&raw mut (*entry).SidStart).cast());
            if (*entry).Mask & CHANGES != 0 && !is_trusted(&text_of(who)?) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Leaves the folder and all in it to this user, administrators and Windows.
pub fn keep_to_user(folder: &Path) -> io::Result<()> {
    let me = user_sid()?;
    let only = format!("D:P(A;OICI;FA;;;{me})(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)");
    apply(folder, &only, true)?;
    // What is still open has rules of its own, or another owner.
    walk(folder, &mut |item, is_link| {
        if is_link {
            return Err(leads_away(item));
        }
        let can_list = !item.is_dir() || std::fs::read_dir(item).is_ok();
        if can_list && matches!(is_open(item, &me, item == folder), Ok(false)) {
            return Ok(false);
        }
        if item == folder {
            own(item, &me, true)?;
            // Again: until now the owner before could still undo it.
            apply(item, &only, true)?;
            return if is_open(item, &me, true)? { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(false) };
        }
        // An owner without rights may change the rules but not the owner; someone given only the owner's place, the other way round.
        let _ = close(item, &me);
        own(item, &me, false)?;
        // Again: until now the owner before could still undo it.
        close(item, &me)?;
        apply(item, "D:", false)?;
        // Nobody else can turn it into a link any more, and one that it is by now counts as open.
        if is_open(item, &me, false)? { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(false) }
    })?;
    Ok(())
}

fn own(item: &Path, sid: &str, is_install_folder: bool) -> io::Result<()> {
    let item = Item::to_change(item, WRITE_OWNER.0, is_install_folder)?;
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let (mut owner, mut is_default) = (PSID::default(), BOOL::default());
    // SAFETY: every pointer is valid for writes; the owner lies inside the descriptor, which lives until the end.
    unsafe {
        let sddl = HSTRING::from(format!("O:{sid}"));
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)?;
        let _free = Local(descriptor.0);
        GetSecurityDescriptorOwner(descriptor, &mut owner, &mut is_default)?;
        checked(SetSecurityInfo(item.raw(), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, Some(owner), None, None, None))
    }
}

/// Leaves this one item to this user, administrators and Windows, and nothing in it: [`apply`] has to list a folder, which its rules may
/// not allow before this.
fn close(item: &Path, me: &str) -> io::Result<()> {
    let item = Item::to_change(item, WRITE_DAC.0, false)?;
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the pointer is valid for writes, and the descriptor lives until the end.
    unsafe {
        let sddl = HSTRING::from(format!("D:P(A;;FA;;;{me})(A;;FA;;;BA)(A;;FA;;;SY)"));
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)?;
        let _free = Local(descriptor.0);
        SetKernelObjectSecurity(item.raw(), DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, descriptor)?;
    }
    Ok(())
}

/// Replaces who may do what with the rules written in `sddl`, for the folder and all that takes its rules from it. Those of the folder
/// around it are added, unless the rules are protected ("D:P").
fn apply(item: &Path, sddl: &str, is_install_folder: bool) -> io::Result<()> {
    let item = Item::to_change(item, READ_CONTROL.0 | WRITE_DAC.0, is_install_folder)?;
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let (mut is_there, mut is_default, mut acl) = (BOOL::default(), BOOL::default(), std::ptr::null_mut::<ACL>());
    // SAFETY: every pointer is valid for writes; the list lies inside the descriptor, which lives until the end.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(sddl), SDDL_REVISION_1, &mut descriptor, None)?;
        let _free = Local(descriptor.0);
        GetSecurityDescriptorDacl(descriptor, &mut is_there, &mut acl, &mut is_default)?;
        let is_alone = sddl.starts_with("D:P");
        let around = if is_alone { PROTECTED_DACL_SECURITY_INFORMATION } else { UNPROTECTED_DACL_SECURITY_INFORMATION };
        let what = DACL_SECURITY_INFORMATION | around;
        checked(SetSecurityInfo(item.raw(), SE_FILE_OBJECT, what, None, None, Some(acl), None))
    }
}

/// Rules for something other than a file: this user may do everything with it. What a Fuse that runs as administrator makes is otherwise
/// only for administrators, and the same user's normal Fuse is none.
pub(super) struct ForUser(Local);

impl ForUser {
    /// `rights` are all there are for that kind of thing.
    pub(super) fn new(rights: u32) -> io::Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let sddl = HSTRING::from(format!("D:(A;;0x{rights:x};;;{})", user_sid()?));
        // SAFETY: the string outlives the call and the pointer is valid for writes.
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None) }?;
        Ok(Self(Local(descriptor.0)))
    }

    /// Valid for as long as this lives.
    pub(super) fn descriptor(&self) -> *mut c_void {
        self.0.0
    }
}

pub(super) fn user_sid() -> io::Result<String> {
    let mut token = HANDLE::default();
    // Room for the longest there is, lined up for the structure at its start.
    let mut user = [0u64; 32];
    let mut size = 0;
    // SAFETY: every pointer is valid for writes and the buffer's length is given.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let _close = OwnedHandle::from_raw_handle(token.0);
        GetTokenInformation(token, TokenUser, Some(user.as_mut_ptr().cast()), size_of_val(&user) as u32, &mut size)?;
        text_of((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

/// # Safety
/// `sid` points to a whole one.
unsafe fn text_of(sid: PSID) -> io::Result<String> {
    let mut text = PWSTR::null();
    // SAFETY: `text` is valid for writes, and what Windows allocated is freed after copying.
    unsafe {
        ConvertSidToStringSidW(sid, &mut text)?;
        let _free = Local(text.0.cast());
        Ok(String::from_utf16_lossy(text.as_wide()))
    }
}

/// Who is let do what with something other than a file.
#[cfg(test)]
pub(super) fn allowed(handle: HANDLE) -> io::Result<Vec<(String, u32)>> {
    use windows::Win32::Security::Authorization::SE_KERNEL_OBJECT;
    let (mut acl, mut descriptor) = (std::ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
    let mut found = vec![];
    // SAFETY: the pointers are valid for writes; the list lies inside the descriptor, which is freed at the end.
    unsafe {
        let what = DACL_SECURITY_INFORMATION;
        let read = GetSecurityInfo(handle, SE_KERNEL_OBJECT, what, None, None, Some(&mut acl), None, Some(&mut descriptor));
        let _free = Local(descriptor.0);
        checked(read)?;
        let Some(list) = acl.as_ref() else { return Ok(found) };
        for i in 0..u32::from(list.AceCount) {
            let mut entry = std::ptr::null_mut();
            GetAce(acl, i, &mut entry)?;
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
            if (*entry).Header.AceType == ACCESS_ALLOWED {
                found.push((text_of(PSID((&raw mut (*entry).SidStart).cast()))?, (*entry).Mask));
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    #[test]
    fn a_folder_every_account_can_change_is_found_and_closed_with_the_files_in_it() {
        let folder = TempFolder::new();
        let (file, me) = (folder.join("Fuse.exe"), user_sid().unwrap());
        std::fs::write(&file, "program").unwrap();
        // Modify, for whoever is signed in.
        apply(folder.path(), &format!("D:(A;OICI;FA;;;{})(A;OICI;0x1301bf;;;AU)", me), true).unwrap();
        assert!(is_open_to_others(folder.path()).unwrap() && is_open(&file, &me, false).unwrap());

        keep_to_user(folder.path()).unwrap();
        assert!(!is_open_to_others(folder.path()).unwrap() && !is_open(&file, &me, false).unwrap());
        std::fs::write(&file, "still mine").unwrap();
        assert!(is_open_to_others(&folder.join("missing")).is_err());
    }

    #[test]
    fn a_file_with_rules_of_its_own_is_found_and_closed_too() {
        let folder = TempFolder::new();
        let file = folder.join("current").join("Fuse.exe");
        std::fs::create_dir(folder.join("current")).unwrap();
        std::fs::write(&file, "program").unwrap();
        keep_to_user(folder.path()).unwrap();
        assert!(!is_open_to_others(folder.path()).unwrap());
        apply(&file, "D:P(A;;FA;;;WD)", false).unwrap();
        assert!(is_open_to_others(folder.path()).unwrap());

        keep_to_user(folder.path()).unwrap();
        assert!(!is_open_to_others(folder.path()).unwrap());
        std::fs::write(&file, "still mine").unwrap();
    }

    #[test]
    fn a_link_in_the_folder_is_open_and_said_but_not_deleted() {
        let (folder, elsewhere) = (TempFolder::new(), TempFolder::new());
        let link = folder.join("models");
        let made = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(&link).arg(elsewhere.path()).output().unwrap();
        assert!(made.status.success());
        assert!(is_open_to_others(folder.path()).unwrap());
        assert!(keep_to_user(folder.path()).unwrap_err().to_string().contains("\"models\""));
        assert!(link.exists());
        // Also when it takes a file's place only after that was looked at: what it leads to stays as it was.
        let me = user_sid().unwrap();
        let before = is_open(elsewhere.path(), &me, false).unwrap();
        assert!(is_open(&link, &me, false).unwrap());
        assert!(apply(&link, "D:P(A;;FA;;;WD)", false).is_err() && close(&link, &me).is_err() && own(&link, &me, false).is_err());
        assert_eq!(is_open(elsewhere.path(), &me, false).unwrap(), before);
        // One that leads nowhere now may lead somewhere later.
        std::fs::remove_dir(elsewhere.path()).unwrap();
        assert!(is_open_to_others(folder.path()).unwrap());
        std::fs::remove_dir(&link).unwrap();
        keep_to_user(folder.path()).unwrap();
        assert!(!is_open_to_others(folder.path()).unwrap());
    }

    #[test]
    fn what_this_user_cannot_read_counts_as_open_and_can_be_closed() {
        let folder = TempFolder::new();
        let inner = folder.join("current");
        std::fs::create_dir(&inner).unwrap();
        std::fs::write(inner.join("Fuse.exe"), "program").unwrap();
        keep_to_user(folder.path()).unwrap();
        // The owner may still change the rules, and nobody may read.
        apply(&inner, "D:P(D;;0x1;;;WD)", false).unwrap();
        assert!(is_open_to_others(folder.path()).unwrap());
        keep_to_user(folder.path()).unwrap();
        assert!(!is_open_to_others(folder.path()).unwrap());
    }

    #[test]
    fn one_other_account_that_can_change_the_folder_is_enough() {
        let folder = TempFolder::new();
        let me = user_sid().unwrap();
        let is_open = |others: &str| {
            apply(folder.path(), &format!("D:P(A;OICI;FA;;;{me})(A;OICI;FA;;;BA)(A;OICI;FA;;;SY){others}"), true).unwrap();
            is_open_to_others(folder.path()).unwrap()
        };
        // Someone else's account, guests, those signed in here, everyone for new files only, and an entry with a condition.
        let open = [
            "(A;OICI;0x1301bf;;;S-1-5-21-1-2-3-1001)",
            "(A;;FA;;;BG)",
            "(A;;0x2;;;IU)",
            "(A;OICIIO;GA;;;WD)",
            "(XA;;FA;;;WD;(Member_of {SID(BA)}))",
        ];
        for others in open {
            assert!(is_open(others), "{others}");
        }
        // Reading, being refused, and what new files give to whoever made them.
        for others in ["", "(A;OICI;0x1200a9;;;BU)", "(D;;FA;;;BG)", "(A;OICIIO;GA;;;CO)", "(A;OICI;FA;;;AC)", "(A;;FA;;;S-1-15-3-1-2)"] {
            assert!(!is_open(others), "{others}");
        }
    }
}
