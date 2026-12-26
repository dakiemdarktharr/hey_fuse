//! Local speech: hears "Hey Fuse", turns speech into words with Whisper and reads answers aloud with Supertonic, all on this PC.
//! Port of the C# module `src/Fuse.Voice`.

mod detection;
mod local_voice;
mod model_store;
mod recognizer;
mod supertonic;
mod turns;
mod win;

#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod testing;

pub use local_voice::{Listeners, LocalVoice, Recognition, SPEECH_LEVEL, VoiceState, VoiceStatus};
pub use model_store::VoiceDownload;
