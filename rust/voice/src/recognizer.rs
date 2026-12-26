use std::ffi::CString;
use std::path::Path;
use std::sync::LazyLock;

use fuse_contracts::{Cancel, Fail, Outcome};
use regex::Regex;

use crate::turns::Turns;
use crate::win;
use crate::win::microphone::RATE;
use crate::win::whisper::{Options, WhisperModel};

pub trait Recognizer: Send + Sync {
    /// `language` is an ISO code or "auto". The prompt shows the recognizer how to spell what it may hear.
    fn transcribe(&self, samples: &[f32], language: &str, prompt: Option<&str>, cancel: &Cancel) -> Outcome<String>;
}

/// One Whisper model. Calls take turns; input is 16 kHz mono.
pub struct Whisper {
    model: WhisperModel,
    turns: Turns,
    threads: usize,
}

impl Whisper {
    /// Loads the model at once, so that a bad one fails when voice is turned on rather than at the first sentence.
    pub fn load(libraries: &Path, model: &Path, threads: usize) -> Result<Self, String> {
        Ok(Self { model: WhisperModel::load(libraries, model)?, turns: Turns::default(), threads })
    }
}

/// The audio encoder length for a clip. Whisper always encodes 30 s unless told otherwise.
fn context_for(samples: usize) -> usize {
    (samples / RATE * 50 + 256).clamp(768, 1500)
}

impl Recognizer for Whisper {
    fn transcribe(&self, samples: &[f32], language: &str, prompt: Option<&str>, cancel: &Cancel) -> Outcome<String> {
        static ANNOTATIONS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\([^)]*\)|♪").unwrap());
        let failed = |why: String| Fail::new("Speech recognition failed.", why);
        let c_text = |text: &str| CString::new(text).map_err(|e| failed(e.to_string()));

        let _turn = self.turns.wait(cancel)?;
        let (language, prompt) = (c_text(language)?, prompt.map(c_text).transpose()?);
        let options =
            Options { language: &language, prompt: prompt.as_deref(), threads: self.threads, audio_context: context_for(samples.len()) };
        // Whisper needs at least a second of audio.
        let minimum = RATE * 11 / 10;
        let text = if samples.len() < minimum {
            let mut padded = samples.to_vec();
            padded.resize(minimum, 0.0);
            self.model.transcribe(&padded, &options, cancel)?
        } else {
            self.model.transcribe(samples, &options, cancel)?
        };
        win::composed(ANNOTATIONS.replace_all(&text, "").trim()).map_err(|e| failed(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_clips_get_a_shorter_encoder_context() {
        assert_eq!(context_for(16000 * 3), 768);
        assert_eq!(context_for(16000 * 60), 1500);
    }
}
