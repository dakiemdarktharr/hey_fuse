//! Key names FreeStyle knows and their Windows key codes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub name: &'static str,
    pub code: u16,
}

const fn key(name: &'static str, code: u16) -> Key {
    Key { name, code }
}

pub const ENTER: Key = key("enter", 0x0D);
pub const TAB: Key = key("tab", 0x09);
pub const SHIFT: Key = key("shift", 0x10);
pub const CTRL: Key = key("ctrl", 0x11);
pub const V: Key = key("v", 0x56);

/// In the order they are held.
const MODIFIERS: [Key; 4] = [CTRL, key("alt", 0x12), SHIFT, key("win", 0x5B)];

const NAMED: [Key; 38] = [
    ENTER,
    TAB,
    key("esc", 0x1B),
    key("space", 0x20),
    key("backspace", 0x08),
    key("delete", 0x2E),
    key("insert", 0x2D),
    key("home", 0x24),
    key("end", 0x23),
    key("pageup", 0x21),
    key("pagedown", 0x22),
    key("left", 0x25),
    key("up", 0x26),
    key("right", 0x27),
    key("down", 0x28),
    key("=", 0xBB),
    key("-", 0xBD),
    key("/", 0xBF),
    key("\\", 0xDC),
    key("[", 0xDB),
    key("]", 0xDD),
    key(";", 0xBA),
    key("'", 0xDE),
    key(",", 0xBC),
    key(".", 0xBE),
    key("`", 0xC0),
    key("f1", 0x70),
    key("f2", 0x71),
    key("f3", 0x72),
    key("f4", 0x73),
    key("f5", 0x74),
    key("f6", 0x75),
    key("f7", 0x76),
    key("f8", 0x77),
    key("f9", 0x78),
    key("f10", 0x79),
    key("f11", 0x7A),
    key("f12", 0x7B),
];

/// Their Windows codes are those of the capital letters and the digits themselves.
const LETTERS_AND_DIGITS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

impl Key {
    /// Keys that Windows marks as extended; without the mark some apps read them as the number pad.
    pub fn is_extended(self) -> bool {
        matches!(self.name, "delete" | "insert" | "home" | "end" | "pageup" | "pagedown" | "up" | "down" | "left" | "right" | "win")
    }

    fn named(name: &str) -> Option<Self> {
        let name = match name {
            "control" | "cmd" | "command" => "ctrl",
            "option" => "alt",
            "windows" | "super" | "meta" => "win",
            "return" => "enter",
            "escape" => "esc",
            "del" => "delete",
            "pgup" => "pageup",
            "pgdn" => "pagedown",
            "spacebar" => "space",
            "arrowup" => "up",
            "arrowdown" => "down",
            "arrowleft" => "left",
            "arrowright" => "right",
            "plus" | "equal" => "=",
            "minus" => "-",
            "slash" => "/",
            as_it_is => as_it_is,
        };
        let known = MODIFIERS.iter().chain(&NAMED).find(|key| key.name == name).copied();
        known.or_else(|| {
            let at = if name.len() == 1 { LETTERS_AND_DIGITS.find(name)? } else { return None };
            let name = &LETTERS_AND_DIGITS[at..=at];
            Some(key(name, name.as_bytes()[0].to_ascii_uppercase().into()))
        })
    }
}

/// "ctrl+shift+v" as keys, modifiers first. None when a key is unknown, or there is not exactly one key besides modifiers.
pub fn combo(text: &str) -> Option<Vec<Key>> {
    let mut text = text.trim().to_lowercase();
    // "ctrl++" is Ctrl and the plus key.
    if text.ends_with("++") {
        text.pop();
        text.push('=');
    }
    let mut keys = text.split('+').map(Key::named).collect::<Option<Vec<_>>>()?;
    let place = |key: &Key| MODIFIERS.iter().position(|m| m == key).unwrap_or(MODIFIERS.len());
    keys.sort_by_key(place);
    let is_repeated = keys.iter().enumerate().any(|(i, key)| keys[..i].contains(key));
    let others = keys.iter().filter(|key| place(key) == MODIFIERS.len()).count();
    (!is_repeated && others == 1).then_some(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_codes_of_windows() {
        let code = |name| Key::named(name).map(|k| k.code);
        assert_eq!((code("a"), code("z"), code("0"), code("9")), (Some(0x41), Some(0x5A), Some(0x30), Some(0x39)));
        assert_eq!((code("f1"), code("f12"), code("escape"), code("plus")), (Some(0x70), Some(0x7B), Some(0x1B), Some(0xBB)));
        assert_eq!((code("f13"), code(""), code("ab"), code("é")), (None, None, None, None));
        assert_eq!(Key::named("v"), Some(V));
    }
}
