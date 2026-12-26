//! Splits a streamed answer into text and tags. Chunks may end anywhere, so anything that could still become a tag is held back.

/// A tag such as `[POINT:body]` or a block such as `[PLAN]body[/PLAN]`, which holds JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Opening {
    text: &'static str,
    name: &'static str,
    /// How it ends.
    closing: &'static str,
    is_block: bool,
}

const fn tag(text: &'static str, name: &'static str) -> Opening {
    Opening { text, name, closing: "]", is_block: false }
}
const fn block(text: &'static str, name: &'static str, closing: &'static str) -> Opening {
    Opening { text, name, closing, is_block: true }
}

const OPENINGS: [Opening; 10] = [
    tag("[POINT:", "POINT"),
    tag("[CIRCLE:", "CIRCLE"),
    tag("[BOX:", "BOX"),
    tag("[ARROW:", "ARROW"),
    tag("[UNDERLINE:", "UNDERLINE"),
    tag("[HIGHLIGHT:", "HIGHLIGHT"),
    tag("[NOTE:", "NOTE"),
    block("[REVIEW]", "REVIEW", "[/REVIEW]"),
    block("[PLAN]", "PLAN", "[/PLAN]"),
    block("[IMAGE]", "IMAGE", "[/IMAGE]"),
];

#[derive(Debug, PartialEq)]
pub enum Part {
    Text(String),
    Tag {
        name: &'static str,
        body: String,
    },
    Block {
        name: &'static str,
        body: String,
    },
    /// The answer ended inside a tag or block.
    Unfinished {
        name: &'static str,
        is_block: bool,
    },
}

#[derive(Default)]
pub struct ReplyParser {
    pending: String,
    /// The block being written. It can be thousands of characters in hundreds of chunks, so its text is kept apart and only its end is
    /// searched again.
    open: Option<(Opening, String)>,
    /// How much of that text the last chunk brought.
    added: usize,
}

impl ReplyParser {
    pub fn push(&mut self, chunk: &str) -> Vec<Part> {
        self.added = 0;
        let mut parts = vec![];
        if let Some((opening, body)) = &mut self.open {
            let mut from = (body.len() + 1).saturating_sub(opening.closing.len());
            while !body.is_char_boundary(from) {
                from -= 1;
            }
            body.push_str(chunk);
            let Some(end) = body[from..].find(opening.closing) else {
                self.added = chunk.len();
                return parts;
            };
            let end = from + end;
            self.pending.push_str(&body[end + opening.closing.len()..]);
            body.truncate(end);
            parts.push(Part::Block { name: opening.name, body: std::mem::take(body) });
            self.open = None;
        } else {
            self.pending.push_str(chunk);
        }
        self.read(parts, false)
    }

    /// The part of a block that the last chunk brought, when the block's end has not arrived yet.
    pub fn open_block(&self) -> Option<(&'static str, &str)> {
        self.open.as_ref().map(|(opening, body)| (opening.name, &body[body.len() - self.added..]))
    }

    pub fn finish(&mut self) -> Vec<Part> {
        match &self.open {
            Some((opening, _)) => vec![Part::Unfinished { name: opening.name, is_block: true }],
            None => self.read(vec![], true),
        }
    }

    fn read(&mut self, mut parts: Vec<Part>, at_end: bool) -> Vec<Part> {
        let input = std::mem::take(&mut self.pending);
        let mut rest = input.as_str();
        let mut text = String::new();
        let end_text = |text: &mut String, parts: &mut Vec<Part>| {
            if !text.is_empty() {
                parts.push(Part::Text(std::mem::take(text)));
            }
        };
        while !rest.is_empty() {
            let bracket = rest.find('[').unwrap_or(rest.len());
            text.push_str(&rest[..bracket]);
            rest = &rest[bracket..];
            if rest.is_empty() {
                break;
            }
            let Some(opening) = OPENINGS.into_iter().find(|o| rest.starts_with(o.text)) else {
                if !at_end && OPENINGS.iter().any(|o| o.text.starts_with(rest)) {
                    break;
                }
                text.push('[');
                rest = &rest[1..];
                continue;
            };
            let body = &rest[opening.text.len()..];
            let Some(end) = body.find(opening.closing) else {
                if at_end {
                    end_text(&mut text, &mut parts);
                    parts.push(Part::Unfinished { name: opening.name, is_block: opening.is_block });
                    rest = "";
                } else if opening.is_block {
                    self.added = body.len();
                    self.open = Some((opening, body.into()));
                    rest = "";
                }
                break;
            };
            end_text(&mut text, &mut parts);
            let (name, read) = (opening.name, body[..end].to_owned());
            parts.push(if opening.is_block { Part::Block { name, body: read } } else { Part::Tag { name, body: read } });
            rest = &body[end + opening.closing.len()..];
        }
        end_text(&mut text, &mut parts);
        self.pending = rest.into();
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_not_held_back_longer_than_needed() {
        let mut parser = ReplyParser::default();
        assert_eq!(parser.push("Xin chào [PO"), [Part::Text("Xin chào ".into())]);
        assert_eq!(parser.push(" tốt"), [Part::Text("[PO tốt".into())]);
    }
}
