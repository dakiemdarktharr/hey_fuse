//! The C# `MeasureTests`. The pictures with lettering were drawn by the C# tests' own code, so the glyphs are Windows' own.

use std::path::Path;
use std::sync::Arc;

use fuse_contracts::{Cancel, DesignAdvisor as _, Fail, PixelRect, Screenshot};
use serde_json::Value;

use super::*;
use crate::DesignAdvisor;

fn file(folder: &str, name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(folder).join(name)).unwrap()
}

fn measured(png: &[u8]) -> Measurement {
    analyze(png, &Cancel::new()).unwrap()
}

fn facts(png: &[u8]) -> String {
    describe(&measured(png))
}

fn png(width: u32, height: u32, rgba: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(width, height, |x, y| image::Rgba(rgba(x, y)));
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn shot(png: Vec<u8>) -> Screenshot {
    let picture = image::load_from_memory(&png).unwrap();
    let (width, height) = (picture.width() as i32, picture.height() as i32);
    Screenshot::new(png, width, height, PixelRect::new(0, 0, width, height))
}

fn overlaps(a: PixelRect, b: PixelRect) -> bool {
    a.intersect(b).is_some()
}

fn samples() -> Vec<Value> {
    serde_json::from_slice(&file("samples", "samples.json")).unwrap()
}

fn flaw_bounds(flaw: &Value) -> PixelRect {
    let n: Vec<i32> = flaw["bounds"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i32).collect();
    PixelRect::new(n[0], n[1], n[2], n[3])
}

#[test]
fn the_committed_manifest_matches_its_pictures() {
    let samples = samples();
    let names: Vec<&str> = samples.iter().map(|s| s["file"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "poster-event.png",
            "ui-form.png",
            "slide-dense.png",
            "microcopy-dialog.png",
            "photo-landscape.png",
            "illustration-character.png",
            "poster-crowded.png",
            "logo-thin.png",
            "ui-clean.png",
        ]
    );
    for sample in &samples {
        let shot = shot(file("samples", sample["file"].as_str().unwrap()));
        for flaw in sample["flaws"].as_array().unwrap() {
            let b = flaw_bounds(flaw);
            assert!(b.x >= 0 && b.y >= 0 && b.width > 0 && b.height > 0 && b.right() <= shot.width && b.bottom() <= shot.height);
        }
    }
}

#[test]
fn finds_every_measurable_flaw_in_the_samples() {
    let mut checked = 0;
    for sample in samples() {
        let name = sample["file"].as_str().unwrap();
        let measured = measured(&file("samples", name));
        for flaw in sample["flaws"].as_array().unwrap() {
            let Some(measurable) = flaw["measurable"].as_str() else { continue };
            checked += 1;
            let place = flaw_bounds(flaw);
            let found = if measurable == "contrast" {
                measured.text.iter().any(|l| l.contrast() < 4.5 && overlaps(l.bounds, place))
            } else {
                measured.alignment.iter().any(|m| overlaps(m.first, place) || overlaps(m.second, place))
            };
            assert!(found, "{name}: {} was not measured.", flaw["id"]);
        }
    }
    assert!(checked >= 4);
}

#[test]
fn reports_no_problem_on_the_clean_sample() {
    let measured = measured(&file("samples", "ui-clean.png"));
    assert!(measured.text.len() >= 5, "The five lines of text should be found.");
    assert!(measured.text.iter().all(|l| l.contrast() >= 4.5));
    assert!(measured.alignment.is_empty());
}

#[test]
fn measures_text_lines_not_words_or_buttons() {
    let clean = measured(&file("samples", "ui-clean.png"));
    let poster = measured(&file("samples", "poster-crowded.png"));
    // The 56 px button is not a line of text, and its label is.
    assert!(clean.text.iter().all(|l| l.bounds.height < 50));
    assert!(clean.text.iter().any(|l| l.bounds.y > 340 && l.bounds.y < 396 && l.text.hex() == "#FFFFFF"));
    // The first headline is one line, not one box per word.
    assert!(poster.text.iter().any(|l| l.bounds.y < 60 && l.bounds.width > 450));
}

/// Blue boxes one under another with these gaps, as the C# test draws them.
fn cards(gaps: [u32; 3]) -> Vec<u8> {
    let mut tops = vec![20];
    for gap in gaps {
        tops.push(tops.last().unwrap() + 56 + gap);
    }
    png(400, 400, |x, y| {
        let inside = (40..340).contains(&x) && tops.iter().any(|t| (*t..t + 56).contains(&y));
        if inside { [70, 130, 180, 255] } else { [255; 4] }
    })
}

#[test]
fn reports_gaps_that_are_almost_equal() {
    for [first, second, third] in [[14, 16, 17], [24, 24, 29]] {
        let facts = facts(&cards([first, second, third]));
        assert!(facts.contains(&format!("gaps {first}, {second}, {third} px")), "{facts}");
        assert!(facts.contains(&format!("{second} px would even them")), "{facts}");
    }
}

#[test]
fn says_nothing_about_even_or_plainly_different_gaps() {
    // Even; rounding when a screen is scaled; a group set apart on purpose.
    for gaps in [[16, 16, 16], [16, 17, 16], [12, 12, 40]] {
        assert!(!facts(&cards(gaps)).contains("almost"), "{gaps:?}");
    }
}

#[test]
fn reports_a_line_sized_almost_like_its_neighbours() {
    for language in ["vi", "en"] {
        let of = |kind: &str| facts(&file("drawn", &format!("lines-{language}-{kind}.png")));
        assert!(!of("even").contains("almost"));
        assert!(of("size").contains("Text sizes almost equal"));
        assert!(of("pitch").contains("Line spacing almost even"));
    }
}

#[test]
fn points_at_the_line_of_another_size_and_not_at_the_one_with_capitals() {
    let line = |i: i32, letters: i32, rise: i32| {
        let baseline = 60 + i * 34;
        let bounds = PixelRect::new(40, baseline - rise, 200, rise + 4);
        TextLine { bounds, text: Rgb::new(0, 0, 0), background: Rgb::new(255, 255, 255), letters, baseline }
    };
    // Capitals make the third line's band higher, though it stands no higher than the others.
    let found = consistency(&[], &[line(0, 12, 19), line(1, 12, 19), line(2, 14, 19), line(3, 14, 22)]);
    let [only] = found.as_slice() else { panic!("{} series", found.len()) };
    assert_eq!(only.odd.y, 60 + 3 * 34 - 22);
}

#[test]
fn says_nothing_about_equal_lines_with_capitals_or_digits() {
    for language in ["vi", "en"] {
        let facts = facts(&file("drawn", &format!("lines-{language}-capitals.png")));
        assert!(!facts.contains("almost"), "{facts}");
    }
}

#[test]
fn says_nothing_about_sizes_or_spacing_on_the_samples() {
    for name in ["ui-clean.png", "ui-form.png", "slide-dense.png"] {
        assert!(!facts(&file("samples", name)).contains("almost even"), "{name}");
    }
}

#[test]
fn large_lettering_needs_a_clearer_offset_to_count_as_misaligned() {
    // 4 px is what the side spacing of large letters can add up to.
    for (offset, reported) in [(4, false), (12, true)] {
        let facts = facts(&file("drawn", &format!("large-{offset}.png")));
        assert_eq!(facts.contains("almost aligned"), reported, "{offset}: {facts}");
    }
}

#[test]
fn contrast_follows_wcag() {
    let white = Rgb::new(255, 255, 255);
    for (color, expected) in [(Rgb::new(0, 0, 0), 21.0), (Rgb::new(0x76, 0x76, 0x76), 4.54), (white, 1.0)] {
        assert!((Rgb::contrast(color, white) - expected).abs() < 0.005);
    }
}

#[test]
fn reports_colors_of_the_image() {
    // Left three quarters red, the rest blue.
    let picture = png(40, 20, |x, _| if x < 30 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
    let text = DesignAdvisor::new(Arc::new(|_| {})).measure(&shot(picture), &Cancel::new()).unwrap();
    assert!(text.contains("Image 40x20"));
    assert!(text.contains("#FF0000 75%"), "{text}");
    assert!(text.contains("#0000FF 25%"), "{text}");
}

#[test]
fn reads_transparency_as_white_and_a_flat_image_as_empty() {
    let measured = measured(&png(32, 32, |_, _| [0; 4]));
    assert_eq!(measured.colors.len(), 1);
    assert_eq!(measured.colors[0].0.hex(), "#FFFFFF");
    assert!(measured.text.is_empty());
    assert!(measured.margins.is_none());
    assert_eq!(measured.empty_share, 1.0);
}

#[test]
fn can_be_cancelled() {
    let cancel = Cancel::new();
    cancel.cancel();
    let advisor = DesignAdvisor::new(Arc::new(|_| {}));
    let shot = shot(png(8, 8, |_, _| [9, 9, 9, 255]));
    assert_eq!(advisor.measure(&shot, &cancel), Err(Fail::Cancelled));
}

#[test]
fn a_picture_that_cannot_be_read_fails_with_words_for_the_user() {
    let advisor = DesignAdvisor::new(Arc::new(|_| {}));
    let broken = Screenshot::new(*b"not a picture", 8, 8, PixelRect::new(0, 0, 8, 8));
    let Err(Fail::Because { message, .. }) = advisor.measure(&broken, &Cancel::new()) else { panic!("it was read") };
    assert!(message.starts_with("Fuse could not read"));
}

#[test]
fn a_picture_one_pixel_wide_is_measured_without_trouble() {
    for (width, height) in [(1, 1), (1, 40), (40, 1)] {
        assert!(facts(&png(width, height, |x, y| [(x * 90) as u8, (y * 90) as u8, 0, 255])).starts_with("Image "));
    }
}
