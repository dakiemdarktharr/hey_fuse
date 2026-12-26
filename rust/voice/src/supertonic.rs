// Adapted from csharp/Helper.cs in https://github.com/supertone-inc/supertonic
// Copyright (c) 2025 Supertone Inc. MIT License. The model weights are OpenRAIL-M and are not part of this repository.

use std::f64::consts::PI;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::path::Path;
use std::sync::LazyLock;

use fuse_contracts::{Cancel, Fail, Outcome};
use regex::Regex;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::win;
use crate::win::onnx::{Input, Model, Runtime, Tensor};

pub trait Synthesizer: Send + Sync {
    fn sample_rate(&self) -> u32;
    /// Speaks one chunk from [`split`]. Returns mono samples at [`Self::sample_rate`].
    fn synthesize(&self, chunk: &str, language: &str, cancel: &Cancel) -> Outcome<Vec<f32>>;
}

/// How often the noise is refined into speech.
const STEPS: usize = 8;
const SPEED: f32 = 1.05;

/// Text to speech on the CPU. Handles Vietnamese and English with one set of weights.
pub struct Supertonic {
    duration: Model,
    encoder: Model,
    estimator: Model,
    vocoder: Model,
    /// The model's number for each UTF-16 unit; negative when it does not know it.
    indexer: Vec<i64>,
    style_ttl: Tensor<f32>,
    style_dp: Tensor<f32>,
    sample_rate: u32,
    chunk_size: usize,
    latent_dim: usize,
}

#[derive(Deserialize)]
struct Config {
    ae: AutoEncoder,
    ttl: TextToLatent,
}

#[derive(Deserialize)]
struct AutoEncoder {
    sample_rate: u32,
    base_chunk_size: usize,
}

#[derive(Deserialize)]
struct TextToLatent {
    chunk_compress_factor: usize,
    latent_dim: usize,
}

#[derive(Deserialize)]
struct VoiceStyle {
    style_ttl: StyleTensor,
    style_dp: StyleTensor,
}

#[derive(Deserialize)]
struct StyleTensor {
    dims: Vec<usize>,
    data: Vec<Vec<Vec<f32>>>,
}

