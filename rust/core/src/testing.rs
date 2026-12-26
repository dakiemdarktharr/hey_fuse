//! What several tests share.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::{env, fs, process};

use fuse_contracts::{
    ActivationEnd, ActivationEvent, FuseSettings, LassoGesture, Outcome, PixelPoint, PixelRect, SettingsStore, SummonKey,
};

use crate::activation_machine::{ALT_GR_CTRL_SCAN, ActivationHost, ActivationMachine};
use crate::keys::{self, KeyStroke};

pub const CTRL: u16 = keys::LEFT_CTRL;
pub const WIN: u16 = keys::LEFT_WIN;
pub const ALT: u16 = keys::LEFT_ALT;
pub const ESC: u16 = keys::ESCAPE;
pub const K: u16 = b'K' as u16;

/// Plays the part of Windows: feeds physical input through the state machine and records what the other apps receive,
/// including when the Start menu or a context menu would open.
pub struct FakeWindows {
    pub machine: ActivationMachine,
    pub apps: Apps,
    physical: Vec<u16>,
}

/// The other apps and what they saw.
pub struct Apps {
    pub monitor: PixelRect,
    pub menu_key_enabled: bool,
    pub summon_key: SummonKey,
    pub cursor: PixelPoint,
    /// The Caps Lock light, flipped by each press that reaches apps.
    pub is_caps_lock_on: bool,
    /// Keys and mouse events in the order apps got them. Mouse events read "mouse".
    pub input: Vec<String>,
    /// Key presses (+) and releases (-) the other apps saw, without the masking key.
    pub keys: Vec<String>,
    pub mouse: Vec<&'static str>,
    pub is_start_menu_opened: bool,
    pub context_menus_opened: usize,
    pub keys_down: Vec<u16>,
    is_start_armed: bool,
    /// What Fuse raised, in order.
    pub events: Vec<&'static str>,
    pub loops: Vec<LassoGesture>,
    pub trail: Vec<PixelPoint>,
}

impl FakeWindows {
    pub fn new() -> Self {
        let apps = Apps {
            monitor: PixelRect::new(0, 0, 1920, 1200),
            menu_key_enabled: true,
            summon_key: SummonKey::None,
            cursor: PixelPoint::new(500, 500),
            is_caps_lock_on: false,
            input: vec![],
            keys: vec![],
            mouse: vec![],
            is_start_menu_opened: false,
            context_menus_opened: 0,
            keys_down: vec![],
            is_start_armed: false,
            events: vec![],
            loops: vec![],
            trail: vec![],
        };
        Self { machine: ActivationMachine::new(), apps, physical: vec![] }
    }

    pub fn with_summon_key(key: SummonKey) -> Self {
        let mut windows = Self::new();
        windows.apps.summon_key = key;
        windows
    }

    pub fn press(&mut self, keys: &[u16]) {
        for &vk in keys {
            self.press_stroke(KeyStroke { vk, scan: 1, extended: false, up: false });
        }
    }

    pub fn release(&mut self, keys: &[u16]) {
        for &vk in keys {
            self.release_stroke(KeyStroke { vk, scan: 1, extended: false, up: true });
        }
    }

    fn press_stroke(&mut self, key: KeyStroke) {
        if !self.physical.contains(&key.vk) {
            self.physical.push(key.vk);
        }
        self.send(key);
    }

    fn release_stroke(&mut self, key: KeyStroke) {
        let at = self.physical.iter().position(|vk| *vk == key.vk);
        self.physical.remove(at.unwrap_or_else(|| panic!("Test bug: {:X} was not down", key.vk)));
        self.send(key);
    }

    /// AltGr on a layout that has it: Windows sends a left Ctrl with a special scan code, then right Alt.
    pub fn press_alt_gr(&mut self) {
        self.press_stroke(KeyStroke { vk: keys::LEFT_CTRL, scan: ALT_GR_CTRL_SCAN, extended: false, up: false });
        self.press_stroke(KeyStroke { vk: keys::RIGHT_ALT, scan: 0x38, extended: true, up: false });
    }

    pub fn release_alt_gr(&mut self) {
        self.release_stroke(KeyStroke { vk: keys::LEFT_CTRL, scan: ALT_GR_CTRL_SCAN, extended: false, up: true });
        self.release_stroke(KeyStroke { vk: keys::RIGHT_ALT, scan: 0x38, extended: true, up: true });
    }

    /// The Pause key: the keyboard sends its release with the press, however long it is held.
    pub fn press_pause(&mut self) {
        for up in [false, true] {
            self.send(KeyStroke { vk: keys::PAUSE, scan: 0x45, extended: false, up });
        }
    }

    /// A left click away from any drawing.
    pub fn click(&mut self) {
        let at = self.apps.cursor;
        self.mouse_down(at);
        self.mouse_up(at);
    }

    /// Another button, or the wheel.
    pub fn other_mouse(&mut self) {
        if !self.machine.on_other_mouse(&mut self.apps) {
            self.apps.get_mouse("other");
        }
    }

    fn mouse_down(&mut self, at: PixelPoint) {
        if !self.machine.on_left_down(&mut self.apps, at) {
            self.apps.get_mouse("down");
        }
    }

    pub fn mouse_up(&mut self, at: PixelPoint) {
        if !self.machine.on_left_up(&mut self.apps, at) {
            self.apps.get_mouse("up");
        }
    }

    /// A release Fuse never hears about, as on the lock screen.
    pub fn release_unseen(&mut self, keys: &[u16]) {
        self.physical.retain(|vk| !keys.contains(vk));
        self.apps.keys_down.retain(|vk| !keys.contains(vk));
    }

