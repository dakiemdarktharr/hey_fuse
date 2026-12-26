//! Reads the JSON that Claude Code, Codex and the models write.
//!
//! It is its own reader because of what those answers can hold: a field given twice must be seen, not silently merged; the exact text
//! of a number or a list is passed on; and half a surrogate, which a model can write as `"\ud83d"`, must not make an answer fail.
//! It becomes the replacement character.

use std::ops::Range;

/// Deeper nesting is refused, so no answer can use up the stack.
const MAX_DEPTH: usize = 64;

#[derive(Debug)]
pub struct Json {
    pub value: Value,
    at: Range<usize>,
}

#[derive(Debug)]
pub enum Value {
    Null,
    Bool(bool),
    /// As written.
    Number(String),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// Strictly as the standard says.
pub fn parse(source: &str) -> Result<Json, String> {
    Reader { source, at: 0, relaxed: false }.whole()
}

/// Also with comments and a comma after the last item, which models write now and then.
pub fn parse_relaxed(source: &str) -> Result<Json, String> {
    Reader { source, at: 0, relaxed: true }.whole()
}

impl Json {
    /// A field. Of one given twice, the last.
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.fields()?.iter().rev().find(|(n, _)| n == name).map(|(_, value)| value)
    }

    /// A field that has to be there.
    pub fn field(&self, name: &str) -> Result<&Json, String> {
        self.get(name).ok_or_else(|| format!("There is no \"{name}\"."))
    }

    pub fn fields(&self) -> Option<&[(String, Json)]> {
        if let Value::Object(fields) = &self.value { Some(fields) } else { None }
    }

    pub fn list(&self) -> Option<&[Json]> {
        if let Value::List(items) = &self.value { Some(items) } else { None }
    }

    pub fn text(&self) -> Option<&str> {
        if let Value::Text(text) = &self.value { Some(text) } else { None }
    }

    pub fn bool(&self) -> Option<bool> {
        if let Value::Bool(yes) = self.value { Some(yes) } else { None }
    }

    pub fn number(&self) -> Option<f64> {
        if let Value::Number(digits) = &self.value { digits.parse().ok() } else { None }
    }

    /// A number written without a fraction or exponent.
    pub fn whole_number(&self) -> Option<i32> {
        if let Value::Number(digits) = &self.value { digits.parse().ok() } else { None }
    }

    pub fn is_null(&self) -> bool {
        matches!(self.value, Value::Null)
    }

    /// The text of a field, or None when it is not text.
    pub fn text_of(&self, name: &str) -> Option<&str> {
        self.get(name)?.text()
    }

    /// How it was written in the source it was read from.
    pub fn raw<'a>(&self, source: &'a str) -> &'a str {
        &source[self.at.clone()]
    }

    /// The name of what it is, for messages.
    pub fn kind(&self) -> &'static str {
        match self.value {
            Value::Null => "Null",
            Value::Bool(true) => "True",
            Value::Bool(false) => "False",
            Value::Number(_) => "Number",
            Value::Text(_) => "String",
            Value::List(_) => "Array",
            Value::Object(_) => "Object",
        }
    }
}

struct Reader<'a> {
    source: &'a str,
    at: usize,
    relaxed: bool,
}

/// What is wrong is told by its place only: the words around it are the model's or the user's, and this goes to the log.
struct Broken;

type Read<T> = Result<T, Broken>;

