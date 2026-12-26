//! Rebuilds a model's SVG from an allow list. Only basic shapes, text and plain presentation attributes survive, so scripts, event
//! handlers, styles and references to anything outside the drawing cannot.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::net::{length, number, shortest};
use crate::page_svg::{LOGO, MASCOT};
use crate::xml::{self, Element, Node, SVG, XmlError};

const MAX_DEPTH: usize = 8;

#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub chars: usize,
    pub elements: usize,
}

/// For a thumbnail, and for a whole page.
pub(crate) const PREVIEW: Limits = Limits { chars: 20_000, elements: 80 };
pub(crate) const PAGE: Limits = Limits { chars: 200_000, elements: 390 };

const SHAPES: [&str; 8] = ["rect", "circle", "ellipse", "line", "path", "polygon", "polyline", "text"];
const NUMERIC: [&str; 20] = [
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "dx",
    "dy",
    "width",
    "height",
    "font-size",
    "stroke-width",
    "opacity",
    "fill-opacity",
    "stroke-opacity",
];

/// The clean drawing, or why it cannot be used.
pub(crate) fn clean(svg: &str, report: &mut dyn FnMut(String), most: Limits) -> Result<String, String> {
    if svg.trim().is_empty() {
        return Err("The preview is empty.".into());
    }
    if length(svg) > most.chars {
        return Err("The preview is too large.".into());
    }
    let source = load(svg)?;
    if source.name != "svg" || !(source.ns.is_empty() || source.ns == SVG) {
        return Err("The preview is not an SVG.".into());
    }

    let mut root = Element::svg("svg");
    root.set("viewBox", &view_box(&source)?);
    let mut copying = Copying { count: 0, most: most.elements, removed: BTreeSet::new(), drawn: false };
    copying.copy(&source, &mut root)?;
    if !copying.removed.is_empty() {
        let removed = copying.removed.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
        report(format!("Removed from a preview: {removed}."));
    }
    if !copying.drawn {
        return Err("The preview draws nothing.".into());
    }
    Ok(root.write())
}

fn load(svg: &str) -> Result<Element, String> {
    // A bare "&" in a label is the model's most common XML mistake.
    let text = escape_bare_ampersands(svg.trim());
    // Depth is checked while the tree is built, so deep nesting cannot exhaust the stack.
    xml::parse(&text, true, MAX_DEPTH).map_err(|e| match e {
        XmlError::TooDeep => "The preview is nested too deeply.".into(),
        XmlError::Invalid(why) => format!("The preview is not valid XML: {why}"),
    })
}

fn escape_bare_ampersands(text: &str) -> String {
    static REFERENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A(amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);"));
    let mut parts = text.split('&');
    let mut out = String::from(parts.next().unwrap_or_default());
    for part in parts {
        out.push_str(if REFERENCE.is_match(part) { "&" } else { "&amp;" });
        out.push_str(part);
    }
    out
}

fn view_box(svg: &Element) -> Result<String, String> {
    const UNUSABLE: &str = "The preview has no usable viewBox.";
    let parts: Vec<&str> = match svg.attribute("viewBox") {
        Some(given) => given.split([' ', ',', '\t', '\r', '\n']).filter(|p| !p.is_empty()).collect(),
        None => vec!["0", "0", svg.attribute("width").unwrap_or_default(), svg.attribute("height").unwrap_or_default()],
    };
    if parts.len() != 4 {
        return Err(UNUSABLE.into());
    }
    let mut n = [0.0f64; 4];
    for (value, part) in n.iter_mut().zip(&parts) {
        *value = number(part).filter(|v| v.is_finite() && v.abs() <= 10_000.0).ok_or(UNUSABLE)?;
    }
    if n[2] <= 0.0 || n[3] <= 0.0 {
        return Err("The preview has an empty viewBox.".into());
    }
    Ok(n.map(shortest).join(" "))
}

struct Copying {
    count: usize,
    most: usize,
    removed: BTreeSet<String>,
    /// A shape was let through.
    drawn: bool,
}

