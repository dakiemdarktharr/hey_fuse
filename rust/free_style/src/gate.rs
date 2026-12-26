//! The rules no plan can talk its way around, because text on the screen may have steered the plan: Fuse never pays, signs in, types
//! into a password field or leaves the window it was called for, and asks before it sends, publishes or deletes. After freefall's
//! clients/brain/gate (MIT), narrowed to design work: FreeStyle cannot reach a terminal or the Run box at all.

use std::sync::LazyLock;

use fuse_contracts::DesignApp;
use regex::Regex;

use crate::address::is_same_site;
use crate::controls::{Control, SURFACE};
use crate::keys::Key;
use crate::lines::{Act, MouseButton};
use crate::{text, win};

/// From free to never.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// The question the user reads.
    Ask(String),
    /// What is told back to Claude and logged.
    Refuse(String),
}

impl Verdict {
    fn strictness(&self) -> u8 {
        match self {
            Self::Allow => 0,
            Self::Ask(_) => 1,
            Self::Refuse(_) => 2,
        }
    }
}

fn ask(question: impl Into<String>) -> Verdict {
    Verdict::Ask(question.into())
}
fn refuse(reason: impl Into<String>) -> Verdict {
    Verdict::Refuse(reason.into())
}

/// Where a line acts, read right before it does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surroundings {
    /// The controls under the pointer: one, or both ends of a drag.
    pub places: Vec<Control>,
    /// The control that has the keyboard, for lines that use it.
    pub focus: Control,
    /// In a browser, the one site the work is on; None in other apps.
    pub site: Option<String>,
    /// Whether the line before this one typed text, so a Backspace only corrects it.
    pub just_typed: bool,
    /// In an app or on a site known for its design canvas, where a nameless surface is that canvas.
    pub is_editor: bool,
}

/// Programs FreeStyle never works in, whatever was asked: they can change the PC itself or hold secrets.
const BARRED: [&str; 34] = [
    "",
    "fuse",
    "explorer",
    "cmd",
    "powershell",
    "pwsh",
    "powershell_ise",
    "windowsterminal",
    "openconsole",
    "conhost",
    "wsl",
    "bash",
    "mintty",
    "wezterm-gui",
    "alacritty",
    "putty",
    "regedit",
    "mmc",
    "taskmgr",
    "systemsettings",
    "control",
    "msconfig",
    "securityhealthui",
    "consent",
    "credentialuibroker",
    "gpedit",
    "1password",
    "bitwarden",
    "keepass",
    "keepassxc",
    "lastpass",
    "dashlane",
    "nordpass",
    "proton pass",
];

/// Apps made for design. Any other is worked in only after the user agreed to it by name.
const DESIGN: [&str; 22] = [
    "powerpnt",
    "blender",
    "figma",
    "canva",
    "mspaint",
    "photoshop",
    "illustrator",
    "indesign",
    "adobe xd",
    "xd",
    "affinity",
    "designer",
    "photo",
    "publisher",
    "inkscape",
    "gimp",
    "krita",
    "penpot",
    "sketchup",
    "framer",
    "lunacy",
    "winword",
];

/// Kinds that hold content rather than do something when pressed.
fn holds_content(on: &Control) -> bool {
    const KINDS: [&str; 18] = [
        "",
        "Text",
        "Document",
        "Edit",
        "Image",
        "Pane",
        "Window",
        "Group",
        "Table",
        "Header",
        "Custom",
        "List",
        "Tree",
        "ToolBar",
        "ScrollBar",
        "Thumb",
        "Slider",
        "Spinner",
    ];
    KINDS.contains(&on.kind)
}

/// What may be pressed in a browser. A list of what is known to stay in the page, because browsers have more shortcuts of their own
/// than anyone could name. Nothing here leaves the page, opens a tab or a tool, or saves something in any of them when the page does
/// not take it; at worst it opens the find bar, and what comes after is then refused because the keyboard is no longer in the page.
const PAGE_CHORDS: [&str; 33] = [
    "ctrl+a",
    "ctrl+b",
    "ctrl+c",
    "ctrl+g",
    "ctrl+i",
    "ctrl+v",
    "ctrl+x",
    "ctrl+y",
    "ctrl+z",
    "ctrl+0",
    "ctrl+=",
    "ctrl+-",
    "ctrl+/",
    "ctrl+\\",
    "ctrl+'",
    "ctrl+[",
    "ctrl+]",
    "ctrl+enter",
    "ctrl+backspace",
    "ctrl+left",
    "ctrl+right",
    "ctrl+up",
    "ctrl+down",
    "ctrl+home",
    "ctrl+end",
    "ctrl+shift+g",
    "ctrl+shift+v",
    "ctrl+shift+z",
    "ctrl+shift+[",
    "ctrl+shift+]",
    "ctrl+shift+left",
    "ctrl+shift+right",
    "ctrl+alt+g",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Allow,
    /// The user agrees to this program first, once per job.
    Ask,
    /// Final.
    Refuse,
}

