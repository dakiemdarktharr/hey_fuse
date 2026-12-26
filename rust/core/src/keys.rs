//! The virtual keys Fuse cares about, by their Windows numbers.

use fuse_contracts::SummonKey;

pub const PAUSE: u16 = 0x13;
pub const CAPS_LOCK: u16 = 0x14;
pub const ESCAPE: u16 = 0x1B;
pub const LEFT_WIN: u16 = 0x5B;
pub const RIGHT_WIN: u16 = 0x5C;
pub const MENU: u16 = 0x5D;
pub const SCROLL_LOCK: u16 = 0x91;
pub const LEFT_SHIFT: u16 = 0xA0;
pub const RIGHT_SHIFT: u16 = 0xA1;
pub const LEFT_CTRL: u16 = 0xA2;
pub const RIGHT_CTRL: u16 = 0xA3;
pub const LEFT_ALT: u16 = 0xA4;
pub const RIGHT_ALT: u16 = 0xA5;
/// Unassigned key that no app reacts to.
pub const MASK: u16 = 0xE8;

const MODIFIERS: [u16; 8] = [LEFT_SHIFT, RIGHT_SHIFT, LEFT_CTRL, RIGHT_CTRL, LEFT_ALT, RIGHT_ALT, LEFT_WIN, RIGHT_WIN];

/// A key going down or up, as the hook reports it and as it is sent on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyStroke {
    pub vk: u16,
    pub scan: u16,
    pub extended: bool,
    pub up: bool,
}

/// The key a setting names. The hook reports right Ctrl and right Alt apart from the left ones.
pub fn summon_vk(key: SummonKey) -> Option<u16> {
    match key {
        SummonKey::None => None,
        SummonKey::CapsLock => Some(CAPS_LOCK),
        SummonKey::RightCtrl => Some(RIGHT_CTRL),
        SummonKey::RightAlt => Some(RIGHT_ALT),
        SummonKey::ScrollLock => Some(SCROLL_LOCK),
        SummonKey::Pause => Some(PAUSE),
    }
}

pub fn is_ctrl(vk: u16) -> bool {
    matches!(vk, LEFT_CTRL | RIGHT_CTRL)
}
pub fn is_win(vk: u16) -> bool {
    matches!(vk, LEFT_WIN | RIGHT_WIN)
}
pub fn is_modifier(vk: u16) -> bool {
    MODIFIERS.contains(&vk)
}

/// A set of modifier keys in one byte, so the hook allocates nothing for it. Other keys are never in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers(u8);

impl Modifiers {
    /// 0 for a key that is not a modifier.
    fn bit(vk: u16) -> u8 {
        MODIFIERS.iter().position(|m| *m == vk).map_or(0, |at| 1 << at)
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn contains(self, vk: u16) -> bool {
        self.0 & Self::bit(vk) != 0
    }
    /// Does nothing for a key that is not a modifier.
    pub fn insert(&mut self, vk: u16) {
        self.0 |= Self::bit(vk);
    }
    pub fn remove(&mut self, vk: u16) -> bool {
        let was_in = self.contains(vk);
        self.0 &= !Self::bit(vk);
        was_in
    }
    pub fn clear(&mut self) {
        self.0 = 0;
    }
    pub fn iter(self) -> impl Iterator<Item = u16> {
        MODIFIERS.into_iter().filter(move |vk| self.contains(*vk))
    }
}
