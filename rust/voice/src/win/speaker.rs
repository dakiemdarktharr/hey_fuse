use std::sync::Arc;

use fuse_contracts::{Cancel, Fail, Outcome};
use windows::Win32::Media::Audio::{
    CALLBACK_EVENT, HWAVEOUT, WAVE_MAPPER, waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
    waveOutWrite,
};

use super::Event;
use super::wave::{self, Buffer, HEADER_SIZE, checked};

/// Buffers of 50 ms, two at a time: short enough that a lost device is noticed at once.
const BUFFERS: usize = 2;
const BUFFERS_PER_SECOND: usize = 20;

/// Plays on the user's default speaker. Returns when the samples have played; cancelling stops the sound at once.
pub fn play(samples: &[f32], rate: u32, cancel: &Cancel) -> Outcome<()> {
    cancel.check()?;
    let wake = Arc::new(Event::new().map_err(|e| failed(e.message()))?);
    let _on_cancel = {
        let wake = wake.clone();
        cancel.on_cancel(move || wake.set())
    };
    Playing::open(rate, &wake).and_then(|mut playing| playing.run(samples, &wake, cancel)).map_err(failed)?;
    cancel.check()
}

fn failed(why: String) -> Fail {
    Fail::new("Could not play a sound. Check your speakers or headphones.", why)
}

struct Playing {
    device: HWAVEOUT,
    buffers: Vec<Buffer>,
}

impl Playing {
    fn open(rate: u32, wake: &Event) -> Result<Self, String> {
        let mut device = HWAVEOUT::default();
        let format = wave::mono_16_bit(rate);
        let wake = Some(wake.0.0 as usize);
        // SAFETY: both pointers are valid for the call. The caller keeps the event until after `self` is dropped.
        checked(unsafe { waveOutOpen(Some(&mut device), WAVE_MAPPER, &format, wake, None, CALLBACK_EVENT) }, "waveOutOpen")?;
        let mut playing = Self { device, buffers: vec![] };
        for _ in 0..BUFFERS {
            playing.buffers.push(Buffer::new(rate as usize / BUFFERS_PER_SECOND));
            // SAFETY: the device is open, and the header stays where it is until `drop` has taken it back.
            checked(
                unsafe { waveOutPrepareHeader(device, playing.buffers[playing.buffers.len() - 1].header(), HEADER_SIZE) },
                "waveOutPrepareHeader",
            )?;
        }
        Ok(playing)
    }

    fn run(&mut self, samples: &[f32], wake: &Event, cancel: &Cancel) -> Result<(), String> {
        let mut chunks = samples.chunks((self.buffers[0].samples().len()).max(1));
        let mut is_queued = [false; BUFFERS];
        loop {
            for (buffer, is_queued) in self.buffers.iter_mut().zip(&mut is_queued) {
                if *is_queued && !buffer.is_done() {
                    continue;
                }
                *is_queued = false;
                let Some(chunk) = chunks.next() else { continue };
                // The last buffer ends in silence.
                let sound = chunk.iter().map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).chain(std::iter::repeat(0));
                buffer.samples().iter_mut().zip(sound).for_each(|(to, from)| *to = from);
                // SAFETY: prepared in `open`, and Windows does not have it.
                checked(unsafe { waveOutWrite(self.device, buffer.header(), HEADER_SIZE) }, "waveOutWrite")?;
                *is_queued = true;
            }
            if cancel.is_cancelled() || is_queued == [false; BUFFERS] {
                return Ok(());
            }
            wake.wait().map_err(|e| e.message())?;
        }
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        // SAFETY: the reset silences the device and makes Windows give every buffer back, so they can be freed once it is closed.
        unsafe {
            waveOutReset(self.device);
            for buffer in &self.buffers {
                waveOutUnprepareHeader(self.device, buffer.header(), HEADER_SIZE);
            }
            waveOutClose(self.device);
        }
    }
}
