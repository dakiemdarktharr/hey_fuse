//! One command per line, read as soon as the line is complete. The grammar and its forgiving clean-up follow freefall's
//! clients/brain/lines (MIT, walidboulanouar/freefall); see THIRD_PARTY_NOTICES.md. What FreeStyle has no use for was left out:
//! keys and buttons stay down only within one line, so a stop never leaves something held.

use std::sync::LazyLock;
use std::time::Duration;

use fuse_contracts::PixelPoint;
use regex::Regex;

use crate::keys::{self, Key};
use crate::text;

const MAX_WAIT_MS: i32 = 10_000;
const MAX_TYPE_CHARS: usize = 2_000;
const MAX_SAY_CHARS: usize = 200;
const MAX_NOTCHES: i32 = 20;

/// A place on the screenshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// A listed control.
    Element(i32),
    /// A pixel of the image.
    Pixel(PixelPoint),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Move(Spot),
    Click {
        at: Spot,
        button: MouseButton,
        count: usize,
        shift: bool,
    },
    Drag {
        from: Spot,
        to: Spot,
        shift: bool,
    },
    /// Wheel notches to the right and down.
    Scroll {
        at: Spot,
        right: i32,
        down: i32,
    },
    Type(String),
    /// Modifiers first; the last is the only other key.
    Press(Vec<Key>),
    Wait(Duration),
    /// Puts the design Fuse holds on the canvas in front.
    Paste,
    /// A few words for the user about what is happening.
    Say(String),
    /// The next line sends, publishes or deletes something, so the user is asked this first.
    AskFirst(String),
    Done(String),
    Stuck(String),
    /// A line that is meant as a command but cannot be run. It is told back and nothing happens.
    Rejected {
        /// What it tried to do; what it tried to type stays out of the log.
        verb: &'static str,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub act: Act,
    /// The line as it was understood, for the log and for what is told back.
    pub text: String,
}

fn fixed(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern")
}

static LEAD: LazyLock<Regex> = LazyLock::new(|| fixed(r"^\s*(?:[-*•>]+\s+|\d+[.)]\s+|`+)"));
static CALL: LazyLock<Regex> = LazyLock::new(|| fixed(r"^([A-Za-z_]+)\((.*)\)\s*;?$"));
static VERB: LazyLock<Regex> = LazyLock::new(|| fixed(r"(?s)^([A-Za-z_]+)\b(.*)$"));
/// Emoji go too: the C# version sees them as two halves of a character, which it takes out.
static UNSEEN: LazyLock<Regex> = LazyLock::new(|| fixed(r"[\p{C}\p{Zl}\p{Zp}\s\x{10000}-\x{10FFFF}]+"));

/// None for empty lines, comments and prose. The numbers are the size of the picture.
pub fn parse(line: &str, width: i32, height: i32) -> Option<Line> {
    let text = clean(line);
    if text.is_empty() || text.starts_with('#') || text.starts_with("//") {
        return None;
    }
    let found = VERB.captures(&text)?;
    let (word, rest) = (&found[1], found[2].trim());
    let written = word.to_ascii_lowercase();
    let verb = verb_of(&written)?;
    // "Type the headline into..." is a sentence, not a command.
    let is_prose = word.starts_with(|c: char| c.is_ascii_uppercase());

    let plain: String = rest.chars().map(straight).collect();
    let act = match verb {
        "type" | "say" | "ask" | "done" | "stuck" => words(verb, rest, is_prose),
        "paste" if is_prose && !rest.is_empty() => return None,
        "paste" => Ok(Some(Act::Paste)),
        "wait" => wait(&plain).map(Some),
        "press" => press(&plain).map(Some),
        _ => pointed(verb, &written, &plain, width, height).map(Some),
    };
    let act = match act {
        Ok(act) => act?,
        Err(_) if is_prose => return None,
        Err(reason) => Act::Rejected { verb, reason },
    };
    Some(Line { act, text })
}

fn verb_of(written: &str) -> Option<&'static str> {
    Some(match written {
        "move" | "hover" | "mouse_move" => "move",
        "click" | "rightclick" | "right_click" => "click",
        "double" | "doubleclick" | "double_click" | "dblclick" => "double",
        "drag" => "drag",
        "scroll" => "scroll",
        "type" | "write" => "type",
        "press" | "key" | "hotkey" | "keypress" => "press",
        "wait" | "sleep" => "wait",
        "paste" => "paste",
        "say" => "say",
        "ask" | "confirm" => "ask",
        "done" | "finish" => "done",
        "stuck" | "fail" => "stuck",
        _ => return None,
    })
}

