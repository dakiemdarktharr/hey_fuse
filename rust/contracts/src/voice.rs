use crate::{Cancel, Outcome};

#[derive(Clone, Debug, PartialEq)]
pub enum VoiceEvent {
    WakeWordHeard,
    PartialTranscript(String),
    /// While listening: the user spoke and is quiet again, so a hands-free request can be ended.
    SpeechEnded,
}

/// Local speech. Nothing here opens the microphone or loads a model while voice is off in settings. Its events are [`VoiceEvent`].
pub trait Voice: Send + Sync {
    fn enable(&self, cancel: &Cancel) -> Outcome<()>;
    fn disable(&self);
    fn start_listening(&self, cancel: &Cancel) -> Outcome<()>;
    fn stop_listening(&self, cancel: &Cancel) -> Outcome<String>;
    /// Returns when it has been said.
    fn speak(&self, text: &str, cancel: &Cancel) -> Outcome<()>;
}
