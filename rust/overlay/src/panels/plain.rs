//! Text shown word for word where the user has to agree to it: nothing in it can hide.

/// Makes everything a reader could miss visible: line breaks, characters that draw nothing or reorder the text, and spaces beyond the
/// single ordinary ones between words.
pub fn plain(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace(['\r', '\u{C}', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
    let all: Vec<char> = text.chars().collect();
    let show = |(i, c): (usize, &char)| {
        let is_between_words = i > 0 && i + 1 < all.len() && !all[i - 1].is_whitespace();
        match *c {
            '\n' => '\u{21B5}',
            ' ' if is_between_words => ' ',
            c if is_space(c) => '\u{2423}',
            c if draws_nothing(c) => '\u{FFFD}',
            c => c,
        }
    };
    all.iter().enumerate().map(show).collect()
}

/// Unicode's space separators.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

fn draws_nothing(c: char) -> bool {
    c.is_control() || is_format(c) || is_empty_shape(c)
}

/// Unicode's format characters: joiners, direction marks, tags and the like.
fn is_format(c: char) -> bool {
    matches!(
        c as u32,
        0xAD | 0x600..=0x605
            | 0x61C
            | 0x6DD
            | 0x70F
            | 0x890..=0x891
            | 0x8E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE007F
    )
}

/// Letters, marks and symbols without a shape: joiners, Hangul fillers, variation selectors and the empty Braille cell.
fn is_empty_shape(c: char) -> bool {
    matches!(
        c as u32,
        0x34F | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F | 0x2800 | 0x3164 | 0xFE00..=0xFE0F | 0xFFA0 | 0xFFF0..=0xFFF8 | 0xE0000..=0xE0FFF
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_can_hide_in_it() {
        assert_eq!(plain("two words"), "two words");
        assert_eq!(plain(" two  words "), "\u{2423}two \u{2423}words\u{2423}");
        assert_eq!(plain("a\r\nb\u{2028}c"), "a\u{21B5}b\u{21B5}c");
        for hidden in ['\u{200B}', '\u{202E}', '\u{2066}', '\u{FE0F}', '\u{3164}', '\u{2800}', '\u{E0041}', '\u{7}', '\t', '\u{AD}'] {
            assert_eq!(plain(&format!("a{hidden}b")), "a\u{FFFD}b", "{hidden:?}");
        }
        assert_eq!(plain("a\u{A0}b"), "a\u{2423}b");
        assert_eq!(plain("Xin chào 你好 🙂"), "Xin chào 你好 🙂");
    }
}