/// Whether Fuse may work in a program, by its process name.
pub fn work_in(process: &str, app: DesignApp) -> Leave {
    let process = process.to_lowercase();
    if BARRED.contains(&process.as_str()) {
        Leave::Refuse
    } else if app != DesignApp::Unknown || DESIGN.contains(&process.as_str()) {
        Leave::Allow
    } else {
        Leave::Ask
    }
}

macro_rules! pattern {
    ($name:ident, $pattern:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("a fixed pattern"));
    };
}
pattern!(
    MONEY,
    r"\b(buy|pay|payment|purchase|checkout|check\s?out|place (the |your )?order|order now|subscribe|upgrade|add to (cart|bag)|start (my |your )?(free )?trial|donate|mua|thanh toán|đặt hàng|nâng cấp|nạp tiền)\b"
);
pattern!(
    ACCOUNT,
    r"\b(log|sign)[\s-]?(in|out|up|on|off)\b|\bcontinue with (google|apple|microsoft|facebook|github|email)\b|\b(đăng nhập|đăng xuất|đăng ký)\b"
);
pattern!(SENDS, r"\b(send|post|publish|submit|share|invite|tweet|reply|deploy|go live|gửi|đăng|xuất bản|chia sẻ|mời|nộp)\b");
pattern!(
    DELETES,
    r"\b(delete|erase|discard|empty trash|move to trash|don't save|remove (file|page|project|member|account)|xóa|xoá|hủy bỏ|không lưu)\b"
);
pattern!(UNDO, r"\b(undo|step back(ward)?|revert|hoàn tác)\b");
pattern!(MESSAGE, r"\b(message|comment|reply|chat|post|tweet|email|mail|compose|tin nhắn|bình luận|trả lời)\b");
pattern!(CARD_FIELD, r"\b(card number|cardnumber|cvv|cvc|security code|expiry|expiration|iban|số thẻ)\b");
pattern!(DIGITS, r"\d(?:[ -]?\d){12,18}");

/// Whether a name holds one of the words. A name Windows cannot read counts as holding them all, so it gets the strictest answer.
fn says(name: &str, words: &Regex) -> bool {
    win::composed(name).is_none_or(|name| words.is_match(&name.to_lowercase()))
}

/// How many steps it takes back in the app, by the shortcut or by a button or menu that says so.
pub fn undoes(act: &Act, at: &Surroundings) -> usize {
    let is_undo = |on: &Control| !holds_content(on) && says(&on.name, &UNDO);
    match act {
        Act::Press(keys) => match names(keys).as_slice() {
            [.., "enter" | "space"] => usize::from(is_undo(&at.focus)),
            ["alt", "backspace"] => 1,
            [held @ .., "z"] => usize::from(held.contains(&"ctrl") && !held.contains(&"shift")),
            _ => 0,
        },
        // Each space presses the button once more.
        Act::Type(text) if is_undo(&at.focus) => text.matches(' ').count(),
        Act::Click { count, .. } if at.places.iter().any(is_undo) => *count,
        Act::Drag { .. } => usize::from(at.places.iter().any(is_undo)),
        _ => 0,
    }
}

fn names(keys: &[Key]) -> Vec<&'static str> {
    keys.iter().map(|key| key.name).collect()
}

pub fn judge(act: &Act, at: &Surroundings) -> Verdict {
    let uses_keys = matches!(act, Act::Type(_) | Act::Press(_) | Act::Paste);
    if let Some(site) = &at.site {
        let is_outside = |on: &Control| !on.site.as_ref().is_some_and(|there| is_same_site(there, site));
        if at.places.iter().any(is_outside) || uses_keys && is_outside(&at.focus) {
            return refuse("That belongs to the browser or to another site. Stay in the page.");
        }
    }
    if uses_keys && let Some(why) = keeps_out(act, &at.focus) {
        return refuse(why);
    }
    match act {
        // The right button only opens a menu.
        Act::Click { button: MouseButton::Right, .. } => Verdict::Allow,
        // Pressing and letting go on a button presses it, however the line calls it. The first of the strictest answers counts.
        Act::Click { .. } | Act::Drag { .. } => {
            let verdicts = at.places.iter().rev().map(|place| pressing(place, at.is_editor));
            verdicts.max_by_key(Verdict::strictness).unwrap_or_else(|| refuse("Nobody said what is there."))
        }
        Act::Type(text) => typing(text, at),
        Act::Press(keys) => chord(&names(keys), at),
        _ => Verdict::Allow,
    }
}

/// Why nothing may get into the control that has the keyboard, however it would: typed, pasted, or one key at a time.
fn keeps_out(act: &Act, focus: &Control) -> Option<&'static str> {
    let keys = if let Act::Press(keys) = act { names(keys) } else { vec![] };
    if matches!(keys.as_slice(), ["tab"] | ["shift", "tab"]) {
        return None;
    }
    if focus.is_password {
        return Some("This is a password field. The user types passwords themselves.");
    }
    // In an open menu a letter runs the command it stands for, whatever the highlighted one is called.
    let is_letter = matches!(act, Act::Type(_)) || matches!(keys.as_slice(), [key] | ["shift", key] if key.len() == 1);
    if matches!(focus.kind, "MenuItem" | "Menu" | "MenuBar") && is_letter {
        return Some("A letter in an open menu runs a command unseen. Click the command instead.");
    }
    says(&focus.name, &CARD_FIELD).then_some("This looks like payment details. Fuse never enters those.")
}

