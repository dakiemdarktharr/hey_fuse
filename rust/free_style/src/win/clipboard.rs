//! What is on the clipboard. Every call opens it for a moment and fails when another program has it open.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{Error, PCWSTR, Result, w};

const TEXT: u32 = CF_UNICODETEXT.0 as u32;

/// Formats that tell clipboard managers, Windows' own history and its cloud to leave a copy alone. Password managers set them.
const MARKS: [PCWSTR; 3] =
    [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")];
/// A number of 32 bits. For the last two marks it means no; the first only has to be there.
const NO: [u8; 4] = [0; 4];

/// What was copied, with the marks it had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    /// None for a picture or files.
    pub text: Option<String>,
    /// What each of `MARKS` holds; None for one that is not there.
    marks: [Option<Vec<u8>>; 3],
    /// What each of `other_formats` holds, for those that are there.
    others: Vec<(u32, Vec<u8>)>,
}

impl Copied {
    /// Text that nobody may keep.
    pub fn in_passing(text: &str) -> Self {
        Self { text: Some(text.into()), marks: [(); 3].map(|()| Some(NO.to_vec())), others: vec![] }
    }
    #[cfg(test)]
    pub fn unmarked(text: &str) -> Self {
        Self { text: Some(text.into()), marks: [const { None }; 3], others: vec![] }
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

    fn text(&self) -> Result<Option<String>> {
        let Some(bytes) = self.read(TEXT)? else { return Ok(None) };
        let units: Vec<u16> = bytes.as_chunks().0.iter().copied().map(u16::from_ne_bytes).collect();
        Ok(Some(String::from_utf16_lossy(units.split(|unit| *unit == 0).next().unwrap_or_default())))
    }

    fn copied(&self) -> Result<Option<Copied>> {
        let text = self.text()?;
        let mut others = vec![];
        for number in other_formats()? {
            // An app may be unable to deliver a format it promised. The rest is worth keeping all the same.
            if let Ok(Some(bytes)) = self.read(number)
                && !bytes.is_empty()
            {
                others.push((number, bytes));
            }
        }
        if text.is_none() && others.is_empty() {
            return Ok(None);
        }
        // A mark that cannot be read, or holds no number, still means that somebody wanted the copy left alone.
        let mark = |name| -> Result<Option<Vec<u8>>> {
            let held = self.read(format(name)?).unwrap_or_else(|_| Some(vec![]));
            Ok(held.map(|bytes| if bytes.len() < NO.len() { NO.to_vec() } else { bytes }))
        };
        let [monitors, history, cloud] = MARKS;
        Ok(Some(Copied { text, marks: [mark(monitors)?, mark(history)?, mark(cloud)?], others }))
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

    fn clear(&self) -> Result<()> {
        // SAFETY: the clipboard is open and belongs to `owner`.
        unsafe { EmptyClipboard() }
    }

    fn set(&self, copied: &Copied) -> Result<()> {
        self.clear()?;
        // The marks first, so what was copied is never there without them.
        for (name, mark) in MARKS.into_iter().zip(&copied.marks) {
            if let Some(bytes) = mark {
                self.write(format(name)?, bytes)?;
            }
        }
        if let Some(text) = &copied.text {
            let units = text.encode_utf16().chain([0]);
            self.write(TEXT, &units.flat_map(u16::to_ne_bytes).collect::<Vec<_>>())?;
        }
        for (number, bytes) in &copied.others {
            self.write(*number, bytes)?;
        }
        Ok(())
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

/// Formatting, files and whether they were cut, and pictures. Any app can read these again later, unlike an app's own formats.
fn other_formats() -> Result<[u32; 6]> {
    let (html, rtf) = (format(w!("HTML Format"))?, format(w!("Rich Text Format"))?);
    let (effect, png) = (format(w!("Preferred DropEffect"))?, format(w!("PNG"))?);
    Ok([html, rtf, CF_HDROP.0.into(), effect, png, CF_DIB.0.into()])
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

/// None when nothing was copied, or nothing Fuse can put back.
pub fn copied() -> Result<Option<Copied>> {
    Clipboard::open()?.copied()
}

/// None when what was copied is no text.
pub fn text() -> Result<Option<String>> {
    Clipboard::open()?.text()
}

pub fn set(copied: &Copied) -> Result<()> {
    Clipboard::open()?.set(copied)
}

/// Puts `new` there, or nothing when there is none, but only if the text there is still `old`.
pub fn replace(old: &str, new: Option<&Copied>) -> Result<()> {
    let clipboard = Clipboard::open()?;
    if clipboard.text()?.as_deref() != Some(old) {
        return Ok(());
    }
    match new {
        Some(new) => clipboard.set(new),
        None => clipboard.clear(),
    }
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
        replace("something else", Some(&Copied::unmarked("not this"))).unwrap();
        replace("something else", None).unwrap();
        assert_eq!(copied().unwrap(), Some(plain));

        // The marks go along, each with what it held, and leave with the text they were for.
        let secret = Copied { marks: [Some(vec![0; 4]), None, Some(vec![1, 0, 0, 0])], ..Copied::unmarked("hunter2") };
        replace("chào 😀\r\nbạn", Some(&secret)).unwrap();
        assert_eq!(copied().unwrap(), Some(secret));
        set(&Copied::in_passing("<svg/>")).unwrap();
        for name in MARKS {
            assert_eq!(Clipboard::open().unwrap().read(format(name).unwrap()).unwrap().as_deref(), Some(&NO[..]));
        }
        replace("<svg/>", Some(&Copied::unmarked(""))).unwrap();
        assert_eq!(copied().unwrap(), Some(Copied::unmarked("")));
        replace("", None).unwrap();
        assert_eq!(copied().unwrap(), None);

        // Formatting, files that were cut, and a picture come back as they were.
        let [html, rtf, files, effect, png, bitmap] = other_formats().unwrap();
        let formatted = [(html, b"Version:0.9\r\n<b>ch\xC3\xA0o</b>\0".to_vec()), (rtf, br"{\rtf1\ansi {\b ch\'e0o}}".to_vec())];
        // Where the names start, a place, and that they are in UTF-16.
        let mut names: Vec<u8> = [20_u32, 0, 0, 0, 1].into_iter().flat_map(u32::to_ne_bytes).collect();
        names.extend("C:\\a\\Ảnh 1.png\0C:\\b.txt\0\0".encode_utf16().flat_map(u16::to_ne_bytes));
        let cut = [(files, names), (effect, vec![2, 0, 0, 0])];
        // One pixel of 24 bits.
        let header: Vec<u8> = [40_u32, 1, 1, 1 | (24 << 16), 0, 4, 0, 0, 0, 0].into_iter().flat_map(u32::to_ne_bytes).collect();
        let picture = [(png, vec![137, 80, 78, 71, 5]), (bitmap, [header, vec![1, 2, 3, 0]].concat())];
        for (text, others) in [(Some("chào".into()), formatted), (None, cut), (None, picture)] {
            let theirs = Copied { text, others: others.into(), ..Copied::unmarked("") };
            set(&Copied::in_passing("<svg/>")).unwrap();
            replace("<svg/>", Some(&theirs)).unwrap();
            assert_eq!(copied().unwrap(), Some(theirs));
        }

        // A format its app cannot deliver costs only itself.
        let clipboard = Clipboard::open().unwrap();
        clipboard.set(&Copied::unmarked("theirs")).unwrap();
        // SAFETY: the clipboard is open. Without data this only promises the format, and the window of `clipboard` keeps no promise.
        let _ = unsafe { SetClipboardData(html, None) };
        assert_eq!(clipboard.copied().unwrap(), Some(Copied::unmarked("theirs")));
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
