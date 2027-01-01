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
    /// Whether what a Backspace takes back was typed by FreeStyle just now, into this same control, so it only corrects.
    pub just_typed: bool,
    /// What FreeStyle typed before, as `typed_here` wants it: a number can be typed in parts.
    pub typed_before: String,
    /// What menus and buttons pasted before, from [`Typed::loose`]. It may be in any control.
    pub pasted_somewhere: String,
    /// What is in the control if all of that went into it, each where it came, from [`Typed::if_pasted_here`].
    pub here_with_pastes: String,
    /// Whether what is on the clipboard was put there by FreeStyle's own copying or cutting in this job.
    pub has_own_copy: bool,
    /// All that the line pastes, in one line: the text on the clipboard as often as [`pastes`] says.
    pub pasted: String,
    /// In an app or on a site known for its design canvas, where a nameless surface is that canvas.
    pub is_editor: bool,
    /// Whether the program is one made for design, whose own shortcuts are known.
    pub is_design_app: bool,
    /// Blender deletes with X alone, except while it moves, turns, resizes or extrudes something; then X is the axis.
    pub x_deletes: bool,
}

/// The program that draws the window around Store apps.
pub const FRAME_HOST: &str = "applicationframehost";

/// Programs FreeStyle never works in, whatever was asked: they can change the PC itself or hold secrets.
const BARRED: [&str; 35] = [
    "",
    "fuse",
    // The frame around every Store app, Windows Settings too. It counts as the app in it, and is only met here when that is not known.
    FRAME_HOST,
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

/// What may be pressed in an app made for design, besides what may be in a page. A list here too, because other shortcuts open macro
/// editors and script consoles, or leave the design: other files, printing, settings. Function keys are never among them. Left out on
/// purpose, although design apps have them: ctrl+shift+c, i and j and ctrl+alt+i, which open the developer tools of apps made as pages,
/// and ctrl+pageup and pagedown, which in Blender lead to the workspace with its console.
const DESIGN_CHORDS: [&str; 56] = [
    "ctrl+d",
    "ctrl+e",
    "ctrl+f",
    "ctrl+j",
    "ctrl+l",
    "ctrl+m",
    "ctrl+r",
    "ctrl+s",
    "ctrl+t",
    "ctrl+u",
    "ctrl+1",
    "ctrl+2",
    "ctrl+3",
    "ctrl+4",
    "ctrl+5",
    "ctrl+6",
    "ctrl+7",
    "ctrl+8",
    "ctrl+9",
    "ctrl+;",
    "ctrl+space",
    "ctrl+delete",
    "ctrl+insert",
    "ctrl+shift+a",
    "ctrl+shift+b",
    "ctrl+shift+d",
    "ctrl+shift+e",
    "ctrl+shift+l",
    "ctrl+shift+n",
    "ctrl+shift+r",
    "ctrl+shift+t",
    "ctrl+shift+u",
    "ctrl+shift+,",
    "ctrl+shift+.",
    "ctrl+shift+=",
    "ctrl+shift+-",
    "ctrl+shift+;",
    "ctrl+shift+up",
    "ctrl+shift+down",
    "ctrl+shift+home",
    "ctrl+shift+end",
    "ctrl+alt+0",
    "ctrl+alt+z",
    "ctrl+alt+shift+e",
    "alt+backspace",
    "alt+delete",
    "alt+left",
    "alt+right",
    "alt+up",
    "alt+down",
    "alt+shift+left",
    "alt+shift+right",
    "alt+shift+up",
    "alt+shift+down",
    "alt+shift+=",
    "alt+shift+-",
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
pattern!(DIGITS, r"\d(?:[ -]*\d){12,}");
pattern!(CARD_IN_FIELDS, r"\b(?:[2-6][0-9]{3}\t[0-9]{4}\t[0-9]{4}\t[0-9]{4}|3[0-9]{3}\t[0-9]{6}\t[0-9]{5})\b");
pattern!(COPIES, r"\b(copy|cut|sao chép|cắt)\b");
pattern!(PASTES, r"\b(paste|dán)\b");
// One Backspace takes away one of these. Accents, emoji and other signs of several parts are left out: how many it takes differs by app.
pattern!(TAKEN_BACK_ONE_BY_ONE, r"[^\p{M}\p{C}\p{So}\x{10000}-\x{10FFFF}]");

/// Whether a name holds one of the words. A name Windows cannot read counts as holding them all, so it gets the strictest answer.
fn says(name: &str, words: &Regex) -> bool {
    win::composed(name).is_none_or(|name| words.is_match(&name.to_lowercase()))
}

/// How many steps it takes back in the app, by the shortcut or by a button or menu that says so.
pub fn undoes(act: &Act, at: &Surroundings) -> usize {
    let is_shortcut = match keys_of(act).as_slice() {
        ["alt", "backspace"] => true,
        [held @ .., "z"] => held.contains(&"ctrl") && !held.contains(&"shift"),
        _ => false,
    };
    if is_shortcut { 1 } else { presses(act, at, &UNDO) }
}

/// Whether it copies or cuts, by the shortcut or by a button or menu that says so.
pub fn copies(act: &Act, at: &Surroundings) -> bool {
    matches!(keys_of(act).as_slice(), ["ctrl", "c" | "x" | "insert"] | ["shift", "delete"]) || presses(act, at, &COPIES) > 0
}

/// How often it puts in what is on the clipboard, by the shortcut or by a button or menu that says so. The line "paste" does not: that is
/// Fuse's own design.
pub fn pastes(act: &Act, at: &Surroundings) -> usize {
    let is_shortcut = match keys_of(act).as_slice() {
        [held @ .., "v"] => held.contains(&"ctrl"),
        [held @ .., "insert"] => held.contains(&"shift"),
        _ => false,
    };
    if is_shortcut { 1 } else { presses(act, at, &PASTES) }
}

/// How often it presses a button or menu whose name holds one of the words.
fn presses(act: &Act, at: &Surroundings, words: &Regex) -> usize {
    let is_named = |on: &Control| !holds_content(on) && says(&on.name, words);
    match act {
        Act::Press(keys) => usize::from(keys.last().is_some_and(|key| matches!(key.name, "enter" | "space")) && is_named(&at.focus)),
        // Each space presses the button once more.
        Act::Type(text) if is_named(&at.focus) => text.matches(' ').count(),
        Act::Click { count, .. } if at.places.iter().any(is_named) => *count,
        Act::Drag { .. } => usize::from(at.places.iter().any(is_named)),
        _ => 0,
    }
}

/// How many Backspaces surely take back only this text. When in doubt fewer, and then the user is asked.
pub fn taken_back_by(text: &str) -> usize {
    TAKEN_BACK_ONE_BY_ONE.find_iter(text).count()
}

fn keys_of(act: &Act) -> Vec<&'static str> {
    if let Act::Press(keys) = act { names(keys) } else { vec![] }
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
    if !at.has_own_copy && pastes(act, at) > 0 {
        return refuse("The clipboard holds what the user copied, not you. Copy it yourself first, duplicate it in the app, or type it.");
    }
    let enters = entered(act, at);
    if completes_card_number(enters, at) {
        return refuse(PAYMENT_DETAILS);
    }
    let verdict = match act {
        // The right button only opens a menu.
        Act::Click { button: MouseButton::Right, .. } => Verdict::Allow,
        // Pressing and letting go on a button presses it, however the line calls it. The first of the strictest answers counts.
        Act::Click { .. } | Act::Drag { .. } => {
            let verdicts = at.places.iter().rev().map(|place| pressing(place, at.is_editor));
            verdicts.max_by_key(Verdict::strictness).unwrap_or_else(|| refuse("Nobody said what is there."))
        }
        // A space presses the button that has the keyboard.
        Act::Type(text) if text.contains(' ') => pressing(&at.focus, at.is_editor),
        Act::Press(keys) => chord(&names(keys), at),
        _ => Verdict::Allow,
    };
    if verdict == Verdict::Allow && may_be_card_number(enters, act, at) { ask("Put a long number in here?") } else { verdict }
}

/// What gets into the control that has the keyboard. Typed text has no line breaks and tabs: those are pressed, and judged, on their own.
fn entered<'a>(act: &'a Act, at: &'a Surroundings) -> &'a str {
    match act {
        _ if pastes(act, at) > 0 => &at.pasted,
        Act::Type(text) => text,
        Act::Press(keys) => match keys.as_slice() {
            [key] if key.name.len() == 1 => key.name,
            _ => "",
        },
        _ => "",
    }
}

const PAYMENT_DETAILS: &str = "This looks like payment details. Fuse never enters those.";

/// Why nothing may get into the control that has the keyboard, however it would: typed, pasted, or one key at a time.
fn keeps_out(act: &Act, focus: &Control) -> Option<&'static str> {
    let keys = keys_of(act);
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
    says(&focus.name, &CARD_FIELD).then_some(PAYMENT_DETAILS)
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
    let is_known =
        PAGE_CHORDS.contains(&chord.as_str()) || at.site.is_none() && at.is_design_app && DESIGN_CHORDS.contains(&chord.as_str());
    if is_function_key || is_shortcut && !is_known {
        return refuse(if at.site.is_some() {
            format!("{chord} may belong to the browser. Use the page's own buttons.")
        } else {
            format!("{chord} may open something outside the design. Use the app's own buttons.")
        });
    }
    match *key {
        "enter" if !held.is_empty() && !held.contains(&"shift") => ask("Send this?"),
        "enter" => enter(&at.focus, at.is_editor),
        "space" => pressing(&at.focus, at.is_editor),
        // With Ctrl it takes a whole word, which may have begun before.
        "backspace" if held.is_empty() && at.just_typed => Verdict::Allow,
        "delete" | "backspace" => ask("Delete what is selected?"),
        "x" if held.is_empty() && at.x_deletes => ask("Delete what is selected?"),
        "x" if chord == "ctrl+x" => ask("Cut what is selected?"),
        _ => Verdict::Allow,
    }
}