fn words(verb: &str, rest: &str, is_prose: bool) -> Result<Option<Act>, String> {
    // Only the quotes around the text belong to the command. Those within it are the user's typography.
    let rest = with_straight_ends(rest.strip_prefix(':').map_or(rest, str::trim));
    let quoted = unquoted(&rest);
    if quoted.is_none() {
        if is_prose {
            return Ok(None);
        }
        if rest.starts_with(['"', '\'']) {
            return Err("the quoted text never ends".into());
        }
        if verb == "type" {
            return Err("type needs quoted text: type \"text\"".into());
        }
    }
    let text = quoted.unwrap_or(rest);
    let is_blank = text.trim().is_empty();
    Ok(Some(match verb {
        "type" if text.is_empty() => return Err("type needs text".into()),
        "type" if text::length(&text) > MAX_TYPE_CHARS => return Err(format!("type at most {MAX_TYPE_CHARS} characters at a time")),
        "type" => Act::Type(text),
        "say" if is_blank => return Ok(None),
        "say" => Act::Say(short(&text)),
        "ask" if is_blank => return Err("ask needs the question".into()),
        "ask" => Act::AskFirst(short(&text)),
        "done" => Act::Done(short(&text)),
        _ => Act::Stuck(short(&text)),
    }))
}

fn wait(rest: &str) -> Result<Act, String> {
    match parts(rest).next().map(number) {
        Some(Some(ms @ 0..=MAX_WAIT_MS)) => Ok(Act::Wait(Duration::from_millis(ms.unsigned_abs().into()))),
        Some(Some(_)) => Err(format!("wait takes 0 to {MAX_WAIT_MS} ms")),
        _ => Err("wait needs milliseconds".into()),
    }
}

fn press(rest: &str) -> Result<Act, String> {
    let Some(first) = parts(rest).next() else { return Err("press needs a key, such as press ctrl+v".into()) };
    let names = if rest.contains('+') { rest.replace(' ', "") } else { first.into() };
    keys::combo(&names).map(Act::Press).ok_or_else(|| format!("unknown key in \"{}\"", short(rest)))
}

/// The commands that start with a place.
fn pointed(verb: &str, written: &str, rest: &str, width: i32, height: i32) -> Result<Act, String> {
    let parts: Vec<&str> = parts(rest).collect();
    let mut left = parts.as_slice();
    let at = spot(&mut left, verb, width, height)?;
    match verb {
        "move" => Ok(Act::Move(at)),
        "scroll" => {
            let notches = |i: usize| left.get(i).copied().and_then(number);
            let (Some(right), Some(down)) = (notches(0), notches(1)) else {
                return Err("scroll needs X Y RIGHT DOWN, in wheel notches".into());
            };
            if right.abs().max(down.abs()) > MAX_NOTCHES {
                return Err(format!("scroll at most {MAX_NOTCHES} notches"));
            }
            Ok(Act::Scroll { at, right, down })
        }
        "drag" => {
            let to = spot(&mut left, verb, width, height).map_err(|why| why.replace("drag needs X Y", "drag needs X1 Y1 X2 Y2"))?;
            match left.first() {
                None => Ok(Act::Drag { from: at, to, shift: false }),
                Some(option) if option.eq_ignore_ascii_case("shift") => Ok(Act::Drag { from: at, to, shift: true }),
                Some(option) => Err(format!("unknown drag option \"{}\"", short(option))),
            }
        }
        _ => {
            let button = if matches!(written, "rightclick" | "right_click") { MouseButton::Right } else { MouseButton::Left };
            click(at, button, if verb == "double" { 2 } else { 1 }, left)
        }
    }
}