    /// Draws without letting the button go.
    pub fn drag(&mut self, points: &[PixelPoint]) {
        self.mouse_down(points[0]);
        for p in points {
            self.machine.on_move(&mut self.apps, *p);
        }
    }

    pub fn draw(&mut self, points: &[PixelPoint]) {
        self.drag(points);
        self.mouse_up(points[points.len() - 1]);
    }

    pub fn hold_elapses(&mut self) {
        self.machine.on_hold_elapsed(&mut self.apps);
    }
    pub fn start_drawing(&mut self) {
        self.machine.start_drawing(&mut self.apps);
    }
    pub fn check_still_held(&mut self) {
        self.machine.check_still_held(&mut self.apps);
    }
    pub fn reset(&mut self) {
        self.machine.reset(&mut self.apps);
    }

    fn send(&mut self, key: KeyStroke) {
        if !self.machine.on_key(&mut self.apps, key) {
            self.apps.get_key(key);
        }
    }

    /// However a sequence went, nothing may be left behind once the user lets go.
    #[track_caller]
    pub fn assert_clean(&self) {
        assert_eq!(self.apps.keys_down, [0u16; 0]);
        assert!(!self.apps.is_start_menu_opened, "The Start menu opened");
        assert!(!self.machine.is_active() && !self.machine.is_pending());
    }

    #[track_caller]
    pub fn assert_events(&self, expected: &[&str]) {
        assert_eq!(self.apps.events, expected);
    }
}

impl Apps {
    fn get_mouse(&mut self, what: &'static str) {
        self.mouse.push(what);
        self.input.push("mouse".into());
    }

    fn get_key(&mut self, key: KeyStroke) {
        if key.vk != keys::MASK {
            let text = format!("{}{}", if key.up { '-' } else { '+' }, name(key.vk));
            self.keys.push(text.clone());
            self.input.push(text);
        }
        let was_down = self.keys_down.contains(&key.vk);
        if !key.up {
            if !was_down {
                self.keys_down.push(key.vk);
            }
            self.is_caps_lock_on ^= key.vk == keys::CAPS_LOCK && !was_down;
            self.is_start_armed = keys::is_win(key.vk) && (!was_down || self.is_start_armed);
            return;
        }
        self.keys_down.retain(|vk| *vk != key.vk);
        self.is_start_menu_opened |= keys::is_win(key.vk) && self.is_start_armed;
        self.context_menus_opened += usize::from(key.vk == keys::MENU && was_down);
    }
}

fn name(vk: u16) -> String {
    match vk {
        keys::LEFT_CTRL => "Ctrl".into(),
        keys::RIGHT_CTRL => "RCtrl".into(),
        keys::CAPS_LOCK => "Caps".into(),
        keys::SCROLL_LOCK => "Scroll".into(),
        keys::PAUSE => "Pause".into(),
        keys::LEFT_WIN => "Win".into(),
        keys::LEFT_ALT => "Alt".into(),
        keys::RIGHT_ALT => "AltGr".into(),
        keys::LEFT_SHIFT => "Shift".into(),
        keys::MENU => "Menu".into(),
        keys::ESCAPE => "Esc".into(),
        letter => char::from(letter as u8).into(),
    }
}

impl ActivationHost for Apps {
    fn menu_key_enabled(&self) -> bool {
        self.menu_key_enabled
    }
    fn summon_key(&self) -> SummonKey {
        self.summon_key
    }
    fn cursor(&self) -> PixelPoint {
        self.cursor
    }
    fn is_key_down(&self, vk: u16) -> bool {
        self.keys_down.contains(&vk)
    }
    fn monitor_at(&self, _: PixelPoint) -> Option<PixelRect> {
        Some(self.monitor)
    }
    fn inject(&mut self, keys: &[KeyStroke]) {
        for key in keys {
            self.get_key(*key);
        }
    }
    /// The fake replays only clicks and wheel turns.
    fn replay_mouse(&mut self) {
        self.get_mouse("replayed");
    }
    fn tell(&mut self, event: ActivationEvent) {
        self.events.push(match event {
            ActivationEvent::Drawing(at) => return self.trail.push(at),
            ActivationEvent::LassoCompleted(lasso) => {
                self.loops.push(lasso);
                "Lasso"
            }
            ActivationEvent::Started(_) => "Started",
            ActivationEvent::Ended(ActivationEnd::ReleasedWithoutDrawing) => "ReleasedWithoutDrawing",
            ActivationEvent::Ended(ActivationEnd::LassoCompleted) => "LassoCompleted",
            ActivationEvent::Ended(ActivationEnd::Cancelled) => "Cancelled",
            ActivationEvent::Ended(ActivationEnd::MissedLoop) => "MissedLoop",
        });
    }
}

/// Repeatable "random" numbers (xorshift), so a failure can be run again.
pub struct Random(Cell<u64>);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(Cell::new(seed))
    }
    /// From 0 up to, not including, `limit`.
    pub fn below(&self, limit: usize) -> usize {
        let mut x = self.0.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0.set(x);
        (x >> 16) as usize % limit
    }
    pub fn pick<T: Copy>(&self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// A folder of the test's own, deleted with everything in it when dropped.
pub struct TempFolder(PathBuf);

impl TempFolder {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = env::temp_dir().join(format!("fuse-core-tests-{}-{}", process::id(), NEXT.fetch_add(1, Relaxed)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Settings that never change and are never saved.
pub struct FixedSettings(pub FuseSettings);

impl SettingsStore for FixedSettings {
    fn current(&self) -> FuseSettings {
        self.0.clone()
    }
    fn on_change(&self, _: Box<dyn Fn(&FuseSettings) + Send + Sync>) -> Box<dyn Send + Sync> {
        Box::new(())
    }
    fn save(&self, _: FuseSettings) -> Outcome<()> {
        Ok(())
    }
}
