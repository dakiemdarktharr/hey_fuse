//! Text on the clipboard. Every call opens it for a moment and fails when another program has it open.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{Error, PCWSTR, Result, w};

const TEXT: u32 = CF_UNICODETEXT.0 as u32;

/// Formats that tell clipboard managers, Windows' own history and its cloud to leave a copy alone. Password managers set them.
const MARKS: [PCWSTR; 3] =
    [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")];
/// A number of 32 bits. For the last two marks it means no; the first only has to be there.
const NO: [u8; 4] = [0; 4];

/// Text as it was copied, with the marks it had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub text: String,
    /// What each of `MARKS` holds; None for one that is not there.
    marks: [Option<Vec<u8>>; 3],
}

impl Copied {
    /// Text that nobody may keep.
    pub fn in_passing(text: &str) -> Self {
        Self { text: text.into(), marks: [(); 3].map(|()| Some(NO.to_vec())) }
    }
    #[cfg(test)]
    pub fn unmarked(text: &str) -> Self {
        Self { text: text.into(), marks: [const { None }; 3] }
    }
}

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

    fn copied(&self) -> Result<Option<Copied>> {
        let Some(bytes) = self.read(TEXT)? else { return Ok(None) };
        let units: Vec<u16> = bytes.as_chunks().0.iter().copied().map(u16::from_ne_bytes).collect();
        let text = String::from_utf16_lossy(units.split(|unit| *unit == 0).next().unwrap_or_default());
        // A mark that cannot be read, or holds no number, still means that somebody wanted the copy left alone.
        let mark = |name| -> Result<Option<Vec<u8>>> {
            let held = self.read(format(name)?).unwrap_or_else(|_| Some(vec![]));
            Ok(held.map(|bytes| if bytes.len() < NO.len() { NO.to_vec() } else { bytes }))
        };
        let [monitors, history, cloud] = MARKS;
        Ok(Some(Copied { text, marks: [mark(monitors)?, mark(history)?, mark(cloud)?] }))
    }

    /// None when there is nothing in that format.
    fn read(&self, format: u32) -> Result<Option<Vec<u8>>> {
        // SAFETY: the clipboard is open and keeps the memory meanwhile; it is read no further than its size.
        unsafe {
            if IsClipboardFormatAvailable(format).is_err() {
                return Ok(None);
            }
            let memory = HGLOBAL(GetClipboardData(format)?.0);
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                return Err(Error::from_thread());
            }
            let bytes = std::slice::from_raw_parts(start, GlobalSize(memory)).to_vec();
            let _ = GlobalUnlock(memory);
            Ok(Some(bytes))
        }
    }

    fn set(&self, copied: &Copied) -> Result<()> {
        // SAFETY: the clipboard is open and belongs to `owner`.
        unsafe { EmptyClipboard() }?;
        // The marks first, so the text is never there without them.
        for (name, mark) in MARKS.into_iter().zip(&copied.marks) {
            if let Some(bytes) = mark {
                self.write(format(name)?, bytes)?;
            }
        }
        let units = copied.text.encode_utf16().chain([0]);
        self.write(TEXT, &units.flat_map(u16::to_ne_bytes).collect::<Vec<_>>())
    }

    fn write(&self, format: u32, bytes: &[u8]) -> Result<()> {
        // SAFETY: the memory is as large as what is copied into it. Windows owns it once it took it; until then it is ours to free.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                let why = Error::from_thread();
                let _ = GlobalFree(Some(memory));
                return Err(why);
            }
            start.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(memory);
            let taken = SetClipboardData(format, Some(HANDLE(memory.0)));
            if taken.is_err() {
                let _ = GlobalFree(Some(memory));
            }
            taken.map(|_| ())
        }
    }
}

/// The number Windows gave a format of that name.
fn format(name: PCWSTR) -> Result<u32> {
    // SAFETY: the name ends with a zero.
    match unsafe { RegisterClipboardFormatW(name) } {
        0 => Err(Error::from_thread()),
        number => Ok(number),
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
pub fn copied() -> Result<Option<Copied>> {
    Clipboard::open()?.copied()
}

pub fn set(copied: &Copied) -> Result<()> {
    Clipboard::open()?.set(copied)
}

/// Puts `new` there, but only if the text there is still `old`.
pub fn replace(old: &str, new: &Copied) -> Result<()> {
    let clipboard = Clipboard::open()?;
    if clipboard.copied()?.is_some_and(|now| now.text == old) { clipboard.set(new) } else { Ok(()) }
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
        let plain = Copied::unmarked("chào 😀\r\nbạn");
        set(&plain).unwrap();
        assert_eq!(copied().unwrap(), Some(plain.clone()));
        replace("something else", &Copied::unmarked("not this")).unwrap();
        assert_eq!(copied().unwrap(), Some(plain));

        // The marks go along, each with what it held, and leave with the text they were for.
        let secret = Copied { text: "hunter2".into(), marks: [Some(vec![0; 4]), None, Some(vec![1, 0, 0, 0])] };
        replace("chào 😀\r\nbạn", &secret).unwrap();
        assert_eq!(copied().unwrap(), Some(secret));
        set(&Copied::in_passing("<svg/>")).unwrap();
        for name in MARKS {
            assert_eq!(Clipboard::open().unwrap().read(format(name).unwrap()).unwrap().as_deref(), Some(&NO[..]));
        }
        replace("<svg/>", &Copied::unmarked("")).unwrap();
        assert_eq!(copied().unwrap(), Some(Copied::unmarked("")));
        // SAFETY: the clipboard is open.
        unsafe { Clipboard::open().map(|_open| EmptyClipboard()) }.unwrap().unwrap();
        assert_eq!(copied().unwrap(), None);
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