impl StyleTensor {
    fn into_tensor(self) -> Result<Tensor<f32>, String> {
        Tensor::new(&self.dims, self.data.into_iter().flatten().flatten().collect())
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

impl Supertonic {
    pub fn load(libraries: &Path, folder: &Path, voice: &str, threads: usize) -> Result<Self, String> {
        let onnx = folder.join("onnx");
        let config: Config = read_json(&onnx.join("tts.json"))?;
        let style: VoiceStyle = read_json(&folder.join("voice_styles").join(format!("{voice}.json")))?;
        let runtime = Runtime::load(libraries)?;
        let open = |name, output| Model::open(&runtime, &onnx.join(name), output, threads);
        Ok(Self {
            duration: open("duration_predictor.onnx", c"duration")?,
            encoder: open("text_encoder.onnx", c"text_emb")?,
            estimator: open("vector_estimator.onnx", c"denoised_latent")?,
            vocoder: open("vocoder.onnx", c"wav_tts")?,
            indexer: read_json(&onnx.join("unicode_indexer.json"))?,
            style_ttl: style.style_ttl.into_tensor()?,
            style_dp: style.style_dp.into_tensor()?,
            sample_rate: config.ae.sample_rate,
            chunk_size: config.ae.base_chunk_size * config.ttl.chunk_compress_factor,
            latent_dim: config.ttl.latent_dim * config.ttl.chunk_compress_factor,
        })
    }

    fn make(&self, text: &str, cancel: &Cancel) -> Result<Vec<f32>, Trouble> {
        let ids: Vec<i64> = text.encode_utf16().filter_map(|c| self.indexer.get(usize::from(c)).copied()).filter(|id| *id >= 0).collect();
        let length = ids.len();
        let ids = Tensor::new(&[1, length], ids)?;
        let mask = Tensor::new(&[1, 1, length], vec![1.0; length])?;

        let predicted = self.duration.run(&[
            (c"text_ids", Input::Integers(&ids)),
            (c"style_dp", Input::Floats(&self.style_dp)),
            (c"text_mask", Input::Floats(&mask)),
        ])?;
        let seconds = predicted.data().first().ok_or_else(|| "The model gave no duration.".to_string())?;
        let samples = (seconds / SPEED * self.sample_rate as f32) as usize;

        let embedding = self.encoder.run(&[
            (c"text_ids", Input::Integers(&ids)),
            (c"style_ttl", Input::Floats(&self.style_ttl)),
            (c"text_mask", Input::Floats(&mask)),
        ])?;

        let length = samples.div_ceil(self.chunk_size).max(1);
        let mut latent = Tensor::new(&[1, self.latent_dim, length], noise(self.latent_dim * length))?;
        let latent_mask = Tensor::new(&[1, 1, length], vec![1.0; length])?;
        let total_step = Tensor::new(&[1], vec![STEPS as f32])?;
        for step in 0..STEPS {
            cancel.check()?;
            let current_step = Tensor::new(&[1], vec![step as f32])?;
            latent = self.estimator.run(&[
                (c"noisy_latent", Input::Floats(&latent)),
                (c"text_emb", Input::Floats(&embedding)),
                (c"style_ttl", Input::Floats(&self.style_ttl)),
                (c"text_mask", Input::Floats(&mask)),
                (c"latent_mask", Input::Floats(&latent_mask)),
                (c"total_step", Input::Floats(&total_step)),
                (c"current_step", Input::Floats(&current_step)),
            ])?;
        }

        cancel.check()?;
        let mut audio = self.vocoder.run(&[(c"latent", Input::Floats(&latent))])?.into_data();
        audio.truncate(samples);
        Ok(audio)
    }
}

impl Synthesizer for Supertonic {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn synthesize(&self, chunk: &str, language: &str, cancel: &Cancel) -> Outcome<Vec<f32>> {
        let failed = |why| Fail::new("Could not turn the text into speech.", why);
        let text = clean(chunk).map_err(|e| failed(e.to_string()))?;
        self.make(&format!("<{language}>{text}</{language}>"), cancel).map_err(|trouble| match trouble {
            Trouble::Fail(fail) => fail,
            Trouble::Model(why) => failed(why),
        })
    }
}

enum Trouble {
    Fail(Fail),
    Model(String),
}

impl From<Fail> for Trouble {
    fn from(fail: Fail) -> Self {
        Self::Fail(fail)
    }
}

impl From<String> for Trouble {
    fn from(why: String) -> Self {
        Self::Model(why)
    }
}

/// Normally distributed numbers, different every time.
fn noise(count: usize) -> Vec<f32> {
    // SplitMix64, started from the seed the standard library draws for its hash maps.
    let mut state = RandomState::new().build_hasher().finish();
    let mut uniform = move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = state;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..count).map(|_| ((-2.0 * (1.0 - uniform()).ln()).sqrt() * (2.0 * PI * uniform()).cos()) as f32).collect()
}

/// Strips markdown and symbols that would be read aloud or are unknown to the model.
fn clean(text: &str) -> io::Result<String> {
    // Everything past U+FFFF is an emoji or a script the model has no numbers for.
    static MARKDOWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[*_#`\[\]|<>\\→←♥☆♡©]|[\x{10000}-\x{10FFFF}]|\p{So}").unwrap());

    let text = win::decomposed(text)?;
    let text = MARKDOWN.replace_all(&text, " ");
    let text = text.replace(['–', '—', '‑'], "-").replace(['“', '”'], "\"").replace(['‘', '’'], "'").replace('@', " at ");
    let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() && !text.ends_with(['.', '!', '?', ';', ':', ',', '"', '\'', ')']) {
        text.push('.');
    }
    Ok(text)
}

/// UTF-16 units in a chunk at most.
const LIMIT: usize = 200;

/// Sentence-sized chunks, so the first one plays while the rest is still being made.
pub fn split(text: &str) -> Vec<String> {
    static READABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{Nd}]").unwrap());
    let mut chunks = vec![];
    for sentence in sentences(text) {
        let mut rest = sentence.trim();
        while let Some(end) = end_of_limit(rest) {
            // A comma or space that is the very first character would leave an empty chunk.
            let cut = rest[..end].rfind([',', ';', ' ']).filter(|at| *at > 0).map_or(end, |at| at + 1);
            chunks.push(rest[..cut].trim().to_string());
            rest = rest[cut..].trim();
        }
        if READABLE.is_match(rest) {
            chunks.push(rest.to_string());
        }
    }
    chunks
}

/// Where the first [`LIMIT`] units end, or `None` when the text is no longer than that.
fn end_of_limit(text: &str) -> Option<usize> {
    let mut units = 0;
    text.char_indices().find_map(|(at, c)| {
        units += c.len_utf16();
        (units > LIMIT).then_some(at)
    })
}

/// Cuts at white space after the end of a sentence, and at line breaks.
fn sentences(text: &str) -> Vec<&str> {
    let mut found = vec![];
    let mut start = 0;
    let mut before = None;
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let after_end = c.is_whitespace() && matches!(before, Some('.' | '!' | '?' | '…'));
        let gap = if after_end {
            text[at..].len() - text[at..].trim_start().len()
        } else {
            text[at..].len() - text[at..].trim_start_matches('\n').len()
        };
        if gap > 0 {
            found.push(&text[start..at]);
            at += gap;
            start = at;
            before = Some('\n');
        } else {
            before = Some(c);
            at += c.len_utf8();
        }
    }
    found.push(&text[start..]);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_are_split_and_long_ones_capped() {
        let chunks = split(&format!("Xin chào. Bạn khỏe không?\n\n- {}", ["word"; 100].join(" ")));
        assert_eq!(chunks[..2], ["Xin chào.", "Bạn khỏe không?"]);
        assert!(chunks.len() >= 5);
        assert!(chunks.iter().all(|c| (1..=200).contains(&c.encode_utf16().count())), "{chunks:?}");
    }

    #[test]
    fn a_word_longer_than_a_chunk_is_cut_between_characters() {
        let chunks = split(&"a😀".repeat(150));
        assert_eq!(chunks.concat(), "a😀".repeat(150));
        assert_eq!(chunks[0].encode_utf16().count(), 199); // the emoji that would be cut in half goes to the next chunk
    }

    #[test]
    fn nothing_readable_gives_no_chunks() {
        assert!(split(" ... \n --- ").is_empty());
        assert!(split("").is_empty());
    }

    #[test]
    fn cleaning_removes_markup_and_ends_the_sentence() {
        assert_eq!(clean("**Use** `#FF5733` here").unwrap(), "Use FF5733 here.");
        assert_eq!(clean("“Done” – 😀 a@b!").unwrap(), "\"Done\" - a at b!");
    }
}