fn shown(name: &str) -> String {
    text::cut(name, 80, 80)
}

/// Whether the text is a card number, or makes one of what was typed before it.
fn completes_card_number(text: &str, at: &Surroundings) -> bool {
    let (before, somewhere) = (&at.typed_before, &at.pasted_somewhere);
    // What was pasted somewhere is never only read as part of it: when it is not, it must not hide the number.
    let here = before.rsplit(['\t', '\n']).next().unwrap_or_default();
    let readings = [
        format!("{before}{text}"),
        format!("{before}{somewhere}{text}"),
        format!("{somewhere}{here}{text}"),
        format!("{}{text}", at.here_with_pastes),
    ];
    has_card_number(text) || digits_in(text) > 0 && readings.iter().any(|reading| has_card_number(reading))
}

fn digits_in(text: &str) -> usize {
    text.chars().filter(char::is_ascii_digit).count()
}

/// 13 to 19 digits that pass the card check, however they are spaced, or in groups over fields of their own.
fn has_card_number(text: &str) -> bool {
    let text = text.replace(MOVED, "");
    let digits_of = |found: regex::Match| -> Vec<u32> { found.as_str().chars().filter_map(|c| c.to_digit(10)).collect() };
    // Other digits around it, which may be deleted later, do not hide one.
    let holds_one = |digits: Vec<u32>| {
        passes_check(&digits) || (13..=19).any(|length| digits.windows(length).any(|some| is_issued(some) && passes_check(some)))
    };
    DIGITS.find_iter(&text).any(|found| holds_one(digits_of(found)))
        || CARD_IN_FIELDS.find_iter(&text).any(|found| passes_check(&digits_of(found)))
}

