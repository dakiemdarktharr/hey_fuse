//! What recording and playing share: 16-bit mono sound in buffers that Windows fills or empties.

use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveOutGetErrorTextW};
use windows::core::PSTR;

pub const HEADER_SIZE: u32 = size_of::<WAVEHDR>() as u32;

pub fn mono_16_bit(rate: u32) -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: rate,
        nAvgBytesPerSec: rate * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

/// Samples and the header that tells Windows about them. Both stay at one address, because Windows writes to them.
pub struct Buffer {
    samples: *mut [i16],
    header: *mut WAVEHDR,
}

impl Buffer {
    pub fn new(length: usize) -> Self {
        let samples = Box::into_raw(vec![0i16; length].into_boxed_slice());
        let header = WAVEHDR { lpData: PSTR(samples.cast()), dwBufferLength: (length * 2) as u32, ..Default::default() };
        Self { samples, header: Box::into_raw(Box::new(header)) }
    }

    pub fn header(&self) -> *mut WAVEHDR {
        self.header
    }

    /// Whether Windows has given the buffer back since it was last handed over.
    pub fn is_done(&self) -> bool {
        // SAFETY: the header lives as long as `self`. Windows sets the flag from another thread, so it is read anew each time.
        unsafe { (&raw const (*self.header).dwFlags).read_volatile() & WHDR_DONE != 0 }
    }

    /// How many samples Windows recorded. Meaningful only when done.
    pub fn recorded(&self) -> usize {
        // SAFETY: as in `is_done`.
        unsafe { (&raw const (*self.header).dwBytesRecorded).read_volatile() as usize / 2 }
    }

    /// Call only while Windows does not have the buffer.
    pub fn samples(&mut self) -> &mut [i16] {
        // SAFETY: allocated in `new`, freed in `drop`, and borrowed through `self`.
        unsafe { &mut *self.samples }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: both came from `Box::into_raw`. The owners reset their device first, which makes Windows let go of them.
        unsafe {
            drop(Box::from_raw(self.header));
            drop(Box::from_raw(self.samples));
        }
    }
}

/// `what` was asked of Windows and answered with this code; 0 means it worked.
pub fn checked(code: u32, what: &str) -> Result<(), String> {
    if code == 0 {
        return Ok(());
    }
    let mut text = [0u16; 256];
    // SAFETY: the slice carries its length. The texts of recording errors are the same ones.
    let is_known = unsafe { waveOutGetErrorTextW(code, &mut text) } == 0;
    let text = String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default());
    Err(if is_known { format!("{what} failed: {text}") } else { format!("{what} failed with code {code}.") })
}
