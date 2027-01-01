//! A small drawn poster with known problems, so the review can be shown without a screenshot or a call to Claude.

use fuse_contracts::Fail;
use fuse_contracts::{
    DesignFlaw, DesignReview, FlawSeverity, LayoutIdea, Outcome, Palette, PaletteColor, PixelPoint, PixelRect, Screenshot,
};
use fuse_ui::Image;

const WIDTH: i32 = 480;
const HEIGHT: i32 = 320;
const PAPER: u32 = 0xEFEEE5;

const BLOCKS: [(PixelRect, u32); 6] = [
    // The title.
    (PixelRect::new(40, 40, 260, 36), 0x373D36),
    // The picture.
    (PixelRect::new(300, 96, 140, 150), 0xA6B66C),
    // Three lines of text, the second 7 px out of line.
    (PixelRect::new(40, 100, 200, 14), 0x55584F),
    (PixelRect::new(47, 124, 200, 14), 0x55584F),
    (PixelRect::new(40, 148, 160, 14), 0x55584F),
    // The footer, nearly the background.
    (PixelRect::new(40, 280, 200, 12), 0xDDD8CC),
];

/// The poster as if it lay on the desktop around this place.
pub fn picture(middle: PixelPoint) -> Outcome<Screenshot> {
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let block = BLOCKS.iter().find(|(place, _)| place.contains(PixelPoint::new(x, y)));
            let [_, red, green, blue] = block.map_or(PAPER, |(_, color)| *color).to_be_bytes();
            pixels.extend([blue, green, red, 0xFF]);
        }
    }
    let png = Image::new(WIDTH as u32, HEIGHT as u32, pixels).encode_png();
    let png = png.map_err(|e| Fail::new("Fuse could not draw the sample. Try again.", e.to_string()))?;
    let place = PixelRect::new(middle.x - WIDTH / 2, middle.y - HEIGHT / 2, WIDTH, HEIGHT);
    Ok(Screenshot::new(png, WIDTH, HEIGHT, place))
}

pub fn review() -> DesignReview {
    let color = |hex: &str, role: &str| PaletteColor { hex: hex.into(), role: role.into() };
    DesignReview {
        flaws: vec![
            DesignFlaw {
                title: "Footer text is almost the background colour".into(),
                fix: "Change it to #55584F".into(),
                severity: FlawSeverity::Major,
                bounds: PixelRect::new(36, 274, 208, 24),
                why: "Contrast: on a bright screen nobody can read it.".into(),
                principle: "contrast".into(),
                arrangement_ids: vec![],
            },
            DesignFlaw {
                title: "The second line sits 7 px to the right".into(),
                fix: "Align it left with the other lines".into(),
                severity: FlawSeverity::Minor,
                bounds: PixelRect::new(36, 120, 216, 22),
                why: "Alignment: eyes follow one straight edge, a step looks like a mistake.".into(),
                principle: "alignment".into(),
                arrangement_ids: vec![],
            },
        ],
        palettes: vec![Palette {
            name: "Moss".into(),
            colors: vec![color("#EFEEE5", "background"), color("#373D36", "text"), color("#A6B66C", "accent"), color("#C7D27B", "secondary")],
            why: "Keeps the picture's colour, raises text contrast.".into(),
        }],
        ideas: vec![LayoutIdea {
            title: "Picture on top, text below".into(),
            why: "The picture leads, the text reads in one pass.".into(),
            preview_svg: concat!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 80"><rect width="120" height="80" fill="#EFEEE5"/>"##,
                r##"<rect x="10" y="8" width="100" height="38" fill="#A6B66C"/><rect x="10" y="52" width="70" height="8" fill="#373D36"/>"##,
                r##"<rect x="10" y="64" width="50" height="4" fill="#55584F"/></svg>"##,
            )
            .into(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_poster_has_the_problems_the_review_names() {
        let poster = picture(PixelPoint::new(1000, 500)).unwrap();
        assert_eq!(poster.screen_bounds, PixelRect::new(760, 340, 480, 320));
        let seen = image::load_from_memory(&poster.png).unwrap().to_rgb8();
        let at = |x, y| seen.get_pixel(x, y).0;
        assert_eq!((at(0, 0), at(41, 41), at(41, 281)), ([0xEF, 0xEE, 0xE5], [0x37, 0x3D, 0x36], [0xDD, 0xD8, 0xCC]));
        assert_eq!((at(46, 130), at(47, 130)), ([0xEF, 0xEE, 0xE5], [0x55, 0x58, 0x4F]));
        for flaw in review().flaws {
            assert_eq!(flaw.bounds.intersect(PixelRect::new(0, 0, WIDTH, HEIGHT)), Some(flaw.bounds));
        }
    }
}