fn passes_check(digits: &[u32]) -> bool {
    if !(13..=19).contains(&digits.len()) || digits.iter().all(|d| *d == digits[0]) {
        return false;
    }
    let doubled = |d: u32| if d * 2 > 9 { d * 2 - 9 } else { d * 2 };
    let sum: u32 = digits.iter().rev().enumerate().map(|(i, d)| if i % 2 == 0 { *d } else { doubled(*d) }).sum();
    sum % 10 == 0
}

/// Whether cards that begin like this have this many digits.
fn is_issued(digits: &[u32]) -> bool {
    match digits[0] {
        2 | 5 => digits.len() == 16,
        3 => (14..=16).contains(&digits.len()),
        4 => matches!(digits.len(), 13 | 16 | 19),
        6 => digits.len() >= 16,
        _ => false,
    }
}

/// Once the cursor was moved, or a menu pasted, nobody can say where digits went between those before, only that there are enough of them
/// for a card number.
fn may_be_card_number(text: &str, act: &Act, at: &Surroundings) -> bool {
    let somewhere = digits_in(&at.pasted_somewhere);
    if digits_in(text) > 0 && (somewhere > 0 || goes_somewhere(act, &at.focus)) {
        return digits_in(&at.typed_before) + somewhere + digits_in(text) >= 13;
    }
    let all = format!("{}{text}", at.typed_before);
    let line = all.rsplit('\n').next().unwrap_or_default();
    if !line.contains(MOVED) || digits_in(text) == 0 {
        return false;
    }
    let fields = line.split('\t').map(digits_in);
    let counts: Vec<usize> = fields.filter(|count| *count > 0).collect();
    let Some(here) = counts.last() else { return false };
    // One group in each field, with whatever else was filled in between.
    let has_groups_of_four = *here == 4 && counts.iter().filter(|count| **count == 4).count() >= 4;
    let has_groups_of_amex = [4, 6, 5].contains(here) && [4, 6, 5].iter().all(|group| counts.contains(group));
    *here >= 13 || has_groups_of_four || has_groups_of_amex
}

