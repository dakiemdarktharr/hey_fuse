//! A whole page drawn as SVG, on its way from Claude to a design app.

use crate::net::{fixed, number};
use crate::svg_sanitizer::{self, PAGE};
use crate::xml::{self, Element, MAX_TREE_DEPTH, Node};

pub const LOGO: &str = "fuse-logo";
pub const MASCOT: &str = "fuse-mascot";

/// Keeps only shapes, text and plain attributes, and tells `report` what was taken out. The error says why it cannot be used.
pub fn clean(svg: &str, report: &mut dyn FnMut(String)) -> Result<String, String> {
    svg_sanitizer::clean(svg, report, PAGE)
}

/// Puts Fuse's own artwork where the page left room for it, as large as fits and centered. The page keeps its other elements.
/// `mascot` and `logo` are already plain shapes. Returns the page, and how many places were filled.
pub fn fill(page: &str, mascot: &str, logo: &str) -> Result<(String, usize), String> {
    // The space between two tspans is a space between two words.
    let mut root = read(page, true)?;
    let mut filled = 0;
    fill_in(&mut root, mascot, logo, &mut filled)?;
    Ok((root.write(), filled))
}

fn read(svg: &str, keep_space: bool) -> Result<Element, String> {
    xml::parse(svg, keep_space, MAX_TREE_DEPTH).map_err(|_| "The page is not valid XML.".into())
}

fn fill_in(parent: &mut Element, mascot: &str, logo: &str, filled: &mut usize) -> Result<(), String> {
    for node in &mut parent.children {
        let Node::Element(place) = node else { continue };
        let art = match place.attribute("id").map(|id| id == LOGO) {
            Some(is_logo) => {
                place.remove("id");
                artwork(place, is_logo, if is_logo { logo } else { mascot })?
            }
            None => None,
        };
        // Places inside a filled one are still counted, though they go with it.
        fill_in(place, mascot, logo, filled)?;
        if let Some(art) = art {
            *place = art;
            *filled += 1;
        }
    }
    Ok(())
}

/// The group that takes a place's spot, or None when it is not a rectangle with a size.
fn artwork(place: &Element, is_logo: bool, art: &str) -> Result<Option<Element>, String> {
    let of = |name: &str| place.attribute(name).and_then(|v| number(v.strip_suffix("px").unwrap_or(v))).unwrap_or(0.0);
    let (x, y, width, height) = (of("x"), of("y"), of("width"), of("height"));
    if place.name != "rect" || width <= 0.0 || height <= 0.0 {
        return Ok(None);
    }
    let art = read(art, false)?;
    let sides: Option<Vec<f64>> = art.attribute("viewBox").and_then(|b| b.split(' ').map(number).collect());
    let Some(&[left_edge, top_edge, across, down]) = sides.as_deref() else {
        return Err("Fuse's own artwork has no usable viewBox.".into());
    };
    let scale = (width / across).min(height / down);
    // The logo keeps to the left edge its column has.
    let left = if is_logo { x } else { x + (width - across * scale) / 2.0 };
    let top = y + (height - down * scale) / 2.0;
    let mut group = Element::svg("g");
    group.set(
        "transform",
        &format!(
            "translate({} {}) scale({})",
            fixed(left - left_edge * scale, 0, 3),
            fixed(top - top_edge * scale, 0, 3),
            fixed(scale, 0, 4)
        ),
    );
    for node in art.children {
        group.push(node);
    }
    if let Some(transform) = place.attribute("transform") {
        let mut outer = Element::svg("g");
        outer.set("transform", transform);
        outer.push(Node::Element(group));
        return Ok(Some(outer));
    }
    Ok(Some(group))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ART: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 50\"><circle r=\"5\" fill=\"#FF5C00\"/></svg>";

    #[test]
    fn artwork_in_pixels_matches_unitless_places() {
        let svg = r#"<svg viewBox="0 0 1440 900"><rect id="fuse-logo" x="80px" y="20px" width="132px" height="44px"/><rect id="fuse-mascot" x="80px" y="20px" width="132px" height="44px"/></svg>"#;
        let render = |s: &str| fill(&clean(s, &mut |_| {}).unwrap(), ART, ART).unwrap();
        let expected = render(&svg.replace("px", ""));
        assert_eq!(expected.1, 2);
        assert_eq!(render(svg), expected);
    }

    #[test]
    fn a_transformed_place_is_like_a_transformed_parent() {
        for (id, transform) in [(MASCOT, "translate(400 100)"), (LOGO, "rotate(45)")] {
            let place = format!(r#"<rect id="{id}" x="30" y="40" width="220" height="220" "#);
            let attr = format!(r#"transform="{transform}""#);
            let render = |body| {
                let svg = format!(r#"<svg viewBox="0 0 1440 900">{body}</svg>"#);
                fill(&clean(&svg, &mut |_| {}).unwrap(), ART, ART).unwrap()
            };
            assert_eq!(render(format!("<g {attr}>{place}/></g>")), render(format!("{place}{attr}/>")));
        }
    }

    #[test]
    fn fuse_artwork_fills_the_places_left_for_it() {
        let page = clean(
            r#"<svg viewBox="0 0 1440 900"><rect id="hero" width="10" height="10"/><g><rect id="fuse-mascot" x="100" y="100" width="200" height="200"/></g><rect id="fuse-logo" x="80" y="20" width="400" height="50"/></svg>"#,
            &mut |_| {},
        )
        .unwrap();
        assert!(!page.contains("hero"));
        let (svg, filled) = fill(&page, ART, ART).unwrap();
        assert_eq!(filled, 2);
        assert!(svg.contains("translate(100 150) scale(2)"), "{svg}");
        assert!(svg.contains("translate(80 20) scale(1)"), "{svg}");
        assert!(!svg.contains("fuse-"));
    }

    #[test]
    fn words_in_two_styles_keep_the_space_between_them() {
        let page = clean(
            r##"<svg viewBox="0 0 1440 900"><text x="80" y="200"><tspan>Bring the</tspan> <tspan fill="#FF5C00">toaster</tspan></text></svg>"##,
            &mut |_| {},
        )
        .unwrap();
        let (svg, _) = fill(&page, ART, ART).unwrap();
        assert!(svg.contains("the</tspan> <tspan"), "{svg}");
    }

    #[test]
    fn a_page_may_be_larger_than_a_thumbnail_but_not_endless() {
        let with = |n| format!("<svg viewBox=\"0 0 1440 900\">{}</svg>", "<rect width=\"1\" height=\"1\"/>".repeat(n));
        assert!(clean(&with(300), &mut |_| {}).is_ok());
        assert!(clean(&with(500), &mut |_| {}).is_err());
    }

    #[test]
    fn a_page_that_is_not_xml_is_an_error_and_not_a_panic() {
        assert!(fill("<svg", ART, ART).is_err());
        assert!(fill("<svg><rect id='fuse-logo' width='1' height='1'/></svg>", ART, "<svg/>").is_err());
    }
}
