//! Draws a page that is an SVG, and gives Fuse's own artwork as plain SVG for a page.

use std::fmt::Write;
use std::sync::LazyLock;

use fuse_contracts::{Fail, Outcome};
use fuse_ui::*;
use quick_xml::events::{BytesStart, Event};

use super::pixels::hex;
use super::{ink, svg};

/// A PNG one pixel per unit. Fonts this PC does not have are drawn with one it has.
pub fn render(page: &str) -> Outcome<Vec<u8>> {
    let failed = |why: String| Fail::new("Fuse could not draw this page. Try again.", why);
    let (drawing, seen) = svg::parse(page, None).map_err(|e| failed(e.0.into()))?;
    let drawn = picture(seen.w.ceil() as i32, seen.h.ceil() as i32, 1.0, |canvas| {
        canvas.with_transform(Matrix::shift(-seen.x, -seen.y), |canvas| {
            canvas.fill_rect(seen, Color::WHITE);
            canvas.with_clip(seen, |canvas| drawing.draw(canvas));
        });
    });
    drawn.and_then(|d| d.to_image().encode_png()).map_err(|e| failed(e.to_string()))
}

/// Tia at rest, in the approved colours, as shapes any design app opens.
pub fn mascot() -> &'static str {
    static MASCOT: LazyLock<String> = LazyLock::new(|| plain(include_str!("../../../../design/mascots/tia/idle.svg")));
    &MASCOT
}

/// Tia's head and the name, on one line. The letters are outlines, so no font is needed.
pub fn logo() -> &'static str {
    static LOGO: LazyLock<String> = LazyLock::new(make_logo);
    &LOGO
}

/// The drawing without its movement and its names, in the approved colours.
fn plain(drawing: &str) -> String {
    let mut reader = quick_xml::Reader::from_str(drawing);
    let mut out = String::new();
    // Inside a style or a title, neither of which is drawn.
    let mut skipped = false;
    loop {
        let (e, is_empty) = match reader.read_event().expect("Tia's own drawings are tested") {
            Event::Start(e) => (e, false),
            Event::Empty(e) => (e, true),
            Event::End(e) => {
                if !is_left_out(e.name().as_ref()) {
                    let _ = write!(out, "</{}>", e.name().as_ref());
                }
                skipped = false;
                continue;
            }
            Event::Text(t) if !skipped => {
                out.push_str(&t);
                continue;
            }
            Event::Eof => return out,
            _ => continue,
        };
        if is_left_out(e.name().as_ref()) {
            skipped = !is_empty;
            continue;
        }
        write_plain(&mut out, &e, is_empty);
    }
}
fn is_left_out(name: &str) -> bool {
    matches!(name, "style" | "title")
}

fn write_plain(out: &mut String, e: &BytesStart, is_empty: bool) {
    let _ = write!(out, "<{}", e.name().as_ref());
    let all: Vec<_> = e.attributes().map(|a| a.expect("Tia's own drawings are tested")).collect();
    let value = |name: &str| all.iter().find(|a| a.key.as_ref() == name).map(|a| a.value.as_ref());
    // The dashes on her cord end square; that is the one thing said as a style.
    let cap = value("style").and_then(|s| s.split_once(':')).map(|(_, cap)| cap);
    for a in &all {
        let (name, own) = (a.key.as_ref(), a.value.as_ref());
        let shown = match (name, own) {
            ("style" | "class" | "role", _) => continue,
            ("stroke-linecap", _) => cap.unwrap_or(own).to_owned(),
            ("fill" | "stroke", "#43160A" | "#B4552A") => hex(ink::IRON),
            ("fill" | "stroke", "#FF7417") => hex(ink::ORANGE),
            ("fill" | "stroke", "#FFC93C") => hex(ink::FLAME_CORE),
            ("fill" | "stroke", "#F3E9DC") => hex(ink::PAPER),
            _ => own.to_owned(),
        };
        let _ = write!(out, r#" {name}="{shown}""#);
    }
    if let Some(cap) = cap.filter(|_| value("stroke-linecap").is_none()) {
        let _ = write!(out, r#" stroke-linecap="{cap}""#);
    }
    out.push_str(if is_empty { "/>" } else { ">" });
}

fn make_logo() -> String {
    let words = TextLayout::new(&TextSpec {
        text: "Fuse".into(),
        font: ink::display(62.0),
        runs: vec![],
        max_width: f64::INFINITY,
        align: Align::Left,
        wrap: false,
        line_height: None,
        max_lines: None,
    });
    let name = words.outline().expect("four letters have a shape").transformed(Matrix::shift(98.0, 8.0));
    let mut path = String::new();
    // Whole hundredths are finer than any screen and keep the path short.
    let short = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
    for figure in name.corners(0.05) {
        for (i, p) in figure.iter().enumerate() {
            let sign = ["M", "L", " "][i.min(2)];
            let _ = write!(path, "{sign}{} {}", short(p.x), short(p.y));
        }
        path.push('z');
    }
    let tia = mascot();
    let inside = &tia[tia.find('>').map_or(0, |i| i + 1)..tia.rfind("</svg>").unwrap_or(tia.len())];
    let width = name.bounds().right().ceil() + 2.0;
    format!(r##"<svg viewBox="0 0 {width} 96" xmlns="http://www.w3.org/2000/svg">{inside}<path d="{path}" fill="#000000"/></svg>"##)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::stage::offscreen::color_at;

    /// A page of 720 by 450 with an orange button.
    pub const PAGE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 450"><rect width="720" height="450" fill="#F4F0E6"/><rect x="48" y="240" width="150" height="44" fill="#FF5C00"/></svg>"##;

    #[test]
    fn a_page_is_drawn_at_its_own_size() {
        let image = Image::decode(&render(PAGE).unwrap(), None).unwrap();
        assert_eq!((image.width(), image.height()), (720, 450));
        assert_eq!(color_at(&image, 100, 260), [0xFF, 0x5C, 0]);
        assert!(render("<html/>").is_err());
    }

    #[test]
    fn fuses_artwork_is_plain_shapes_in_the_approved_colours() {
        let (wink, surprised) =
            (include_str!("../../../../design/mascots/tia/wink.svg"), include_str!("../../../../design/mascots/tia/surprised.svg"));
        for (name, svg) in [("mascot", mascot()), ("logo", logo()), ("wink", &plain(wink)), ("surprised", &plain(surprised))] {
            for gone in ["style", "class", "<text", "#43160A", "#FF7417", "#FFC93C", "#F3E9DC", "#B4552A"] {
                assert!(!svg.contains(gone), "{name} still has {gone}");
            }
            assert!(svg.contains("#FF5C00") && svg.contains(r#"stroke-linecap="butt""#), "{name}");
            assert!(render(svg).is_ok(), "{name}");
        }
        // Tia on the left, and black letters after her.
        let logo = Image::decode(&render(logo()).unwrap(), None).unwrap();
        assert!(logo.width() > 220 && logo.width() < 320, "{}", logo.width());
        assert!((98..logo.width() as i32).any(|x| color_at(&logo, x, 50) == [0, 0, 0]));
    }
}