/// Stands in [`Typed`] where the cursor may have been moved.
const MOVED: char = '\u{1}';

/// What FreeStyle typed so far in this job, kept as long as it could be the start of a card number. Never logged.
#[derive(Default)]
pub struct Typed {
    /// What is in the fields left since the last Enter, the latest last. Going back to one goes on with what is in it.
    left: Vec<Left>,
    /// Where the text goes now, and what is there.
    now: Option<(Control, String)>,
    /// What is there if all that was pasted since went there too.
    now_with_pastes: String,
    /// What menus and buttons pasted since, into nobody knows which control. Kept apart from what is known to be in one.
    loose: String,
    /// The field a Tab just left. When the next one is called the same, it is another field all the same.
    tabbed: Option<Control>,
    /// The keyboard went on since the last text, so after a Tab it may be in any field, also one it was in before.
    is_lost: bool,
    /// How many Backspaces take back only what was typed just now.
    taken_back: usize,
}

/// A field the keyboard left.
struct Left {
    into: Control,
    text: String,
    /// [`Typed::now_with_pastes`] as it was, and how much of [`Typed::loose`] is in it.
    with_pastes: String,
    pasted: usize,
}

impl Typed {
    /// What the rules need to know when the keyboard is in `focus`: a tab between two fields, a line break where a new number starts, and
    /// all that is in `focus` at the end.
    pub fn before(&self, focus: &Control) -> String {
        if is_pressed(focus) {
            return self.so_far();
        }
        let own = if self.is_in(focus) { self.now.as_ref().map_or(String::new(), |now| now.1.clone()) } else { self.begun_in(focus) };
        let mut others: Vec<&str> =
            self.left.iter().filter(|field| self.is_new(focus) || field.into != *focus).map(|field| field.text.as_str()).collect();
        others.extend(self.now.iter().filter(|now| now.0 != *focus && is_field(&now.0)).map(|now| now.1.as_str()));
        let gap = if others.is_empty() { "" } else { gap_before(focus) };
        format!("{}{gap}{own}", others.join("\t"))
    }
    /// The same when nobody knows which control it will go into.
    pub fn so_far(&self) -> String {
        match &self.now {
            Some((into, _)) => self.before(into),
            None => self.left.iter().map(|field| format!("{}\t", field.text)).collect(),
        }
    }
    pub fn loose(&self) -> &str {
        &self.loose
    }
    /// What `focus` holds if all pastes went into it; without one, the control the text goes into now.
    pub fn if_pasted_here(&self, focus: Option<&Control>) -> String {
        match focus.filter(|focus| !is_pressed(focus) && !self.is_in(focus)) {
            Some(other) => self.begun_with_pastes(other),
            None if self.now.is_some() => self.now_with_pastes.clone(),
            None => self.loose.clone(),
        }
    }