fn pressing(on: &Control, is_editor: bool) -> Verdict {
    let named = pressing_named(on);
    let is_nameless = on.is_under_layer || on.kind == SURFACE;
    if !is_editor && is_nameless && named == Verdict::Allow { ask("Press something that doesn't say what it does?") } else { named }
}

fn pressing_named(on: &Control) -> Verdict {
    if on.kind == SURFACE || holds_content(on) {
        return Verdict::Allow;
    }
    let shown = shown(&on.name);
    if on.name.trim().is_empty() {
        let is_button = matches!(on.kind, "Button" | "Hyperlink" | "MenuItem" | "SplitButton");
        return if is_button { ask("Press a button that doesn't say what it does?") } else { Verdict::Allow };
    }
    if says(&on.name, &MONEY) {
        refuse(format!("\"{shown}\" looks like paying. Fuse never pays; leave it to the user."))
    } else if says(&on.name, &ACCOUNT) {
        refuse(format!("\"{shown}\" signs in or out. The user does that themselves."))
    } else if says(&on.name, &SENDS) || says(&on.name, &DELETES) {
        ask(format!("Press \"{shown}\"?"))
    } else {
        Verdict::Allow
    }
}

/// `text` has no line breaks and tabs: those are pressed, and judged, on their own.
fn typing(text: &str, at: &Surroundings) -> Verdict {
    if has_card_number(text) {
        return refuse("This looks like payment details. Fuse never enters those.");
    }
    // A space presses the button that has the keyboard.
    if text.contains(' ') { pressing(&at.focus, at.is_editor) } else { Verdict::Allow }
}

fn enter(on: &Control, is_editor: bool) -> Verdict {
    if holds_content(on) && says(&on.name, &MESSAGE) {
        ask(format!("Send what is written in \"{}\"?", shown(&on.name)))
    } else {
        pressing(on, is_editor)
    }
}

fn chord(keys: &[&str], at: &Surroundings) -> Verdict {
    let chord = keys.join("+");
    if keys.contains(&"win") {
        return refuse("Windows shortcuts leave the design. Stay in this window.");
    }
    if matches!(
        chord.as_str(),
        "alt+f4"
            | "ctrl+w"
            | "ctrl+f4"
            | "ctrl+q"
            | "ctrl+shift+w"
            | "ctrl+shift+q"
            | "alt+tab"
            | "alt+shift+tab"
            | "alt+esc"
            | "ctrl+esc"
            | "ctrl+shift+esc"
            | "alt+space"
    ) {
        return refuse(format!("{chord} closes or leaves this window."));
    }
    let [held @ .., key] = keys else { return Verdict::Allow };
    // They open menus and the letters over a ribbon, where the next key runs a command unseen.
    if *key == "f10" || held.first() == Some(&"alt") && key.len() == 1 {
        return refuse(format!("{chord} opens a menu by letter. Click the menu instead."));
    }
    let is_function_key = key.len() > 1 && key.starts_with('f');
    let is_shortcut = held.iter().any(|key| matches!(*key, "ctrl" | "alt"));
    if at.site.is_some() && (is_function_key || is_shortcut && !PAGE_CHORDS.contains(&chord.as_str())) {
        return refuse(format!("{chord} may belong to the browser. Use the page's own buttons."));
    }
    match *key {
        "enter" if !held.is_empty() && !held.contains(&"shift") => ask("Send this?"),
        "enter" => enter(&at.focus, at.is_editor),
        "space" => pressing(&at.focus, at.is_editor),
        "backspace" if at.just_typed => Verdict::Allow,
        "delete" | "backspace" => ask("Delete what is selected?"),
        "x" if chord == "ctrl+x" => ask("Cut what is selected?"),
        _ => Verdict::Allow,
    }
}

fn shown(name: &str) -> String {
    text::cut(name, 80, 80)
}

/// 13 to 19 digits that pass the card check, however they are spaced.
fn has_card_number(text: &str) -> bool {
    DIGITS.find_iter(text).any(|found| {
        let digits: Vec<u32> = found.as_str().chars().filter_map(|c| c.to_digit(10)).collect();
        if !(13..=19).contains(&digits.len()) || digits.iter().all(|d| *d == digits[0]) {
            return false;
        }
        let doubled = |d: u32| if d * 2 > 9 { d * 2 - 9 } else { d * 2 };
        let sum: u32 = digits.iter().rev().enumerate().map(|(i, d)| if i % 2 == 0 { *d } else { doubled(*d) }).sum();
        sum % 10 == 0
    })
}

#[cfg(test)]
mod tests;