impl Reader<'_> {
    fn whole(mut self) -> Result<Json, String> {
        let read = self.item(0).and_then(|item| {
            self.space()?;
            if self.at == self.source.len() { Ok(item) } else { Err(Broken) }
        });
        read.map_err(|_| {
            let before = &self.source.as_bytes()[..self.at];
            let line = before.iter().filter(|b| **b == b'\n').count() + 1;
            let byte = before.iter().rev().take_while(|b| **b != b'\n').count();
            format!("Not valid JSON at line {line}, byte {byte}.")
        })
    }

    fn peek(&self) -> Option<u8> {
        self.source.as_bytes().get(self.at).copied()
    }

    fn eat(&mut self, expected: u8) -> bool {
        let is_there = self.peek() == Some(expected);
        self.at += usize::from(is_there);
        is_there
    }

    fn space(&mut self) -> Read<()> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.at += 1,
                Some(b'/') if self.relaxed => {
                    let rest = &self.source[self.at..];
                    if rest.starts_with("//") {
                        self.at += rest.find('\n').unwrap_or(rest.len());
                    } else if let Some(comment) = rest.strip_prefix("/*") {
                        self.at += comment.find("*/").ok_or(Broken)? + 4;
                    } else {
                        return Err(Broken);
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn item(&mut self, depth: usize) -> Read<Json> {
        self.space()?;
        let start = self.at;
        let value = match self.peek().ok_or(Broken)? {
            b'{' | b'[' if depth == MAX_DEPTH => return Err(Broken),
            b'{' => {
                let mut fields = vec![];
                self.items(b'}', |me| {
                    let name = me.string()?;
                    me.space()?;
                    if !me.eat(b':') {
                        return Err(Broken);
                    }
                    fields.push((name, me.item(depth + 1)?));
                    Ok(())
                })?;
                Value::Object(fields)
            }
            b'[' => {
                let mut items = vec![];
                self.items(b']', |me| {
                    items.push(me.item(depth + 1)?);
                    Ok(())
                })?;
                Value::List(items)
            }
            b'"' => Value::Text(self.string()?),
            b'-' | b'0'..=b'9' => {
                self.number()?;
                Value::Number(self.source[start..self.at].into())
            }
            _ => {
                let (word, value) = [("null", Value::Null), ("true", Value::Bool(true)), ("false", Value::Bool(false))]
                    .into_iter()
                    .find(|(word, _)| self.source[self.at..].starts_with(word))
                    .ok_or(Broken)?;
                self.at += word.len();
                value
            }
        };
        Ok(Json { value, at: start..self.at })
    }

    /// What stands between brackets, with commas in between.
    fn items(&mut self, closing: u8, mut one: impl FnMut(&mut Self) -> Read<()>) -> Read<()> {
        self.at += 1;
        self.space()?;
        if self.eat(closing) {
            return Ok(());
        }
        loop {
            one(self)?;
            self.space()?;
            if self.eat(closing) {
                return Ok(());
            }
            if !self.eat(b',') {
                return Err(Broken);
            }
            self.space()?;
            if self.relaxed && self.eat(closing) {
                return Ok(());
            }
        }
    }

    fn digits(&mut self) -> Read<()> {
        let start = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        if self.at > start { Ok(()) } else { Err(Broken) }
    }

    fn number(&mut self) -> Read<()> {
        self.eat(b'-');
        if !self.eat(b'0') {
            self.digits()?;
        }
        if self.eat(b'.') {
            self.digits()?;
        }
        if self.eat(b'e') || self.eat(b'E') {
            let _ = self.eat(b'+') || self.eat(b'-');
            self.digits()?;
        }
        Ok(())
    }

    fn string(&mut self) -> Read<String> {
        if !self.eat(b'"') {
            return Err(Broken);
        }
        let mut text = String::new();
        loop {
            // Both ends of a plain stretch are ASCII, so it is cut at whole characters.
            let start = self.at;
            while !matches!(self.peek(), None | Some(b'"' | b'\\' | 0..=0x1f)) {
                self.at += 1;
            }
            text.push_str(&self.source[start..self.at]);
            if self.eat(b'"') {
                return Ok(text);
            }
            if !self.eat(b'\\') {
                return Err(Broken);
            }
            let escaped = self.peek().ok_or(Broken)?;
            self.at += 1;
            let c = match escaped {
                b'"' | b'\\' | b'/' => escaped as char,
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => self.unicode()?,
                _ => return Err(Broken),
            };
            text.push(c);
        }
    }

    fn unicode(&mut self) -> Read<char> {
        let first = self.hex()?;
        if (0xD800..0xDC00).contains(&first) && self.source[self.at..].starts_with("\\u") {
            let before = self.at;
            self.at += 2;
            let second = self.hex()?;
            if let Some(Ok(pair)) = char::decode_utf16([first, second]).next() {
                return Ok(pair);
            }
            self.at = before;
        }
        Ok(char::from_u32(first.into()).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn hex(&mut self) -> Read<u16> {
        let digits = self.source.get(self.at..self.at + 4).filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit())).ok_or(Broken)?;
        self.at += 4;
        u16::from_str_radix(digits, 16).map_err(|_| Broken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_surrogate_is_replaced_and_never_an_error() {
        let text = |json: &str| parse(json).unwrap().text().unwrap().to_owned();
        assert_eq!(text(r#""a\ud800""#), "a\u{fffd}");
        assert_eq!(text(r#""\ud83d\ude00""#), "😀");
        assert_eq!(text(r#""\ud83d\ud83d\ude00\udc00x""#), "\u{fffd}😀\u{fffd}x");
        assert_eq!(text(r#""\ud83d\n""#), "\u{fffd}\n");
        assert!(parse(r#""\ud83d\u00""#).is_err());
        assert!(parse("\"\\u00é0\"").is_err());
    }

    #[test]
    fn reads_what_the_standard_allows_and_nothing_else() {
        let source = r#" {"a": [1, -2.50e+1 , true], "b":null, "a":{"x":"\u00e9\/"}} "#;
        let json = parse(source).unwrap();
        assert_eq!(json.get("a").unwrap().raw(source), r#"{"x":"\u00e9\/"}"#); // the last of two
        assert_eq!(json.get("a").unwrap().text_of("x"), Some("é/"));
        let list = json.fields().unwrap()[0].1.list().unwrap();
        assert_eq!((list[0].whole_number(), list[1].whole_number(), list[1].number()), (Some(1), None, Some(-25.0)));
        assert_eq!(list[1].raw(source), "-2.50e+1");
        for bad in
            ["", "[1,]", "[1] 2", "{\"a\" 1}", "01", "1.", "+1", "nul", "\"a\nb\"", "\"\\x\"", "[1 /* c */]", "\"open", "{a:1}", "-", "1e"]
        {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_relaxed_reading_allows_comments_and_a_last_comma() {
        assert_eq!(parse_relaxed("[1, // one\n 2, /* , ] */ ]").unwrap().list().unwrap().len(), 2);
        assert!(parse_relaxed("{\"a\":1,}").is_ok());
        for bad in ["[,]", "[1,,]", "[1] /* open", "[1] / 2"] {
            assert!(parse_relaxed(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_problem_is_told_by_its_place_and_deep_nesting_is_one() {
        assert_eq!(parse("{\n \"a\": nope}").unwrap_err(), "Not valid JSON at line 2, byte 6.");
        let nested = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
        assert!(parse(&nested(64)).is_ok());
        assert!(parse(&nested(65)).is_err());
        assert!(parse(&"[".repeat(1_000_000)).is_err());
    }
}