impl Copying {
    fn copy(&mut self, from: &Element, to: &mut Element) -> Result<(), String> {
        let in_text = matches!(to.name.as_str(), "text" | "tspan");
        for node in &from.children {
            let child = match node {
                Node::Element(child) => child,
                Node::Text(text) | Node::CData(text) => {
                    if in_text {
                        to.push(Node::Text(text.clone()));
                    }
                    continue;
                }
                _ => continue,
            };
            let name = child.name.as_str();
            let shape = SHAPES.contains(&name);
            let allowed = (child.ns.is_empty() || child.ns == SVG) && if in_text { name == "tspan" } else { name == "g" || shape };
            if !allowed {
                self.removed.insert(format!("<{name}>"));
                continue;
            }
            self.count += 1;
            if self.count > self.most {
                return Err("The preview has too many elements.".into());
            }
            self.drawn |= shape;
            let mut copy = Element::svg(name);
            self.attributes(child, &mut copy);
            self.copy(child, &mut copy)?;
            to.push(Node::Element(copy));
        }
        Ok(())
    }

    fn attributes(&mut self, from: &Element, to: &mut Element) {
        for attribute in from.attributes.iter().filter(|a| !a.is_declaration()) {
            let name = attribute.name.as_str();
            if !attribute.ns.is_empty() {
                self.removed.insert(name.into());
            } else if name == "style" {
                for declaration in attribute.value.split(';') {
                    match declaration.split_once(':') {
                        Some((property, value)) if !property.is_empty() => self.set(to, property.trim(), value.trim()),
                        _ => {}
                    }
                }
            } else {
                self.set(to, name, attribute.value.trim());
            }
        }
    }

    fn set(&mut self, element: &mut Element, name: &str, value: &str) {
        if allowed(name, value) {
            element.set(name, value);
        } else {
            self.removed.insert(name.into());
        }
    }
}

/// A pattern of this file's own, so it is known to compile.
fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a fixed pattern")
}

fn allowed(name: &str, value: &str) -> bool {
    // .NET's \d and \p{L} do not reach past the first 65,536 characters, so neither do these.
    macro_rules! matches {
        ($source:literal) => {{
            static PATTERN: LazyLock<Regex> = LazyLock::new(|| pattern($source));
            PATTERN.is_match(value)
        }};
    }
    if length(value) > 4_000 {
        return false;
    }
    if NUMERIC.contains(&name) || name == "letter-spacing" {
        return matches!(r"\A-?([\d&&\x00-\x{FFFF}]{1,5}(\.[\d&&\x00-\x{FFFF}]{0,6})?|\.[\d&&\x00-\x{FFFF}]{1,6})(px|%|em)?\z");
    }
    match name {
        "id" => value == LOGO || value == MASCOT,
        "fill" | "stroke" => matches!(r"\A(#[0-9a-fA-F]{3,8}|[a-zA-Z]{3,20}|rgba?\([[\d&&\x00-\x{FFFF}]\s.,%]{5,30}\))\z"),
        "d" => matches!(r"\A[MmZzLlHhVvCcSsQqTtAaEe[\d&&\x00-\x{FFFF}]\s,.+\-]+\z"),
        "points" | "stroke-dasharray" => matches!(r"\A[[\d&&\x00-\x{FFFF}]\s,.+\-]+\z") || value == "none",
        "transform" => {
            matches!(r"\A(\s*(translate|scale|rotate|skewX|skewY|matrix)\([[\d&&\x00-\x{FFFF}]\s,.+\-]+\)\s*,?)+\z")
        }
        "font-family" => matches!(r"\A[[\p{L}\d&&\x00-\x{FFFF}] ,'\-]{1,100}\z"),
        "font-weight" | "font-style" | "text-anchor" | "dominant-baseline" | "stroke-linecap" | "stroke-linejoin" => {
            matches!(r"\A[a-zA-Z[\d&&\x00-\x{FFFF}]\-]{1,20}\z")
        }
        _ => false,
    }
}
