//! The WAV files built into Fuse, played through Windows without waiting. Sounds overlap, as when a review arrives and the island grows
//! into it a moment later; each new one does not cut the last. Each is checked when Fuse starts: an unreadable one is named, never
//! skipped quietly.

use std::sync::Arc;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use super::{SOUNDS, SoundId, SoundPlayer};

fn built_in(id: SoundId) -> (&'static str, &'static [u8]) {
    macro_rules! file {
        ($name:literal) => {
            ($name, include_bytes!(concat!("../../sounds/", $name, ".wav")))
        };
    }
    match id {
        SoundId::IslandPeek => file!("island_peek"),
        SoundId::IslandOpen => file!("island_open"),
        SoundId::IslandExpand => file!("island_expand"),
        SoundId::IslandClose => file!("island_close"),
        SoundId::SummonHold => file!("summon_hold"),
        SoundId::MenuKey => file!("menu_key"),
        SoundId::AnalyzeDone => file!("analyze_done"),
        SoundId::ChatSend => file!("chat_send"),
        SoundId::ChatReply => file!("chat_reply"),
    }
}

/// 16-bit samples and how they are to be played.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pcm<'a> {
    channels: u16,
    rate: u32,
    samples: &'a [u8],
}

fn read(file: &[u8]) -> Result<Pcm<'_>, String> {
    let word = |at: &[u8]| u16::from_le_bytes([at[0], at[1]]);
    let long = |at: &[u8]| u32::from_le_bytes([at[0], at[1], at[2], at[3]]);
    if file.len() < 12 || &file[..4] != b"RIFF" || &file[8..12] != b"WAVE" {
        return Err("it is not a WAV file".into());
    }
    let mut rest = &file[12..];
    let mut format = None;
    while rest.len() >= 8 {
        let (name, size) = (&rest[..4], long(&rest[4..]) as usize);
        let Some(body) = rest[8..].get(..size) else {
            return Err(format!("its {} part is cut short", String::from_utf8_lossy(name).trim()));
        };
        match name {
            b"fmt " if size < 16 || word(body) != 1 || word(&body[14..]) != 16 => return Err("it is not 16-bit PCM".into()),
            b"fmt " => format = Some((word(&body[2..]), long(&body[4..]))),
            b"data" => {
                let Some((channels, rate)) = format else { return Err("its sound comes before its format".into()) };
                return Ok(Pcm { channels, rate, samples: &body[..size & !1] });
            }
            _ => {}
        }
        // Parts start on even places.
        rest = rest.get(8 + size + (size & 1)..).unwrap_or_default();
    }
    Err("it has no sound in it".into())
}

/// The same sound, quieter.
fn scaled(samples: &[u8], volume: f64) -> Vec<i16> {
    let (pairs, _) = samples.as_chunks::<2>();
    pairs.iter().map(|b| (i16::from_le_bytes(*b) as f64 * volume).round() as i16).collect()
}

type Failed = Arc<dyn Fn(String) + Send + Sync>;

pub struct WavPlayer {
    failed: Failed,
}

impl WavPlayer {
    /// `failed` is told, from any thread, when Windows cannot play one.
    pub fn new(failed: impl Fn(String) + Send + Sync + 'static) -> Self {
        Self { failed: Arc::new(failed) }
    }
    /// The built-in files that cannot be read, each with why.
    pub fn problems() -> Vec<String> {
        let said = |id| {
            let (name, file) = built_in(id);
            read(file).err().map(|why| format!("{name}.wav cannot be read: {why}"))
        };
        SOUNDS.into_iter().filter_map(said).collect()
    }
}

