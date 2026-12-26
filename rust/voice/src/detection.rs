use std::sync::LazyLock;

use regex::Regex;

/// Energy-based speech detection that follows the room's noise level.
pub struct SpeechGate {
    noise: f32,
}

impl Default for SpeechGate {
    fn default() -> Self {
        Self { noise: 0.003 }
    }
}

impl SpeechGate {
    /// Nothing quieter than this counts as speech, however quiet the room.
    pub const FLOOR: f32 = 0.012;

    pub fn level(samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    pub fn is_speech(&mut self, level: f32) -> bool {
        let is_speech = level > Self::FLOOR.max(self.noise * 3.0);
        // The floor drops quickly and rises slowly, so speech does not become the floor.
        let rise = if is_speech { 0.001 } else { 0.05 };
        self.noise = if level < self.noise { level } else { self.noise + (level - self.noise) * rise };
        is_speech
    }
}

/// Tells the user talking over Fuse from Fuse's own voice reaching the microphone. It learns how loud the echo is during the first
/// moments of playback, then needs a clearly louder signal for several frames.
#[derive(Default)]
pub struct BargeIn {
    coupling: f32,
    seen: u32,
    loud: u32,
}

impl BargeIn {
    const LEARN: u32 = 15;
    const NEED: u32 = 6;

    /// `mic` is the microphone level of one 30 ms frame, `playing` the highest level sent to the speaker over the last few hundred
    /// milliseconds.
    pub fn heard(&mut self, mic: f32, playing: f32) -> bool {
        if self.seen < Self::LEARN && playing > 0.01 {
            self.seen += 1;
            self.coupling = self.coupling.max(mic / playing);
            return false;
        }
        let expected = self.coupling * playing;
        self.loud = if mic > (expected * 2.0).max(0.03) { self.loud + 1 } else { 0 };
        self.loud >= Self::NEED
    }
}

pub mod wake_phrase {
    use super::*;

    // Spellings the speech model produces for "Hey Fuse".
    const GREETINGS: [&str; 5] = ["hey", "hay", "hi", "hei", "he"];
    const NAMES: [&str; 12] = ["fuse", "fuze", "fuse's", "fu's", "fus", "fused", "fuz", "fuss", "fews", "fius", "phuse", "views"];
    const TOGETHER: [&str; 4] = ["heyfuse", "hayfuse", "heyfews", "heyfuze"];

    static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{M}']+").unwrap());

    pub fn matches(transcript: &str) -> bool {
        length(transcript).is_some()
    }

    /// What was said after the wake phrase; empty when it was said alone.
    pub fn strip(mut transcript: &str) -> &str {
        while let Some(length) = length(transcript) {
            transcript = transcript[length..].trim_start_matches([' ', ',', '.', '!', '?', ';', ':', '-', '…']);
        }
        transcript
    }

    /// Bytes taken by a wake phrase at the start of the text.
    fn length(transcript: &str) -> Option<usize> {
        let is_in = |word: &str, list: &[&str]| list.contains(&word.to_lowercase().as_str());
        let mut words = WORDS.find_iter(transcript);
        let first = words.next()?;
        if is_in(first.as_str(), &TOGETHER) {
            return Some(first.end());
        }
        let second = words.next()?;
        (is_in(first.as_str(), &GREETINGS) && is_in(second.as_str(), &NAMES)).then(|| second.end())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wake_phrase_is_recognised_in_the_spellings_the_model_gives_it() {
        for (heard, expected) in [
            ("Hey Fuse.", true),
            (" hey, fuze make this blue", true),
            ("Heyfuse!", true),
            ("Hey FU's make this blue.", true),
            ("Hey, did you see that?", false),
            ("The fuse blew again.", false),
            ("They use it daily.", false),
            ("", false),
        ] {
            assert_eq!(wake_phrase::matches(heard), expected, "{heard}");
        }
    }

    #[test]
    fn the_speech_gate_ignores_steady_noise_and_hears_speech() {
        let mut gate = SpeechGate::default();
        assert!((0..200).all(|_| !gate.is_speech(0.008)));
        assert!(gate.is_speech(0.1));
        assert!(!gate.is_speech(0.008));
    }

    #[test]
    fn fuses_own_echo_does_not_interrupt_it() {
        let mut barge = BargeIn::default();
        assert!((0..300).all(|_| !barge.heard(0.05, 0.2)));
    }

    #[test]
    fn the_user_talking_over_speech_interrupts_quickly() {
        let mut barge = BargeIn::default();
        for _ in 0..30 {
            barge.heard(0.05, 0.2);
        }
        assert_eq!((1..10).find(|_| barge.heard(0.25, 0.2)), Some(6));
    }
}
