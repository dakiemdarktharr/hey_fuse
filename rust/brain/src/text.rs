//! Small text rules shared by the prompts and the checks. Lengths are counted in UTF-16 units, as in the C# version, so the limits
//! mean the same.

pub fn length(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The start of a text, at most this long. A character that does not fit whole is left out.
pub fn cut(text: &str, max: usize) -> &str {
    let mut used = 0;
    for (at, c) in text.char_indices() {
        used += c.len_utf16();
        if used > max {
            return &text[..at];
        }
    }
    text
}

/// The text, or its start and an ellipsis when it is longer.
pub fn shortened(text: &str, max: usize) -> String {
    let start = cut(text, max);
    if start.len() == text.len() { text.into() } else { format!("{start}…") }
}

/// On one line and trimmed, then shortened.
pub fn one_line(text: &str, max: usize) -> String {
    let mut line = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '\r' => {
                rest.next_if_eq(&'\n');
                line.push(' ');
            }
            '\n' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => line.push(' '),
            _ => line.push(c),
        }
    }
    shortened(line.trim(), max)
}

/// Adds a line with the ending Windows uses, as the prompts have always had it.
pub fn add_line(text: &mut String, line: &str) {
    text.push_str(line);
    text.push_str("\r\n");
}

/// Lower case letter by letter, so that no letter becomes two.
pub fn lower(text: &str) -> String {
    text.chars()
        .map(|c| {
            let mut small = c.to_lowercase();
            match (small.next(), small.next()) {
                (Some(one), None) => one,
                _ => c,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_never_splits_a_character() {
        assert_eq!(length("a😀b"), 4);
        assert_eq!([0, 1, 2, 3, 4].map(|max| cut("a😀b", max)), ["", "a", "a", "a😀", "a😀b"]);
        assert_eq!(shortened("a😀b", 2), "a…");
        assert_eq!(one_line(" a\r\nb\u{2028}c\n", 9), "a b c");
    }
}