fn click(at: Spot, mut button: MouseButton, mut count: usize, options: &[&str]) -> Result<Act, String> {
    let mut shift = false;
    // "click #12 Save": the name of the control repeated after its number, also when it is called Right or Middle. Options are small.
    if matches!(at, Spot::Element(_)) && options.first().is_some_and(|name| starts_like_a_name(name)) {
        return Ok(Act::Click { at, button, count, shift });
    }
    for (i, option) in options.iter().enumerate() {
        match option.to_lowercase().as_str() {
            "left" => button = MouseButton::Left,
            "right" => button = MouseButton::Right,
            "middle" => button = MouseButton::Middle,
            "shift" => shift = true,
            "x1" => count = 1,
            "x2" => count = 2,
            "x3" => count = 3,
            // A name in small letters.
            _ if i == 0 && matches!(at, Spot::Element(_)) => break,
            _ => return Err(format!("unknown click option \"{}\"", short(option))),
        }
    }
    Ok(Act::Click { at, button, count, shift })
}

fn starts_like_a_name(word: &str) -> bool {
    let mut letters = word.chars();
    letters.next().is_some_and(char::is_uppercase) && letters.next().is_some_and(char::is_lowercase)
}

/// Takes a place from the front of `left`.
fn spot(left: &mut &[&str], verb: &str, width: i32, height: i32) -> Result<Spot, String> {
    if let [first, rest @ ..] = *left
        && let Some(id) = element_id(first)
    {
        *left = rest;
        return Ok(Spot::Element(id));
    }
    if let [x, y, rest @ ..] = *left
        && let (Some(x), Some(y)) = (number(x), number(y))
    {
        *left = rest;
        let is_inside = (0..width).contains(&x) && (0..height).contains(&y);
        return if is_inside {
            Ok(Spot::Pixel(PixelPoint::new(x, y)))
        } else {
            Err(format!("{x},{y} is outside the picture ({width}x{height})"))
        };
    }
    Err(format!("{verb} needs X Y or #N"))
}

fn element_id(part: &str) -> Option<i32> {
    part.strip_prefix('#').filter(|digits| digits.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()
}

fn parts(rest: &str) -> impl Iterator<Item = &str> {
    rest.split(|c: char| c.is_whitespace() || c == ',').filter(|part| !part.is_empty())
}

fn straight(c: char) -> char {
    match c {
        '“' | '”' | '„' => '"',
        '‘' | '’' => '\'',
        _ => c,
    }
}

fn with_straight_ends(text: &str) -> String {
    let mut within = text.chars();
    match (within.next(), within.next_back()) {
        (Some(first), Some(last)) => format!("{}{}{}", straight(first), within.as_str(), straight(last)),
        _ => text.into(),
    }
}

/// No list marks or backticks, and "click(10, 20)" as "click 10, 20".
fn clean(line: &str) -> String {
    let bare = LEAD.replace(line.trim(), "");
    CALL.replace(bare.trim_end_matches('`').trim(), "${1} ${2}").into()
}

fn number(text: &str) -> Option<i32> {
    let value: f64 = text.parse().ok()?;
    (value.abs() < 1_000_000.0).then(|| value.round_ties_even() as i32)
}

/// What stands between the quotes, with its escapes undone. None when it is not quoted from start to end.
fn unquoted(text: &str) -> Option<String> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let inner = text[1..].strip_suffix(quote)?;
    // The last quote must not itself be escaped.
    let slashes = inner.len() - inner.trim_end_matches('\\').len();
    if slashes % 2 != 0 {
        return None;
    }
    let can_be_escaped = |next: &char| matches!(straight(*next), 'n' | 't' | '"' | '\'' | '\\');
    let mut plain = String::new();
    let mut letters = inner.chars().peekable();
    while let Some(c) = letters.next() {
        let escaped = if c == '\\' { letters.next_if(can_be_escaped) } else { None };
        plain.push(match escaped {
            Some('n') => '\n',
            Some('t') => '\t',
            Some(mark) => mark,
            None => c,
        });
    }
    Some(plain)
}

