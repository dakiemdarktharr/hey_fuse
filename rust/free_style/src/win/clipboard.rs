//! Text on the clipboard. Every call opens it for a moment and fails when another program has it open.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{Error, Result, w};

const TEXT: u32 = CF_UNICODETEXT.0 as u32;

/// The open clipboard, closed when dropped.
struct Clipboard {
    /// Windows wants a window as the owner of what is put there. This one shows nothing and lives as long as the opening.
    owner: HWND,
}

impl Clipboard {
    fn open() -> Result<Self> {
        // SAFETY: the class is Windows' own; the window is destroyed by `drop`, on this thread.
        unsafe {
            let (no_style, plain) = (WINDOW_EX_STYLE(0), WINDOW_STYLE(0));
            let owner = CreateWindowExW(no_style, w!("STATIC"), None, plain, 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)?;
            if let Err(e) = OpenClipboard(Some(owner)) {
                let _ = DestroyWindow(owner);
                return Err(e);
            }
            Ok(Self { owner })
        }
    }

    fn text(&self) -> Result<Option<String>> {
        // SAFETY: the clipboard is open and keeps the memory meanwhile; it is read no further than its size.
        unsafe {
            if IsClipboardFormatAvailable(TEXT).is_err() {
                return Ok(None);
            }
            let memory = HGLOBAL(GetClipboardData(TEXT)?.0);
            let start = GlobalLock(memory).cast::<u16>();
            if start.is_null() {
                return Err(Error::from_thread());
            }
            let units = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
            let text = String::from_utf16_lossy(units.split(|unit| *unit == 0).next().unwrap_or_default());
            let _ = GlobalUnlock(memory);
            Ok(Some(text))
        }
    }

    fn set_text(&self, text: &str) -> Result<()> {
        let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
        // SAFETY: the memory is as large as what is copied into it. Windows owns it once it took it; until then it is ours to free.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(units.as_slice()))?;
            let start = GlobalLock(memory).cast::<u16>();
            if start.is_null() {
                let why = Error::from_thread();
                let _ = GlobalFree(Some(memory));
                return Err(why);
            }
            start.copy_from_nonoverlapping(units.as_ptr(), units.len());
            let _ = GlobalUnlock(memory);
            let taken = EmptyClipboard().and_then(|()| SetClipboardData(TEXT, Some(HANDLE(memory.0))));
            if taken.is_err() {
                let _ = GlobalFree(Some(memory));
            }
            taken.map(|_| ())
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: ends what `open` began, on the same thread.
        unsafe {
            let _ = CloseClipboard();
            let _ = DestroyWindow(self.owner);
        }
    }
}

/// None when what was copied is no text.
pub fn text() -> Result<Option<String>> {
    Clipboard::open()?.text()
}

pub fn set_text(text: &str) -> Result<()> {
    Clipboard::open()?.set_text(text)
}

/// Puts `new` there, but only if the text there is still `old`.
pub fn replace_text(old: &str, new: &str) -> Result<()> {
    let clipboard = Clipboard::open()?;
    if clipboard.text()?.as_deref() == Some(old) { clipboard.set_text(new) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use windows::Win32::Foundation::GENERIC_ALL;
    use windows::Win32::System::StationsAndDesktops::{
        CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, GetProcessWindowStation, GetUserObjectInformationW,
        SetProcessWindowStation, SetThreadDesktop, UOI_NAME,
    };
    use windows::core::PCWSTR;

    /// Each window station has a clipboard of its own, and the user's is on "WinSta0". A process can only change stations as a whole, so the
    /// test runs in a new one. Windows gives all nameless stations of a login the same one, so it may hold what an earlier run left.
    const CHILD: &str = "win::clipboard::tests::on_a_clipboard_of_its_own";

    #[test]
    fn text_goes_on_the_clipboard_and_back() {
        let run = Command::new(std::env::current_exe().unwrap()).args([CHILD, "--exact", "--ignored"]).output().unwrap();
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && said.contains("1 passed"), "{said}");
    }

    #[test]
    #[ignore = "run by text_goes_on_the_clipboard_and_back, in a process of its own"]
    fn on_a_clipboard_of_its_own() {
        // SAFETY: the station and desktop stay for as long as the process. Nothing below runs unless both were entered.
        unsafe {
            let station = CreateWindowStationW(PCWSTR::null(), 0, GENERIC_ALL.0, None).unwrap();
            SetProcessWindowStation(station).unwrap();
            let desktop = CreateDesktopW(w!("fuse-test"), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desktop).unwrap();
        }
        assert_ne!(station_name(), "WinSta0", "this is the user's own clipboard");
        set_text("chào 😀\r\nbạn").unwrap();
        assert_eq!(text().unwrap().as_deref(), Some("chào 😀\r\nbạn"));
        replace_text("something else", "not this").unwrap();
        assert_eq!(text().unwrap().as_deref(), Some("chào 😀\r\nbạn"));
        replace_text("chào 😀\r\nbạn", "").unwrap();
        assert_eq!(text().unwrap().as_deref(), Some(""));
        // SAFETY: the clipboard is open.
        unsafe { Clipboard::open().map(|_open| EmptyClipboard()) }.unwrap().unwrap();
        assert_eq!(text().unwrap(), None);
    }

    fn station_name() -> String {
        let mut name = [0u16; 128];
        // SAFETY: the buffer is passed with its size in bytes.
        unsafe {
            let station = HANDLE(GetProcessWindowStation().unwrap().0);
            GetUserObjectInformationW(station, UOI_NAME, Some(name.as_mut_ptr().cast()), size_of_val(&name) as u32, None).unwrap();
        }
        String::from_utf16_lossy(name.split(|unit| *unit == 0).next().unwrap())
    }
}
