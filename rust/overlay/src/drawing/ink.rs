//! The approved palette: cardboard, cast iron, neon orange, and mixes of the three.

use fuse_ui::{Color, El, Font};

pub const PAPER: Color = Color::rgb(0xF4, 0xF0, 0xE6);
/// As black as it gets: the island is a hole in the screen, held apart from dark wallpapers only by its rim.
pub const IRON: Color = Color::BLACK;
pub const ORANGE: Color = Color::rgb(0xFF, 0x5C, 0x00);
pub const FLAME_CORE: Color = mix(ORANGE, PAPER, 0.50);
pub const MUTED: Color = mix(IRON, PAPER, 0.72);
pub const LINE: Color = mix(IRON, PAPER, 0.24);
pub const TRAY: Color = mix(PAPER, Color::rgb(0xB8, 0x8A, 0x55), 0.86);
pub const RING: Color = mix(PAPER, IRON, 0.70);
pub const SOFT_CAST: Color = IRON.alpha(77);
pub const SHADE: Color = IRON.alpha(120);
pub const GROUND: Color = IRON.alpha(0x25);

// The island's own inks: keycaps and the user's bubbles, quiet words, edges, the text field, Fuse's words, seams.
pub const CAP: Color = Color::rgb(0x3A, 0x38, 0x34);
pub const SOFT: Color = Color::rgb(0xC9, 0xC3, 0xB6);
pub const EDGE: Color = Color::rgb(0x5A, 0x56, 0x50);
pub const FIELD: Color = Color::rgb(0x2E, 0x2C, 0x29);
pub const SAID: Color = Color::rgb(0xE8, 0xE2, 0xD4);
pub const SEAM: Color = Color::WHITE.alpha(0x1C);
/// The island's edge: just enough light to read as a shape on a black wallpaper.
pub const RIM: Color = Color::WHITE.alpha(0x30);

/// Drawn on the iron island, where the words are paper.
pub fn is_on_iron(element: &El) -> bool {
    element.ink_here() == PAPER
}

pub const fn body(size: f64) -> Font {
    Font { family: std::borrow::Cow::Borrowed("Segoe UI"), size, weight: 400, italic: false }
}
/// For the few large words. DirectWrite knows Segoe UI Black as the heaviest weight of Segoe UI.
pub const fn display(size: f64) -> Font {
    Font { family: std::borrow::Cow::Borrowed("Segoe UI"), size, weight: 900, italic: false }
}
pub const fn code(size: f64) -> Font {
    Font { family: std::borrow::Cow::Borrowed("Consolas"), size, weight: 400, italic: false }
}

pub const fn mix(a: Color, b: Color, share: f64) -> Color {
    const fn part(a: u8, b: u8, share: f64) -> u8 {
        (a as f64 * share + b as f64 * (1.0 - share)).round_ties_even() as u8
    }
    Color::rgb(part(a.r, b.r, share), part(a.g, b.g, share), part(a.b, b.b, share))
}

/// Normal text needs this much contrast (WCAG AA).
pub const FOR_TEXT: f64 = 4.5;

/// The WCAG 2 contrast between two opaque colours, from 1 (the same) to 21 (black on white).
pub fn contrast(a: Color, b: Color) -> f64 {
    let linear = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    let light = |c: Color| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_colors_are_readable() {
        for (ink, on) in [(IRON, PAPER), (IRON, ORANGE), (MUTED, PAPER), (IRON, TRAY), (SOFT, IRON), (SAID, FIELD), (PAPER, CAP)] {
            assert!(contrast(ink, on) >= FOR_TEXT, "{ink:?} on {on:?}");
        }
        assert!((contrast(Color::BLACK, Color::WHITE) - 21.0).abs() < 1e-9);
    }
}
