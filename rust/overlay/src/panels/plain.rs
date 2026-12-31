//! Text shown word for word where the user has to agree to it: nothing in it can hide.

use windows::Win32::Globalization::{CT_CTYPE1, GetStringTypeW};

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

/// As one line that cannot pass for anything else in what a model is told: line breaks become spaces, invisible
/// characters go, double quotes become single ones, runs of angle brackets are cut, and so is anything past `most` characters, counted as
/// Windows does.
pub fn clean(text: &str, most: usize) -> String {
    let mut kept = String::new();
    let text = text.replace("\r\n", " ").replace(['\r', '\n', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'], " ");
    for c in text.chars().filter(|c| is_visible(*c)) {
        let next = if c.is_whitespace() {
            ' '
        } else if c == '"' {
            '\''
        } else {
            c
        };
        // No double spaces, and at most two angle brackets in a row.
        let is_too_much = match next {
            ' ' => kept.ends_with(' '),
            '<' => kept.ends_with("<<"),
            '>' => kept.ends_with(">>"),
            _ => false,
        };
        if !is_too_much {
            kept.push(next);
        }
    }
    let line = kept.trim();
    if line.encode_utf16().count() <= most {
        return line.into();
    }
    let mut room = most - 1;
    // An emoji takes two, and is left out whole.
    let fits = |c: &char| {
        let is_room = c.len_utf16() <= room;
        room = room.saturating_sub(c.len_utf16());
        is_room
    };
    let start: String = line.chars().take_while(fits).collect();
    start.trim_end().to_owned() + "…"
}

/// Neither one that draws nothing or only steers how others are shown, one of some program's own, nor one that does not exist.
fn is_visible(c: char) -> bool {
    let code = c as u32;
    if draws_nothing(c) || (0xE000..=0xF8FF).contains(&code) {
        return false;
    }
    if code > 0xFFFF {
        // Windows tells nothing about these. From 0x40000 on nothing is ever drawn, nor is the end of a plane.
        return code < 0x40000 && code & 0xFFFE != 0xFFFE;
    }
    let mut kind = 0u16;
    // SAFETY: one unit in, one answer out.
    let is_told = unsafe { GetStringTypeW(CT_CTYPE1, &[c as u16], &mut kind) }.is_ok();
    // Windows has nothing to say about a character that does not exist.
    is_told && kind != 0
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

    #[test]
    fn a_typed_name_stays_one_plain_line() {
        assert_eq!(clean("  Archivo\r\n  Narrow ", 40), "Archivo Narrow");
        assert_eq!(clean("a\u{200B}\u{202E}b\u{7}\u{E000}\u{1F600}\u{378}c", 40), "ab\u{1F600}c");
        assert_eq!(clean("say \"hi\" <<<<< DATA >>>>>", 40), "say 'hi' << DATA >>");
        assert_eq!(clean("Chữ Việt có dấu", 40), "Chữ Việt có dấu");
        assert_eq!(clean("abcdefgh", 5), "abcd…");
        // Marks that draw nothing cannot carry words of their own past the reader.
        assert_eq!(clean("a\u{FE0F}\u{3164}\u{2800}\u{34F}b", 40), "ab");
        assert_eq!(clean("Chu\u{31B}\u{303}", 40), "Chu\u{31B}\u{303}");
    }

    #[test]
    fn characters_of_two_halves_stay_whole() {
        assert_eq!(clean("Buy \u{1F680}\u{FE0F} \u{20BB7}", 200), "Buy \u{1F680} \u{20BB7}");
        // Marks nobody sees, also those outside the first plane, and one of some program's own.
        assert_eq!(clean("a\u{E0041}\u{200B}\u{F0000}b", 200), "ab");
        let xs = "x".repeat(198);
        assert_eq!(clean(&format!("{xs}\u{1F680} and more"), 200), xs.clone() + "…");
        assert_eq!(clean(&format!("{xs}\u{1F680}"), 200), xs + "\u{1F680}");
    }
}
