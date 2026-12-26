//! What the user does.

use std::path::PathBuf;

use crate::geometry::Point;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// A key by Windows' virtual-key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(pub u16);

impl Key {
    pub const BACK: Self = Self(0x08);
    pub const TAB: Self = Self(0x09);
    pub const ENTER: Self = Self(0x0D);
    pub const ESCAPE: Self = Self(0x1B);
    pub const SPACE: Self = Self(0x20);
    pub const PAGE_UP: Self = Self(0x21);
    pub const PAGE_DOWN: Self = Self(0x22);
    pub const END: Self = Self(0x23);
    pub const HOME: Self = Self(0x24);
    pub const LEFT: Self = Self(0x25);
    pub const UP: Self = Self(0x26);
    pub const RIGHT: Self = Self(0x27);
    pub const DOWN: Self = Self(0x28);
    pub const INSERT: Self = Self(0x2D);
    pub const DELETE: Self = Self(0x2E);
    /// A letter or a digit, given as its capital.
    pub const fn char(c: char) -> Self {
        Self(c as u16)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The mouse came over it or something in it. Told to each, not passed on; the same for `Leave`.
    Enter,
    Leave,
    /// Places are in the window's units; [`crate::El::to_window`] turned around gives the element's own.
    Move {
        at: Point,
        mods: Mods,
    },
    Down {
        at: Point,
        button: Button,
        /// 2 for the second press of a double click.
        clicks: u32,
        mods: Mods,
    },
    Up {
        at: Point,
        button: Button,
        mods: Mods,
    },
    /// Notches away from the user; a touchpad gives parts of one.
    Wheel {
        at: Point,
        by: f64,
        mods: Mods,
    },
    /// The mouse was taken away in the middle of a drag.
    CaptureLost,
    KeyDown {
        key: Key,
        mods: Mods,
        is_repeat: bool,
    },
    KeyUp {
        key: Key,
        mods: Mods,
    },
    /// Finished text from the keyboard or an input method, never a control character.
    Text(String),
    /// What an input method is still putting together, and where its caret is, in UTF-16 units. Empty when it is done or given up.
    Composing {
        text: String,
        caret: u32,
    },
    /// It got the keyboard, or something in it did when it is told to a parent.
    Focused,
    Blurred,
    /// Files dragged over it, let go over it, or taken away again.
    DragOver(Vec<PathBuf>),
    Drop(Vec<PathBuf>),
    DragLeft,
}
