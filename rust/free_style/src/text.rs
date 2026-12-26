//! Lengths and cuts as Windows and the C# version count them, in UTF-16 units.

pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// At most `keep` units, with "…" when something was cut off.
pub fn cut(text: &str, longest: usize, keep: usize) -> String {
    if length(text) <= longest {
        return text.into();
    }
    let mut used = 0;
    let start = text.chars().take_while(|c| {
        used += c.len_utf16();
        used <= keep
    });
    start.chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_between_characters() {
        assert_eq!(cut("abcd", 4, 3), "abcd");
        assert_eq!(cut("abcde", 4, 3), "abc…");
        assert_eq!((length("a😀"), cut("a😀bc", 4, 2)), (3, "a…".into()));
    }
}
