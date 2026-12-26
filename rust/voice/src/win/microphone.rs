use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use fuse_contracts::Sink;
use windows::Win32::Media::Audio::{
    CALLBACK_EVENT, HWAVEIN, waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInUnprepareHeader,
};

use super::Event;
use super::wave::{self, Buffer, HEADER_SIZE, checked};

/// Samples per second of everything Fuse hears.
pub const RATE: usize = 16000;
/// 30 ms.
const FRAME: usize = RATE * 3 / 100;
const BUFFERS: usize = 3;

#[derive(Clone, Debug)]
pub enum MicEvent {
    /// 16 kHz mono samples in the range -1..1.
    Frame(Vec<f32>),
    /// Recording ended by itself, such as when the microphone was unplugged.
    Broke(String),
}

/// The first microphone, recording until dropped. Its events come from a thread of its own.
pub struct WinMicrophone {
    stop: Arc<Stop>,
    thread: Option<JoinHandle<()>>,
}

struct Stop {
    is_asked: AtomicBool,
    /// Set by Windows for every full buffer, and by us to stop.
    wake: Event,
}

impl WinMicrophone {
    pub fn open(sink: Sink<MicEvent>) -> Result<Self, String> {
        let stop = Arc::new(Stop { is_asked: AtomicBool::new(false), wake: Event::new().map_err(|e| e.message())? });
        let (opened, is_open) = mpsc::channel();
        let record = {
            let stop = stop.clone();
            move || match Recording::start(&stop.wake) {
                Ok(mut recording) => {
                    let _ = opened.send(Ok(()));
                    if let Err(why) = recording.run(&stop, &sink) {
                        sink(MicEvent::Broke(why));
                    }
                }
                Err(why) => {
                    let _ = opened.send(Err(why));
                }
            }
        };
        let thread = thread::Builder::new().name("fuse microphone".into()).spawn(record).map_err(|e| e.to_string())?;
        let microphone = Self { stop, thread: Some(thread) };
        is_open.recv().map_err(|_| "The microphone's thread ended early.".to_string())??;
        Ok(microphone)
    }
}

impl Drop for WinMicrophone {
    fn drop(&mut self) {
        self.stop.is_asked.store(true, SeqCst);
        self.stop.wake.set();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Lives on the microphone's thread only.
struct Recording {
    device: HWAVEIN,
    /// In the order Windows fills them.
    buffers: VecDeque<Buffer>,
}

impl Recording {
    fn start(wake: &Event) -> Result<Self, String> {
        let mut device = HWAVEIN::default();
        let format = wave::mono_16_bit(RATE as u32);
        // SAFETY: both pointers are valid for the call. The event outlives the device: the thread's closure keeps it.
        checked(unsafe { waveInOpen(Some(&mut device), 0, &format, Some(wake.0.0 as usize), None, CALLBACK_EVENT) }, "waveInOpen")?;
        let mut recording = Self { device, buffers: VecDeque::new() };
        for _ in 0..BUFFERS {
            recording.buffers.push_back(Buffer::new(FRAME));
            // SAFETY: the device is open, and the header stays where it is until `drop` has taken it back.
            unsafe {
                let header = recording.buffers[recording.buffers.len() - 1].header();
                checked(waveInPrepareHeader(device, header, HEADER_SIZE), "waveInPrepareHeader")?;
                checked(waveInAddBuffer(device, header, HEADER_SIZE), "waveInAddBuffer")?;
            }
        }
        // SAFETY: the device is open.
        checked(unsafe { waveInStart(device) }, "waveInStart")?;
        Ok(recording)
    }

    fn run(&mut self, stop: &Stop, sink: &Sink<MicEvent>) -> Result<(), String> {
        loop {
            stop.wake.wait().map_err(|e| e.message())?;
            while self.buffers[0].is_done() {
                if stop.is_asked.load(SeqCst) {
                    return Ok(());
                }
                let recorded = self.buffers[0].recorded().min(FRAME);
                if recorded > 0 {
                    sink(MicEvent::Frame(self.buffers[0].samples()[..recorded].iter().map(|s| f32::from(*s) / 32768.0).collect()));
                }
                // SAFETY: prepared in `start`, and Windows is done with it.
                checked(unsafe { waveInAddBuffer(self.device, self.buffers[0].header(), HEADER_SIZE) }, "waveInAddBuffer")?;
                self.buffers.rotate_left(1);
            }
            if stop.is_asked.load(SeqCst) {
                return Ok(());
            }
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // SAFETY: the reset makes Windows give every buffer back, so they can be freed once the device is closed.
        unsafe {
            waveInReset(self.device);
            for buffer in &self.buffers {
                waveInUnprepareHeader(self.device, buffer.header(), HEADER_SIZE);
            }
            waveInClose(self.device);
        }
    }
}
