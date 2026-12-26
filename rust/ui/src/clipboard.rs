//! The clipboard: text, files copied in Explorer, and pictures.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::core::{Result, w};

use crate::paint::Image;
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
    pub fn has_text(&self) -> bool {
        self.has(CF_UNICODETEXT.0 as u32)
    }
    /// Files copied in Explorer. None when there are none of that kind there.
    pub fn files(&self) -> Option<Vec<PathBuf>> {
        file_list(&self.bytes(CF_HDROP.0 as u32)?)
    }
    /// A copied picture. None when there is none, or it cannot be read.
    pub fn picture(&self) -> Option<Image> {
        // SAFETY: a plain call with a constant name.
        let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        // The programs that offer a PNG keep the see-through parts only in there.
        let from_png = self.bytes(png).and_then(|file| Image::decode(&file, None).ok());
        from_png.or_else(|| Image::decode(&bitmap_file(&self.bytes(CF_DIB.0 as u32)?)?, None).ok())
    }
    /// As a PNG for the programs that know it, and as the plain bitmap all of them do, on white: that one has no see-through parts.
    pub fn put_picture(&self, picture: &Image) -> Result<()> {
        // SAFETY: a plain call with a constant name.
        let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        self.put(png, &picture.encode_png()?)?;
        self.put(CF_DIB.0 as u32, &bitmap(picture))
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

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// The names in a DROPFILES block: how far in they start, 12 bytes about where the mouse was, whether they are UTF-16, and then the names,
/// each closed by a zero and all of them by one more.
fn file_list(block: &[u8]) -> Option<Vec<PathBuf>> {
    let names = block.get(u32_at(block, 0)? as usize..)?;
    if u32_at(block, 16)? == 0 {
        // Only programs from before Windows NT write the other kind.
        return None;
    }
    let units: Vec<u16> = names.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    Some(units.split(|u| *u == 0).take_while(|n| !n.is_empty()).map(|n| OsString::from_wide(n).into()).collect())
}

/// 32 bits a pixel, the lowest row first.
fn bitmap(picture: &Image) -> Vec<u8> {
    let (width, height) = (picture.width(), picture.height());
    let mut dib = Vec::with_capacity(40 + picture.pixels().len());
    for part in [40, width, height, 1 | 32 << 16, 0, picture.pixels().len() as u32, 0, 0, 0, 0] {
        dib.extend(part.to_le_bytes());
    }
    for row in picture.pixels().chunks_exact(width as usize * 4).rev() {
        // The colours are already multiplied by how solid they are, so white fills up the rest.
        dib.extend(
            row.as_chunks::<4>().0.iter().flat_map(|[b, g, r, a]| [b, g, r].map(|c| c.saturating_add(255 - a)).into_iter().chain([255])),
        );
    }
    dib
}

/// The same bitmap as a .bmp file, which only adds 14 bytes in front that say where the pixels start.
fn bitmap_file(dib: &[u8]) -> Option<Vec<u8>> {
    let header = u32_at(dib, 0)?;
    let (bits, packing, used) = (u32_at(dib, 12)? >> 16, u32_at(dib, 16)?, u32_at(dib, 32)?);
    const OLD_HEADER: u32 = 40;
    const BITFIELDS: u32 = 3;
    let masks = if header == OLD_HEADER && packing == BITFIELDS { 12 } else { 0 };
    let colors = if used == 0 && bits <= 8 { 1u32.checked_shl(bits)? } else { used };
    let start = colors.checked_mul(4)?.checked_add(14 + masks)?.checked_add(header)?;
    let mut file = b"BM".to_vec();
    file.extend((dib.len() as u32 + 14).to_le_bytes());
    file.extend([0; 4]);
    file.extend(start.to_le_bytes());
    file.extend(dib);
    Some(file)
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: opened by `open`.
        let _ = unsafe { CloseClipboard() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_files_are_read_and_nonsense_is_not() {
        let mut block = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
        block.extend("C:\\a b.png\0D:\\ảnh.jpg\0\0".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(file_list(&block).unwrap(), [PathBuf::from("C:\\a b.png"), PathBuf::from("D:\\ảnh.jpg")]);
        assert_eq!(file_list(&block[..10]), None);
        block[0] = 255;
        assert_eq!(file_list(&block), None);
    }

    #[test]
    fn a_copied_bitmap_becomes_the_picture_it_is() {
        // Two rows of two pixels, the lowest first, in plain BGRX.
        let mut dib = vec![];
        for v in [40u32, 2, 2, 1 | 32 << 16, 0, 16, 0, 0, 0, 0] {
            dib.extend(v.to_le_bytes());
        }
        dib.extend([1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0, 10, 11, 12, 0]);
        let read = |dib: &[u8]| Image::decode(&bitmap_file(dib).unwrap(), None).unwrap();
        let picture = read(&dib);
        assert_eq!((picture.width(), picture.height()), (2, 2));
        assert_eq!(picture.pixels(), [7, 8, 9, 255, 10, 11, 12, 255, 1, 2, 3, 255, 4, 5, 6, 255]);
        // The same with its colours named by masks, as screenshots often are.
        dib[16] = 3;
        let masks: Vec<u8> = [0xFF_0000u32, 0xFF00, 0xFF].iter().flat_map(|m| m.to_le_bytes()).collect();
        dib.splice(40..40, masks);
        assert_eq!(read(&dib).pixels()[..4], [7, 8, 9, 255]);
        assert!(bitmap_file(&dib[..20]).is_none());
    }

    #[test]
    fn a_picture_is_put_there_on_white_and_the_right_way_up() {
        // Solid, see-through and half; then a second row.
        let picture = Image::new(3, 2, vec![1, 2, 3, 255, 0, 0, 0, 0, 10, 20, 30, 128, 4, 5, 6, 255, 4, 5, 6, 255, 4, 5, 6, 255]);
        let read = Image::decode(&bitmap_file(&bitmap(&picture)).unwrap(), None).unwrap();
        assert_eq!((read.width(), read.height()), (3, 2));
        assert_eq!(read.pixels()[..16], [1, 2, 3, 255, 255, 255, 255, 255, 137, 147, 157, 255, 4, 5, 6, 255]);
    }
}
