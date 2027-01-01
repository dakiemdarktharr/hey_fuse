//! The settings file's own shape: the names and values the C# Fuse writes, so either version reads what the other wrote.

use std::io;

use fuse_contracts::{FuseSettings, ScreenEdge, SummonKey, UiLanguage};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Stored {
    language: Option<Named<UiLanguage>>,
    voice_enabled: bool,
    save_screenshots: bool,
    screenshot_folder: Option<String>,
    menu_key_enabled: bool,
    start_with_windows: bool,
    keep_skill_log: bool,
    summon_key: Named<SummonKey>,
    keep_brand: bool,
    tutorial_done: bool,
    share_usage: bool,
    sound_enabled: bool,
    sound_volume: f64,
    island_edge: Named<ScreenEdge>,
    island_at: f64,
}

/// What is missing in an older file gets its default. Unknown names are left out.
pub fn read(bytes: &[u8]) -> serde_json::Result<FuseSettings> {
    // Through a map first: of a name written twice the last one counts, as in the C# version.
    let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text(bytes))?;
    Stored::deserialize(serde_json::Value::Object(fields)).map(Into::into)
}

pub fn write(settings: &FuseSettings) -> io::Result<String> {
    // JSON has no such numbers, and what would be written in their place could not be read again.
    if !settings.sound_volume.is_finite() || !settings.island_at.is_finite() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "A setting is not a finite number."));
    }
    Ok(serde_json::to_string_pretty(&Stored::from(settings))?)
}

/// Someone may have saved the file from an editor that marks its encoding.
fn text(bytes: &[u8]) -> String {
    let utf16 = |pairs: &[u8], join: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&pairs.as_chunks().0.iter().map(|p| join(*p)).collect::<Vec<_>>())
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

impl Default for Stored {
    fn default() -> Self {
        Self::from(&FuseSettings::default())
    }
}

impl From<&FuseSettings> for Stored {
    fn from(s: &FuseSettings) -> Self {
        Self {
            language: s.language.map(Named),
            voice_enabled: s.voice_enabled,
            save_screenshots: s.save_screenshots,
            screenshot_folder: s.screenshot_folder.as_ref().map(|f| f.to_string_lossy().into_owned()),
            menu_key_enabled: s.menu_key_enabled,
            start_with_windows: s.start_with_windows,
            keep_skill_log: s.keep_skill_log,
            summon_key: Named(s.summon_key),
            keep_brand: s.keep_brand,
            tutorial_done: s.tutorial_done,
            share_usage: s.share_usage,
            sound_enabled: s.sound_enabled,
            sound_volume: s.sound_volume,
            island_edge: Named(s.island_edge),
            island_at: s.island_at,
        }
    }
}

impl From<Stored> for FuseSettings {
    fn from(s: Stored) -> Self {
        Self {
            language: s.language.map(|l| l.0),
            voice_enabled: s.voice_enabled,
            save_screenshots: s.save_screenshots,
            screenshot_folder: s.screenshot_folder.map(Into::into),
            menu_key_enabled: s.menu_key_enabled,
            start_with_windows: s.start_with_windows,
            keep_skill_log: s.keep_skill_log,
            summon_key: s.summon_key.0,
            keep_brand: s.keep_brand,
            tutorial_done: s.tutorial_done,
            share_usage: s.share_usage,
            sound_enabled: s.sound_enabled,
            sound_volume: s.sound_volume,
            island_edge: s.island_edge.0,
            island_at: s.island_at,
        }
    }
}

/// A choice, written by its name. The C# version also reads any letter case and the choice's number.
struct Named<T>(T);

trait Names: Copy + PartialEq + 'static {
    /// In the order of their numbers.
    const ALL: &'static [(&'static str, Self)];
}

impl Names for UiLanguage {
    const ALL: &'static [(&'static str, Self)] = &[("Vietnamese", Self::Vietnamese), ("English", Self::English)];
}

impl Names for SummonKey {
    const ALL: &'static [(&'static str, Self)] = &[
        ("None", Self::None),
        ("CapsLock", Self::CapsLock),
        ("RightCtrl", Self::RightCtrl),
        ("RightAlt", Self::RightAlt),
        ("ScrollLock", Self::ScrollLock),
        ("Pause", Self::Pause),
    ];
}

impl Names for ScreenEdge {
    const ALL: &'static [(&'static str, Self)] =
        &[("Top", Self::Top), ("Bottom", Self::Bottom), ("Left", Self::Left), ("Right", Self::Right)];
}

impl<T: Names> Serialize for Named<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let name = T::ALL.iter().find(|(_, value)| *value == self.0).map(|(name, _)| *name);
        name.ok_or_else(|| serde::ser::Error::custom("a choice without a name"))?.serialize(to)
    }
}

impl<'de, T: Names> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Name(String),
            Number(usize),
        }
        let found = match Written::deserialize(from)? {
            Written::Name(name) => {
                // JsonStringEnumConverter accepts surrounding whitespace and quoted enum numbers.
                let name = name.trim();
                T::ALL.iter().find(|(known, _)| known.eq_ignore_ascii_case(name))
                    .or_else(|| T::ALL.get(name.parse::<usize>().ok()?))
            }
            Written::Number(number) => T::ALL.get(number),
        };
        found.map(|(_, value)| Self(*value)).ok_or_else(|| D::Error::custom("an unknown choice"))
    }
}