    fn is_in(&self, focus: &Control) -> bool {
        self.now.as_ref().is_some_and(|now| now.0 == *focus)
    }
    fn is_new(&self, focus: &Control) -> bool {
        self.tabbed.as_ref() == Some(focus)
    }
    /// What is already in a control the keyboard comes to.
    fn begun_in(&self, focus: &Control) -> String {
        self.back_in(focus).map(|field| format!("{}{MOVED}", field.text)).collect()
    }
    /// The same if all pastes went there: each where it came, and those since it was left at the end.
    fn begun_with_pastes(&self, focus: &Control) -> String {
        let pasted = self.back_in(focus).map(|field| field.pasted).max().unwrap_or_default();
        self.back_in(focus).map(|field| field.with_pastes.as_str()).chain([&self.loose[pasted..]]).collect()
    }
    fn back_in(&self, focus: &Control) -> impl Iterator<Item = &Left> {
        self.left.iter().filter(|field| field.into == *focus && !self.is_new(focus))
    }

    pub fn is_taken_back_in(&self, focus: &Control) -> bool {
        self.taken_back > 0 && self.is_in(focus)
    }

    /// Notes what was done with the keyboard in `focus`, or with the mouse at `places`.
    pub fn note(&mut self, act: &Act, focus: &Control, places: &[Control]) {
        let taken_back = std::mem::take(&mut self.taken_back);
        let is_same = self.is_in(focus);
        match (act, keys_of(act).as_slice()) {
            (Act::Type(text), _) => {
                self.put(focus, text);
                // What a button took cannot be taken back from the control before it.
                let earlier = if is_same { taken_back } else { 0 };
                self.taken_back = if self.is_in(focus) { taken_back_by(text) + earlier } else { 0 };
            }
            (_, ["backspace"]) if is_same => {
                self.taken_back = taken_back.saturating_sub(1);
                // Taking back what lies between two halves of a number joins them.
                if let Some((_, text)) = &mut self.now
                    && !text.ends_with(MOVED)
                {
                    let before = text.len();
                    if text.pop().is_some_and(|last| !last.is_ascii()) {
                        text.truncate(text.trim_end_matches(|c: char| !c.is_ascii()).len());
                    }
                    // Both end with what was typed last.
                    self.now_with_pastes.truncate(self.now_with_pastes.len() - (before - text.len()));
                }
            }
            (_, ["tab"]) => {
                self.leave();
                // After a second one the keyboard may be back where it was, however many follow.
                self.tabbed = if self.is_lost { None } else { Some(focus.clone()) };
                self.is_lost = true;
            }
            (_, ["shift", "tab"]) => {
                self.moved();
                self.leave();
            }
            // On a menu or a button these press it, and nothing gets into it.
            (_, ["enter" | "space"]) if is_pressed(focus) => self.moved(),
            (_, ["enter"]) => *self = Self::default(),
            (_, ["space"]) => self.put(focus, " "),
            (_, [key]) if key.len() == 1 => self.put(focus, key),
            // Whatever sign that makes, it is no digit.
            (_, ["shift", key]) if key.len() == 1 => self.put(focus, "!"),
            // Another place on a canvas is another text. A field stays the same field wherever it is clicked, and a menu or a button leaves
            // the cursor where it was.
            (Act::Click { button: MouseButton::Left, .. } | Act::Drag { .. }, _)
                if !places.iter().any(is_pressed) && self.now.as_ref().is_some_and(|now| !is_field(&now.0)) =>
            {
                self.now = None;
            }
            (Act::Click { .. } | Act::Drag { .. }, _) => self.moved(),
            // These leave the cursor where it is, or make the next text take the place of all before it.
            (_, ["ctrl", "a" | "b" | "c" | "i"]) => {}
            (Act::Press(_), _) => self.moved(),
            _ => {}
        }
    }