fn short(text: &str) -> String {
    text::cut(UNSEEN.replace_all(text, " ").trim(), MAX_SAY_CHARS, MAX_SAY_CHARS - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Option<Act> {
        parse(line, 800, 600).map(|line| line.act)
    }

    fn at(x: i32, y: i32) -> Spot {
        Spot::Pixel(PixelPoint::new(x, y))
    }

    fn click(at: Spot, button: MouseButton, count: usize, shift: bool) -> Act {
        Act::Click { at, button, count, shift }
    }

    #[test]
    fn commands_are_understood_however_they_are_dressed() {
        use MouseButton::{Left, Right};
        for (line, act) in [
            ("click 10 20", click(at(10, 20), Left, 1, false)),
            ("- click(10, 20)", click(at(10, 20), Left, 1, false)),
            ("3. double 10,20", click(at(10, 20), Left, 2, false)),
            ("rightclick 10 20", click(at(10, 20), Right, 1, false)),
            ("click #7 Save", click(Spot::Element(7), Left, 1, false)),
            ("click #7 Right", click(Spot::Element(7), Left, 1, false)),
            ("click #7 Right align", click(Spot::Element(7), Left, 1, false)),
            ("click #7 right", click(Spot::Element(7), Right, 1, false)),
            ("click #7 X2", click(Spot::Element(7), Left, 2, false)),
            ("click 10 20 Right", click(at(10, 20), Right, 1, false)),
            ("click 10 20 shift x3", click(at(10, 20), Left, 3, true)),
            ("`press Ctrl+Shift+V`", Act::Press(vec![keys::CTRL, keys::SHIFT, keys::V])),
            ("sleep 300", Act::Wait(Duration::from_millis(300))),
            ("paste design", Act::Paste),
            ("drag 1 2 3 4 shift", Act::Drag { from: at(1, 2), to: at(3, 4), shift: true }),
            ("scroll 5 5 0 -3", Act::Scroll { at: at(5, 5), right: 0, down: -3 }),
            ("done “All set.”", Act::Done("All set.".into())),
            ("ask \"Publish it?\"", Act::AskFirst("Publish it?".into())),
        ] {
            assert_eq!(read(line), Some(act), "{line}");
        }
    }

    #[test]
    fn prose_is_not_a_command() {
        for line in [
            "",
            "# a note",
            "I will click the button now.",
            "Click the blue button",
            "Type the headline into the box",
            "Done with the header, next the footer",
            "Say what you did",
            "Paste the design first",
        ] {
            assert_eq!(read(line), None, "{line}");
        }
    }

    #[test]
    fn a_broken_command_does_nothing_and_says_why() {
        for (line, why) in [
            ("click 900 20", "outside the picture"),
            ("click -1 20", "outside the picture"),
            ("click", "needs X Y"),
            ("click 10 20 hard", "unknown click option"),
            ("type hello", "quoted"),
            ("type \"hello", "never ends"),
            ("type \"", "never ends"),
            ("press ctrl", "unknown key"),
            ("press ctrl+a+b", "unknown key"),
            ("press hyper+x", "unknown key"),
            ("wait 60000", "wait takes"),
            ("scroll 1 1 0 500", "at most"),
            ("drag 1 2 3", "X1 Y1 X2 Y2"),
        ] {
            match read(line) {
                Some(Act::Rejected { reason, .. }) => assert!(reason.contains(why), "{line}: {reason}"),
                other => panic!("{line}: {other:?}"),
            }
        }
    }

    #[test]
    fn text_keeps_its_quotes_and_line_breaks() {
        assert_eq!(read(r#"type "a \"b\"\nc\\" "#), Some(Act::Type("a \"b\"\nc\\".into())));
        assert_eq!(read(r#"type "C:\dir""#), Some(Act::Type(r"C:\dir".into())));
        assert!(matches!(read(&format!("type \"{}\"", "a".repeat(2000))), Some(Act::Type(_))));
        assert!(matches!(read(&format!("type \"{}\"", "a".repeat(2001))), Some(Act::Rejected { verb: "type", .. })));
    }

    #[test]
    fn typographic_quotes_in_a_text_are_typed_as_they_are() {
        for (line, text) in [
            ("type \"Don’t stop\"", "Don’t stop"),
            ("type “Don’t stop”", "Don’t stop"),
            ("type \"She said “hi”\"", "She said “hi”"),
            ("type „Xin chào“", "Xin chào"),
            ("type(‘It’s’)", "It’s"),
            (r"type “a \”b\””", "a ”b”"),
        ] {
            assert_eq!(read(line), Some(Act::Type(text.into())), "{line}");
        }
    }

    #[test]
    fn keys_come_out_with_modifiers_first() {
        let names = |line| match read(line) {
            Some(Act::Press(keys)) => keys.iter().map(|k| k.name).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(names("press shift+v+control"), ["ctrl", "shift", "v"]);
        assert_eq!(names("press ctrl++"), ["ctrl", "="]);
        assert_eq!(names("press Escape"), ["esc"]);
    }
}