impl SoundPlayer for WavPlayer {
    fn play(&self, id: SoundId, volume: f64) {
        let (name, file) = built_in(id);
        // Said once, when Fuse started.
        let Ok(sound) = read(file) else { return };
        let failed = self.failed.clone();
        // Opening the speakers can take a while, and the sound must be held until it has played.
        let playing = std::thread::Builder::new().name("Fuse sound".into()).stack_size(64 * 1024).spawn(move || {
            if let Err(why) = play(&sound, volume) {
                failed(format!("{name}.wav did not play: Windows sound error {why}"));
            }
        });
        if let Err(e) = playing {
            (self.failed)(format!("{name}.wav did not play: {e}"));
        }
    }
}

struct Event(HANDLE);
impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: made below and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn play(sound: &Pcm, volume: f64) -> Result<(), u32> {
    let mut samples = scaled(sound.samples, volume);
    let align = sound.channels * 2;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: sound.channels,
        nSamplesPerSec: sound.rate,
        nAvgBytesPerSec: sound.rate * align as u32,
        nBlockAlign: align,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let checked = |answer: u32| if answer == 0 { Ok(()) } else { Err(answer) };
    // SAFETY: the samples, the header and the event outlive the device, which is reset and closed before this returns.
    unsafe {
        let done = Event(CreateEventW(None, false, false, None).map_err(|e| e.code().0 as u32)?);
        let mut device = HWAVEOUT::default();
        checked(waveOutOpen(Some(&mut device), WAVE_MAPPER, &format, Some(done.0.0 as usize), None, CALLBACK_EVENT))?;
        let mut header = WAVEHDR {
            lpData: windows::core::PSTR(samples.as_mut_ptr().cast()),
            dwBufferLength: size_of_val(&samples[..]) as u32,
            ..Default::default()
        };
        let size = size_of::<WAVEHDR>() as u32;
        let played =
            checked(waveOutPrepareHeader(device, &mut header, size)).and_then(|()| checked(waveOutWrite(device, &mut header, size)));
        if played.is_ok() {
            // Longer than any of them lasts: speakers unplugged meanwhile never say they are done.
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while (&raw const header.dwFlags).read_volatile() & WHDR_DONE == 0 && std::time::Instant::now() < until {
                WaitForSingleObject(done.0, 200);
            }
        }
        waveOutReset(device);
        waveOutUnprepareHeader(device, &mut header, size);
        waveOutClose(device);
        played
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_sounds_all_read_and_a_broken_one_is_named() {
        assert_eq!(WavPlayer::problems(), [""; 0]);
        let whole = built_in(SoundId::MenuKey).1;
        assert_eq!(read(b"not a sound at all").unwrap_err(), "it is not a WAV file");
        assert_eq!(read(&whole[..whole.len() / 2]).unwrap_err(), "its data part is cut short");
        assert_eq!(read(&whole[..12]).unwrap_err(), "it has no sound in it");
        let mut eight = whole.to_vec();
        let bits = eight.windows(4).position(|w| w == b"fmt ").unwrap() + 8 + 14;
        eight[bits] = 8;
        assert_eq!(read(&eight).unwrap_err(), "it is not 16-bit PCM");
    }

    #[test]
    fn quieter_is_the_same_sound_scaled() {
        let sound = read(built_in(SoundId::IslandOpen).1).unwrap();
        let (whole, half) = (scaled(sound.samples, 1.0), scaled(sound.samples, 0.5));
        let loudest = |s: &[i16]| s.iter().map(|v| (*v as i32).abs()).max().unwrap();
        assert_eq!(whole.len(), half.len());
        assert!((loudest(&half) - loudest(&whole) / 2).abs() <= 1);
        // Silence trimmed and peaks balanced: about 0.37 s, and loud.
        let seconds = whole.len() as f64 / sound.channels as f64 / sound.rate as f64;
        assert!((0.3..0.45).contains(&seconds) && loudest(&whole) > 8000, "{seconds} s, {}", loudest(&whole));
    }

    /// Makes a sound: only by hand.
    #[test]
    #[ignore]
    fn aloud() {
        SOUNDS.iter().for_each(|id| play(&read(built_in(*id).1).unwrap(), 0.4).unwrap());
    }
}
