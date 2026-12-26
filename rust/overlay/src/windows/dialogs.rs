//! Windows' own dialogs for a folder or a picture.

use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, PCWSTR, Result};

/// COM on this thread, for as long as this is held. It cannot leave the thread.
pub struct Com(PhantomData<*const ()>);

impl Com {
    pub fn start() -> Result<Self> {
        // SAFETY: ended by the drop, on the same thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: one for each start that succeeded.
        unsafe { CoUninitialize() }
    }
}

pub enum Pick<'a> {
    Folder {
        start: Option<&'a Path>,
    },
    /// The name of the kind of file, and its patterns.
    File {
        kind: &'a str,
        patterns: &'a str,
    },
}

/// None: the user left without choosing. Handles messages until the dialog is closed.
pub fn pick(owner: Option<HWND>, title: Option<&str>, what: Pick) -> Result<Option<PathBuf>> {
    let _com = Com::start()?;
    // SAFETY: every string outlives the call it is given to, and Show runs its own message loop on this thread.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
        if let Some(title) = title {
            dialog.SetTitle(&HSTRING::from(title))?;
        }
        match what {
            Pick::Folder { start } => {
                options |= FOS_PICKFOLDERS;
                // A folder that is gone by now is no reason not to choose another.
                if let Some(start) = start
                    && let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start), None)
                {
                    dialog.SetFolder(&folder)?;
                }
            }
            Pick::File { kind, patterns } => {
                let (kind, patterns) = (HSTRING::from(kind), HSTRING::from(patterns));
                options |= FOS_FILEMUSTEXIST;
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(kind.as_ptr()), pszSpec: PCWSTR(patterns.as_ptr()) }])?;
            }
        }
        dialog.SetOptions(options)?;
        match dialog.Show(owner) {
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(name.to_hstring().to_os_string());
        CoTaskMemFree(Some(name.0 as _));
        Ok(Some(path))
    }
}
