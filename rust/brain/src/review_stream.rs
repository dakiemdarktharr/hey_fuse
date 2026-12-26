//! Finds the finished parts of a review that is still being written: the flaws, their reasons, the palettes, then each layout idea.
//! Every character is looked at once. It only finds where parts end; whether they are any good is for the review's own rules.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::json;

#[derive(Default)]
pub struct ReviewStream {
    text: String,
    ideas: Vec<String>,
    flaws: Option<String>,
    reasons: Option<String>,
    palettes: Option<String>,
    key: String,
    depth: usize,
    key_start: usize,
    value_start: Option<usize>,
    idea_start: usize,
    is_in_string: bool,
    is_escaped: bool,
    is_in_list: bool,
    has_ended: bool,
}

impl ReviewStream {
    /// A review of everything finished so far, or None when this piece finished nothing that can be shown.
    pub fn add(&mut self, piece: &str) -> Option<String> {
        if self.has_ended {
            return None;
        }
        let from = self.text.len();
        self.text.push_str(piece);
        let mut has_new = false;
        // Everything that matters is ASCII, and no byte of another character looks like it.
        for (i, byte) in piece.bytes().enumerate() {
            has_new |= self.read(byte, from + i);
            if self.has_ended {
                break;
            }
        }
        if !has_new {
            return None;
        }
        // Without the flaws a panel would say there are none, so the rest waits for them if it was written first.
        let flaws = self.flaws.as_ref()?;
        let or_empty = |list: &Option<String>| list.clone().unwrap_or_else(|| "[]".into());
        Some(format!(
            "{{\"flaws\":{flaws},\"reasons\":{},\"palettes\":{},\"ideas\":[{}]}}",
            or_empty(&self.reasons),
            or_empty(&self.palettes),
            self.ideas.join(",")
        ))
    }

    /// True when this character finished a part.
    fn read(&mut self, c: u8, at: usize) -> bool {
        if self.is_in_string {
            if self.is_escaped {
                self.is_escaped = false;
            } else if c == b'\\' {
                self.is_escaped = true;
            } else if c == b'"' {
                self.is_in_string = false;
                if self.depth == 1 && self.value_start.is_none() {
                    self.key = self.text[self.key_start..at].into();
                }
            }
            return false;
        }
        match c {
            b'"' => {
                self.is_in_string = true;
                self.key_start = at + 1;
            }
            b':' if self.depth == 1 && self.value_start.is_none() => self.value_start = Some(at + 1),
            b',' if self.depth == 1 => self.value_start = None,
            b'{' | b'[' => {
                self.depth += 1;
                if self.depth == 2 {
                    self.is_in_list = c == b'[';
                }
                if self.depth == 3 {
                    self.idea_start = at;
                }
            }
            b'}' | b']' if self.depth > 0 => {
                self.depth -= 1;
                match self.depth {
                    0 => self.has_ended = true,
                    1 => return self.end_list(at),
                    2 if self.key == "ideas" && self.is_in_list => {
                        self.ideas.push(self.text[self.idea_start..=at].into());
                        return true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        false
    }

    fn end_list(&mut self, at: usize) -> bool {
        let list = match self.key.as_str() {
            "flaws" => &mut self.flaws,
            "reasons" => &mut self.reasons,
            "palettes" => &mut self.palettes,
            _ => return false,
        };
        // A repeated list makes the review unusable, which is for `whole` to say; one without a name before it is no list of the
        // review's. Nothing more is shown.
        match self.value_start {
            Some(start) if list.is_none() => *list = Some(self.text[start..=at].into()),
            _ => self.has_ended = true,
        }
        !self.has_ended
    }
}

/// The finished block's JSON, without a Markdown fence around it. It is refused when a top-level name is used twice, because then what
/// was shown early may not be what the review ends up saying.
pub fn whole(body: &str) -> Result<&str, String> {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)^\s*```[^\n{]*\n(?<json>.*)```\s*$").unwrap());
    let json = FENCE.captures(body).and_then(|c| c.name("json")).map_or_else(|| body.trim(), |m| m.as_str());
    let review = json::parse_relaxed(json).map_err(|e| format!("The review: {e}"))?;
    let mut names = HashSet::new();
    for (name, _) in review.fields().ok_or("The review is not a JSON object.")? {
        if !names.insert(name) {
            return Err(format!("The review has \"{name}\" twice."));
        }
    }
    Ok(json)
}
