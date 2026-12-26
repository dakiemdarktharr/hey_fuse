//! The clipboard, as far as text goes.

use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::Result;

use crate::timing::message_window;

/// Open until dropped. Other programs hold the clipboard for a moment now and then, so it is tried a few times.
pub struct Clipboard(());

impl Clipboard {
    pub fn open() -> Result<Self> {
        let mut tries = 0;
        loop {
            // SAFETY: closed by Drop.
            match unsafe { OpenClipboard(Some(message_window())) } {
                Ok(()) => return Ok(Self(())),
                Err(error) if tries == 5 => return Err(error),
                Err(_) => tries += 1,
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    pub fn clear(&self) -> Result<()> {
        // SAFETY: it is open.
        unsafe { EmptyClipboard() }
    }
    pub fn has(&self, format: u32) -> bool {
        // SAFETY: a plain question.
        unsafe { IsClipboardFormatAvailable(format) }.is_ok()
    }
    pub fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the memory belongs to the clipboard and is only read while it is open and locked.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let at = GlobalLock(memory);
            if at.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(at.cast::<u8>(), GlobalSize(memory)).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        }
    }
    pub fn put(&self, format: u32, bytes: &[u8]) -> Result<()> {
        // SAFETY: the memory is as large as what is copied into it. The clipboard owns it once it has taken it.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
            let at = GlobalLock(memory);
            if at.is_null() {
                let error = windows::core::Error::from_thread();
                let _ = GlobalFree(Some(memory));
                return Err(error);
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            if let Err(error) = SetClipboardData(format, Some(HANDLE(memory.0))) {
                let _ = GlobalFree(Some(memory));
                return Err(error);
            }
            Ok(())
        }
    }
    pub fn text(&self) -> Option<String> {
        let bytes = self.bytes(CF_UNICODETEXT.0 as u32)?;
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect();
        Some(String::from_utf16_lossy(&units))
    }
    pub fn put_text(&self, text: &str) -> Result<()> {
        // Windows' own line ends, for programs that know no others.
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        self.put(CF_UNICODETEXT.0 as u32, &bytes)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: opened by `open`.
        let _ = unsafe { CloseClipboard() };
    }
}