    /// Notes what a line pasted, after [`Self::note`]. A menu or a button that pastes puts it where the keyboard was before, which may be a
    /// control nothing was typed in yet.
    pub fn note_pasted(&mut self, text: &str, act: &Act, focus: &Control) {
        if text.is_empty() {
            return;
        }
        if goes_somewhere(act, focus) { self.lose(text) } else { self.put(focus, text) }
    }
    /// Notes what went into nobody knows which control.
    fn lose(&mut self, text: &str) {
        self.moved();
        self.loose.push_str(text);
        self.now_with_pastes.push_str(text);
    }

    fn put(&mut self, focus: &Control, text: &str) {
        // A button takes no text. It presses it, or the program does something with it elsewhere.
        if is_pressed(focus) {
            return self.lose(text);
        }
        if !self.is_in(focus) {
            let (begun, with_pastes) = (self.begun_in(focus), self.begun_with_pastes(focus));
            self.leave();
            if !self.is_new(focus) {
                self.left.retain(|field| field.into != *focus);
            }
            self.now_with_pastes = with_pastes;
            self.now = Some((focus.clone(), begun));
        }
        (self.tabbed, self.is_lost) = (None, false);
        if let Some(now) = &mut self.now {
            now.1.push_str(text);
            self.now_with_pastes.push_str(text);
        }
    }
    fn leave(&mut self) {
        let with_pastes = std::mem::take(&mut self.now_with_pastes);
        if let Some((into, text)) = self.now.take().filter(|now| is_field(&now.0)) {
            self.left.push(Left { into, text, with_pastes, pasted: self.loose.len() });
        }
    }
    /// The cursor may be somewhere else now, back in the field a Tab left too.
    fn moved(&mut self) {
        (self.tabbed, self.is_lost) = (None, true);
        if let Some(text) = self.now.as_mut().map(|now| &mut now.1).or(self.left.last_mut().map(|field| &mut field.text))
            && !text.is_empty()
            && !text.ends_with(MOVED)
        {
            text.push(MOVED);
        }
    }
}

/// Whether what it pastes or types goes to nobody knows which control: a menu or a button puts it where the keyboard was before.
fn goes_somewhere(act: &Act, focus: &Control) -> bool {
    !matches!(act, Act::Type(_) | Act::Press(_)) || is_pressed(focus)
}

/// Whether Enter and Space press it rather than get into it.
fn is_pressed(on: &Control) -> bool {
    !holds_content(on) && !is_field(on) && on.kind != SURFACE
}

fn is_field(on: &Control) -> bool {
    matches!(on.kind, "Edit" | "ComboBox" | "Spinner")
}

/// Pages ask for a card number in one field or in several, one after the other. Numbers in other places have nothing to do with each other.
fn gap_before(field: &Control) -> &'static str {
    if is_field(field) { "\t" } else { "\n" }
}

#[cfg(test)]
mod tests;
