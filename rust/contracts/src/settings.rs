use std::path::PathBuf;

use crate::Outcome;

/// Fuse speaks English only, and understands what is typed or said in Vietnamese too. Kept so older settings files still read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiLanguage {
    Vietnamese,
    English,
}

/// A single key that summons Fuse like Ctrl+Win+Alt, for hands that can't hold three keys or keyboards without a Menu key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SummonKey {
    #[default]
    None,
    CapsLock,
    RightCtrl,
    RightAlt,
    ScrollLock,
    Pause,
}

/// The edge of the screen the island grows out of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScreenEdge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FuseSettings {
    /// None until the first launch. A file from before Fuse spoke only English that says Vietnamese is read as English.
    pub language: Option<UiLanguage>,
    pub voice_enabled: bool,
    pub save_screenshots: bool,
    pub screenshot_folder: Option<PathBuf>,
    pub menu_key_enabled: bool,
    pub start_with_windows: bool,
    /// Counts flaw principles (names and numbers only, never images or text) on this PC so reviews can say when a mistake repeats.
    pub keep_skill_log: bool,
    /// Held alone, it works like holding Ctrl+Win+Alt; the key's own job is suppressed only while Fuse uses it.
    pub summon_key: SummonKey,
    /// Remembers each project's brand (colours, fonts, logos as words, never pictures) on this PC so reviews and rebuilds keep it.
    pub keep_brand: bool,
    /// The first-launch practice was finished or skipped.
    pub tutorial_done: bool,
    /// Sends anonymous usage events to improve the Beta. Never pictures, screen text, questions, file or window names.
    pub share_usage: bool,
    pub sound_enabled: bool,
    /// 0 to 1; the overlay clamps values outside that range.
    pub sound_volume: f64,
    /// Where the user dragged the island to.
    pub island_edge: ScreenEdge,
    /// How far along that edge it sits, 0 to 1 from the left or the top.
    pub island_at: f64,
}

impl Default for FuseSettings {
    fn default() -> Self {
        Self {
            language: None,
            voice_enabled: false,
            save_screenshots: false,
            screenshot_folder: None,
            menu_key_enabled: true,
            start_with_windows: true,
            keep_skill_log: false,
            summon_key: SummonKey::None,
            keep_brand: true,
            tutorial_done: false,
            share_usage: true,
            sound_enabled: true,
            sound_volume: 0.8,
            island_edge: ScreenEdge::Top,
            island_at: 0.5,
        }
    }
}

pub trait SettingsStore: Send + Sync {
    fn current(&self) -> FuseSettings;
    /// Calls `on` after every change, on the thread that saved, until the returned guard is dropped.
    fn on_change(&self, on: Box<dyn Fn(&FuseSettings) + Send + Sync>) -> Box<dyn Send + Sync>;
    fn save(&self, settings: FuseSettings) -> Outcome<()>;
}
