//! Turns the small part of SVG that Fuse uses into shapes: g, rect, circle, ellipse, line, path, polygon, polyline, text and tspan,
//! with plain presentation attributes and transform. Nothing is loaded, run or looked up outside the text itself.

use std::borrow::Cow;

use fuse_ui::*;
use quick_xml::events::Event;

use super::art::{Group, Part, Shape};
use super::color_names::NAMES;
use super::{ink, svg_path};

/// The drawing cannot be read, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable(pub &'static str);

const MAX_ELEMENTS: u32 = 400;
const MAX_DEPTH: usize = 24;
const MAX_LENGTH: usize = 200_000;

/// Replaces colours, so Tia follows the app's palette.
pub type Recolor = fn(Color) -> Color;

/// One child per drawn element, in drawing order, and the part of the plane that is seen.
pub fn parse(svg: &str, recolor: Option<Recolor>) -> Result<(Group, Rect), Unreadable> {
    let root = read_xml(svg)?;
    if root.name != "svg" {
        return Err(Unreadable("The drawing is not an SVG."));
    }
    let own = |name| root.plain(name).unwrap_or_default();
    let view = numbers(&root.plain("viewBox").map_or_else(|| format!("0 0 {} {}", own("width"), own("height")), str::to_owned))?;
    let [x, y, w, h] = view[..] else { return Err(NO_VIEW) };
    if w <= 0.0 || h <= 0.0 {
        return Err(NO_VIEW);
    }
    let mut drawer = Drawer { view: rect(x, y, w, h), recolor, elements: 0, stand_ins: vec![], filled: vec![] };
    let mut group = Group::default();
    let style = drawer.style(&root, &Style::default())?;
    drawer.children(&root, &style, &mut group, Matrix::IDENTITY, &mut vec![])?;
    drawer.fit_stand_ins(&mut group);
    Ok((group, drawer.view))
}

const NO_VIEW: Unreadable = Unreadable("The drawing has no usable viewBox.");
const NOT_XML: Unreadable = Unreadable("The drawing is not valid XML.");
const NOT_A_NUMBER: Unreadable = Unreadable("The drawing has a number that cannot be read.");
const TOO_MANY: Unreadable = Unreadable("The drawing has too many elements.");

#[derive(Default)]
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    nodes: Vec<Node>,
}

enum Node {
    Text(String),
    Element(Element),
}

impl Element {
    fn plain(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
    /// What its style says, or else its attribute.
    fn value(&self, name: &str) -> Option<&str> {
        let styled = self.plain("style").into_iter().flat_map(|s| s.split(';')).filter_map(|d| d.split_once(':'));
        styled.into_iter().find(|(key, _)| key.trim() == name).map(|(_, v)| v.trim()).or_else(|| self.plain(name).map(str::trim))
    }
}

fn read_xml(text: &str) -> Result<Element, Unreadable> {
    if text.len() > MAX_LENGTH {
        return Err(Unreadable("The drawing is too long."));
    }
    let mut reader = quick_xml::Reader::from_str(text);
    // The first one holds the root.
    let mut open = vec![Element::default()];
    let start = |e: &quick_xml::events::BytesStart| {
        let mut element = Element { name: e.local_name().as_ref().to_owned(), ..Default::default() };
        for a in e.attributes() {
            let a = a.map_err(|_| NOT_XML)?;
            // Those of other languages are none of Fuse's business.
            if a.key.prefix().is_none() {
                element
                    .attributes
                    .push((a.key.as_ref().to_owned(), quick_xml::escape::unescape(&a.value).map_err(|_| NOT_XML)?.into_owned()));
            }
        }
        Ok(element)
    };
    let add = |open: &mut Vec<Element>, text: &str| {
        let into = &mut open.last_mut().expect("the first one stays").nodes;
        match into.last_mut() {
            Some(Node::Text(before)) => before.push_str(text),
            _ => into.push(Node::Text(text.into())),
        }
    };
    loop {
        match reader.read_event().map_err(|_| NOT_XML)? {
            Event::Start(e) => {
                open.push(start(&e)?);
                // Checked while reading, so deep nesting cannot exhaust the stack.
                if open.len() > MAX_DEPTH + 1 {
                    return Err(Unreadable("The drawing is nested too deeply."));
                }
            }
            Event::Empty(e) => {
                let element = start(&e)?;
                open.last_mut().expect("the first one stays").nodes.push(Node::Element(element));
            }
            Event::End(_) => {
                let done = open.pop().filter(|_| !open.is_empty()).ok_or(NOT_XML)?;
                open.last_mut().expect("just looked").nodes.push(Node::Element(done));
            }
            Event::Text(t) => add(&mut open, &t),
            Event::CData(t) => add(&mut open, &t),
            Event::GeneralRef(r) => {
                add(&mut open, &quick_xml::escape::unescape(&format!("&{};", &*r)).map_err(|_| NOT_XML)?);
            }
            Event::DocType(_) => return Err(NOT_XML),
            Event::Eof => break,
            _ => {}
        }
    }
    let [top] = &mut open[..] else { return Err(NOT_XML) };
    let mut roots = std::mem::take(&mut top.nodes).into_iter().filter_map(|n| if let Node::Element(e) = n { Some(e) } else { None });
    roots.next().filter(|_| roots.next().is_none()).ok_or(NOT_XML)
}

#[derive(Clone)]
struct Style {
    fill: Option<Color>,
    stroke: Option<Color>,
    fill_opacity: f64,
    stroke_opacity: f64,
    stroke_width: f64,
    letter_spacing: f64,
    cap: Cap,
    join: Join,
    dash: Vec<f64>,
    font: Font,
    /// The font asked for is not on this PC.
    is_stand_in: bool,
    anchor: String,
    baseline: String,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: Some(Color::BLACK),
            stroke: None,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            stroke_width: 1.0,
            letter_spacing: 0.0,
            cap: Cap::Flat,
            join: Join::Miter,
            dash: vec![],
            font: ink::body(16.0),
            is_stand_in: false,
            anchor: "start".into(),
            baseline: "auto".into(),
        }
    }
}

/// Words in a font this PC does not have, where they are on the drawing, and where they start in their own units.
struct StandIn {
    /// Which child of which child.
    way: Vec<usize>,
    place: Rect,
    x: f64,
}

struct Drawer {
    view: Rect,
    recolor: Option<Recolor>,
    elements: u32,
    stand_ins: Vec<StandIn>,
    /// The filled shapes such words must not run into.
    filled: Vec<Rect>,
}

struct Piece {
    text: String,
    style: Style,
    shift: Point,
}

impl Drawer {
    fn count(&mut self) -> Result<(), Unreadable> {
        self.elements += 1;
        if self.elements > MAX_ELEMENTS { Err(TOO_MANY) } else { Ok(()) }
    }

    fn children(&mut self, parent: &Element, style: &Style, into: &mut Group, at: Matrix, way: &mut Vec<usize>) -> Result<(), Unreadable> {
        for node in &parent.nodes {
            let Node::Element(e) = node else { continue };
            self.count()?;
            let own = self.style(e, style)?;
            let mut group = Group { transform: e.plain("transform").map_or(Ok(Matrix::IDENTITY), read_transform)?, ..Default::default() };
            let here = group.transform.then(at);
            way.push(into.parts.len());
            match e.name.as_str() {
                "g" => self.children(e, &own, &mut group, here, way)?,
                "text" => {
                    self.text(e, &own, &mut group)?;
                    let words = Group { transform: Matrix::IDENTITY, ..group.clone() }.bounds();
                    let is_upright = here.m12 == 0.0 && here.m21 == 0.0 && here.m11 > 0.0;
                    if own.is_stand_in && own.anchor == "start" && is_upright && words.w > 0.0 {
                        self.stand_ins.push(StandIn { way: way.clone(), place: here.bounds(words), x: words.x });
                    }
                }
                _ => {
                    let Some(path) = self.shape(e, &own)? else {
                        way.pop();
                        continue;
                    };
                    if own.fill.is_some() {
                        self.filled.push(here.bounds(path.bounds()));
                    }
                    group.parts.push(Part::Shape(self.painted(path, &own)));
                }
            }
            way.pop();
            if let Some(opacity) = e.value("opacity") {
                group.opacity = number(opacity, 1.0, own.font.size)?.clamp(0.0, 1.0);
            }
            into.parts.push(Part::Group(group));
        }
        Ok(())
    }

    /// The face that stands in for a missing font is often wider, so words that fit in the real one would run under the picture beside
    /// them. They are narrowed to fit. Words that would need much more than that were meant to cross.
    fn fit_stand_ins(&self, root: &mut Group) {
        const GAP: f64 = 6.0;
        const NARROWEST: f64 = 0.7;
        for StandIn { way, place, x } in &self.stand_ins {
            let middle = place.y + place.h / 2.0;
            let beside = self.filled.iter().filter(|s| s.y < middle && s.bottom() > middle && s.h > place.h * 0.8 && s.w > place.h * 0.5);
            let limit = beside
                .filter_map(|s| if s.x > place.x + 1.0 { Some(s.x) } else { Some(s.right()).filter(|r| *r > place.x) })
                .fold(self.view.right(), f64::min);
            let fit = (limit - GAP - place.x) / place.w;
            if !(NARROWEST..1.0).contains(&fit) {
                continue;
            }
            let group = way.iter().fold(&mut *root, |g, i| match &mut g.parts[*i] {
                Part::Group(g) => g,
                Part::Shape(_) => unreachable!("only groups are counted on the way"),
            });
            group.transform = Matrix::scale_at(fit, 1.0, pt(*x, 0.0)).then(group.transform);
        }
    }

    /// None for anything that is not a shape or draws nothing.
    fn shape(&self, e: &Element, style: &Style) -> Result<Option<Path>, Unreadable> {
        let get = |name: &str, whole: f64| e.value(name).map(|v| number(v, whole, style.font.size)).transpose();
        let x = |name: &str| Ok(get(name, self.view.w)?.unwrap_or(0.0));
        let y = |name: &str| Ok(get(name, self.view.h)?.unwrap_or(0.0));
        Ok(match e.name.as_str() {
            "rect" => {
                let (w, h) = (x("width")?, y("height")?);
                if w <= 0.0 || h <= 0.0 {
                    return Ok(None);
                }
                let (rx, ry) = (get("rx", self.view.w)?, get("ry", self.view.h)?);
                let (rx, ry) = (rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0));
                Some(Path::rounded_xy(rect(x("x")?, y("y")?, w, h), rx.max(0.0).min(w / 2.0), ry.max(0.0).min(h / 2.0)))
            }
            "circle" => Some(x("r")?).filter(|r| *r > 0.0).map(|r| Ok(Path::ellipse(pt(x("cx")?, y("cy")?), r, r))).transpose()?,
            "ellipse" => {
                let (rx, ry) = (x("rx")?, y("ry")?);
                if rx > 0.0 && ry > 0.0 { Some(Path::ellipse(pt(x("cx")?, y("cy")?), rx, ry)) } else { None }
            }
            "line" => Some(Path::lines(&[pt(x("x1")?, y("y1")?), pt(x("x2")?, y("y2")?)], false)),
            "polygon" | "polyline" => {
                let n = numbers(e.plain("points").unwrap_or_default())?;
                let points: Vec<Point> = n.as_chunks::<2>().0.iter().map(|[x, y]| pt(*x, *y)).collect();
                (points.len() >= 2).then(|| Path::lines(&points, e.name == "polygon"))
            }
            "path" => e.plain("d").filter(|d| !d.is_empty()).map(svg_path::parse).transpose()?,
            _ => None,
        })
    }

    fn painted(&self, path: Path, s: &Style) -> Shape {
        let ink = |color: Option<Color>, opacity: f64| {
            color.map(|c| match self.recolor {
                Some(recolor) => recolor(c),
                None => c.alpha((c.a as f64 * opacity).round_ties_even() as u8),
            })
        };
        let line = ink(s.stroke, s.stroke_opacity).filter(|_| s.stroke_width > 0.0);
        let dash: Vec<f64> = s.dash.iter().map(|v| v / s.stroke_width).collect();
        Shape {
            path,
            fill: ink(s.fill, s.fill_opacity),
            pen: line.map(|c| Pen { cap: s.cap, dash_cap: s.cap, join: s.join, ..pen(c, s.stroke_width) }.dashed(&dash)),
        }
    }

    fn text(&mut self, e: &Element, style: &Style, into: &mut Group) -> Result<(), Unreadable> {
        let mut line = Line { at: Point::default(), pieces: vec![], after_space: true };
        self.words(e, style, &mut line, into)?;
        self.flush(&mut line, into);
        Ok(())
    }

    fn words(&mut self, e: &Element, own: &Style, line: &mut Line, into: &mut Group) -> Result<(), Unreadable> {
        let get = |name: &str, whole: f64| e.value(name).map(|v| number(v, whole, own.font.size)).transpose();
        let (x, y) = (get("x", self.view.w)?, get("y", self.view.h)?);
        if x.is_some() || y.is_some() {
            // A new position starts a new line, which is aligned on its own.
            self.flush(line, into);
            line.after_space = true;
        }
        line.at = pt(x.unwrap_or(line.at.x), y.unwrap_or(line.at.y));
        let mut shift = pt(get("dx", self.view.w)?.unwrap_or(0.0), get("dy", self.view.h)?.unwrap_or(0.0));
        for node in &e.nodes {
            match node {
                Node::Text(text) => {
                    let mut value = single_spaces(text);
                    if line.after_space {
                        value = value.trim_start().into();
                    }
                    if !value.is_empty() {
                        line.after_space = value.ends_with(' ');
                        line.pieces.push(Piece { text: value, style: own.clone(), shift: std::mem::take(&mut shift) });
                    }
                }
                Node::Element(child) if child.name == "tspan" => {
                    self.count()?;
                    let style = self.style(child, own)?;
                    self.words(child, &style, line, into)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn flush(&self, line: &mut Line, into: &mut Group) {
        let mut pieces = std::mem::take(&mut line.pieces);
        let Some(last) = pieces.last_mut() else { return };
        last.text.truncate(last.text.trim_end().len());
        let laid: Vec<_> = pieces.iter().map(letters).collect();
        let total: f64 = pieces.iter().zip(&laid).map(|(p, l)| p.shift.x + l.iter().map(|(_, w)| w).sum::<f64>()).sum();
        line.at.x -= match pieces[0].style.anchor.as_str() {
            "middle" => total / 2.0,
            "end" => total,
            _ => 0.0,
        };
        for (piece, laid) in pieces.iter().zip(laid) {
            line.at = line.at + piece.shift;
            let lift = piece.style.font.size
                * match piece.style.baseline.as_str() {
                    "middle" | "central" => 0.35,
                    "hanging" | "text-before-edge" | "text-top" => 0.78,
                    "text-after-edge" | "text-bottom" | "ideographic" => -0.2,
                    _ => 0.0,
                };
            for (text, advance) in laid {
                if let Some(path) = text.outline() {
                    let path = path.transformed(Matrix::shift(line.at.x, line.at.y + lift - text.baseline()));
                    into.parts.push(Part::Shape(self.painted(path, &piece.style)));
                }
                line.at.x += advance;
            }
        }
    }

    fn style(&self, e: &Element, inherited: &Style) -> Result<Style, Unreadable> {
        let mut s = inherited.clone();
        // Size first: the other values may be relative to it.
        if let Some(v) = e.value("font-size") {
            s.font.size = number(v, inherited.font.size, inherited.font.size)?.clamp(0.1, 4000.0);
        }
        let em = s.font.size;
        if let Some(v) = e.value("fill") {
            s.fill = read_color(v, s.fill);
        }
        if let Some(v) = e.value("stroke") {
            s.stroke = read_color(v, s.stroke);
        }
        if let Some(v) = e.value("fill-opacity") {
            s.fill_opacity = number(v, 1.0, em)?.clamp(0.0, 1.0);
        }
        if let Some(v) = e.value("stroke-opacity") {
            s.stroke_opacity = number(v, 1.0, em)?.clamp(0.0, 1.0);
        }
        if let Some(v) = e.value("stroke-width") {
            s.stroke_width = number(v, self.view.w, em)?.max(0.0);
        }
        if let Some(v) = e.value("letter-spacing") {
            s.letter_spacing = if v == "normal" { 0.0 } else { number(v, em, em)? };
        }
        if let Some(v) = e.value("stroke-linecap") {
            s.cap = match v {
                "round" => Cap::Round,
                "square" => Cap::Square,
                _ => Cap::Flat,
            };
        }
        if let Some(v) = e.value("stroke-linejoin") {
            s.join = match v {
                "round" => Join::Round,
                "bevel" => Join::Bevel,
                _ => Join::Miter,
            };
        }
        if let Some(v) = e.value("stroke-dasharray") {
            let d = numbers(v)?;
            s.dash = if d.iter().any(|v| *v < 0.0) || d.iter().sum::<f64>() == 0.0 {
                vec![]
            } else if d.len() % 2 == 0 {
                d
            } else {
                d.repeat(2)
            };
        }
        let mut named = None;
        if let Some(v) = e.value("font-family") {
            let (family, weight, is_stand_in) = read_family(v);
            s.font.family = family;
            s.is_stand_in = is_stand_in;
            named = weight;
        }
        if let Some(v) = e.value("font-style") {
            s.font.italic = matches!(v, "italic" | "oblique");
        }
        if let Some(v) = e.value("font-weight") {
            s.font.weight = match v {
                "bold" | "bolder" => 700,
                "normal" | "lighter" => 400,
                _ => v.parse().ok().filter(|w| (1..=999).contains(w)).unwrap_or(s.font.weight),
            };
        }
        // "Arial Black" stays black whatever weight is asked for.
        if let Some(weight) = named {
            s.font.weight = s.font.weight.max(weight);
        }
        if let Some(v) = e.value("text-anchor") {
            s.anchor = v.into();
        }
        if let Some(v) = e.value("dominant-baseline") {
            s.baseline = v.into();
        }
        Ok(s)
    }
}

/// Words that are placed together once it is known how wide they are.
struct Line {
    at: Point,
    pieces: Vec<Piece>,
    after_space: bool,
}

/// The whole piece, or single letters when it is spaced out, each with how far it moves on.
fn letters(piece: &Piece) -> Vec<(TextLayout, f64)> {
    let s = &piece.style;
    let lay = |text: &str| {
        TextLayout::new(&TextSpec {
            text: text.into(),
            font: s.font.clone(),
            runs: vec![],
            max_width: f64::INFINITY,
            align: Align::Left,
            wrap: false,
            line_height: None,
            max_lines: None,
        })
    };
    if s.letter_spacing == 0.0 {
        let whole = lay(&piece.text);
        let width = whole.size().w;
        return vec![(whole, width)];
    }
    let mut found: Vec<String> = vec![];
    for c in piece.text.chars() {
        match found.last_mut() {
            // An accent stays with its letter.
            Some(before) if ('\u{300}'..='\u{36F}').contains(&c) || ('\u{FE00}'..='\u{FE0F}').contains(&c) => before.push(c),
            _ => found.push(c.into()),
        }
    }
    found
        .iter()
        .map(|letter| {
            let laid = lay(letter);
            let width = laid.size().w + s.letter_spacing;
            (laid, width)
        })
        .collect()
}

fn single_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if !c.is_whitespace() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

/// As the SVG rules say, a colour that cannot be read leaves the inherited one.
fn read_color(value: &str, inherited: Option<Color>) -> Option<Color> {
    if matches!(value, "none" | "transparent") {
        return None;
    }
    if let Some(hex) = value.strip_prefix('#') {
        // Here alpha comes last.
        let digits: Option<Vec<u8>> = hex.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect();
        let bytes: Vec<u8> = match digits {
            Some(d) if matches!(d.len(), 3 | 4) => d.iter().map(|d| d * 17).collect(),
            Some(d) if matches!(d.len(), 6 | 8) => d.as_chunks::<2>().0.iter().map(|[a, b]| a * 16 + b).collect(),
            _ => return inherited,
        };
        return Some(Color::argb(bytes.get(3).copied().unwrap_or(255), bytes[0], bytes[1], bytes[2]));
    }
    if let Some(inside) = value.strip_prefix("rgb").and_then(|v| v.strip_suffix(')')).and_then(|v| v.split_once('(')).map(|(_, v)| v) {
        let parts: Vec<&str> = inside.split([' ', ',', '/']).filter(|p| !p.is_empty()).collect();
        if !matches!(parts.len(), 3 | 4) {
            return inherited;
        }
        let mut n = [0.0, 0.0, 0.0, 255.0];
        for (i, part) in parts.iter().enumerate() {
            let Ok(v) = part.trim_end_matches('%').parse::<f64>() else { return inherited };
            let v = if part.ends_with('%') {
                v * 255.0 / 100.0
            } else if i == 3 {
                v * 255.0
            } else {
                v
            };
            n[i] = v.clamp(0.0, 255.0);
        }
        let [r, g, b, a] = n.map(|v| v.round_ties_even() as u8);
        return Some(Color::argb(a, r, g, b));
    }
    let name = value.to_ascii_lowercase().replace("grey", "gray");
    if name == "currentcolor" {
        return Some(Color::BLACK);
    }
    match NAMES.binary_search_by_key(&name.as_str(), |(n, _)| n) {
        Ok(i) => {
            let [a, r, g, b] = NAMES[i].1.to_be_bytes();
            Some(Color::argb(a, r, g, b))
        }
        Err(_) => inherited,
    }
}

/// The first font of the list that is here, the weight in its name, and whether it only stands in for the one that was asked for.
fn read_family(value: &str) -> (Cow<'static, str>, Option<u16>, bool) {
    let is_plain = |c: char| c.is_alphabetic() || c.is_numeric() || " ,'\"-".contains(c);
    if value.is_empty() || value.chars().count() > 200 || !value.chars().all(is_plain) {
        return ("Segoe UI".into(), None, false);
    }
    let names = value.split(',').map(|n| n.trim_matches([' ', '\'', '"'])).filter(|n| !n.is_empty()).map(|n| match n {
        "sans-serif" | "system-ui" => "Segoe UI",
        "serif" => "Georgia",
        "monospace" => "Consolas",
        "cursive" => "Segoe Print",
        _ => n,
    });
    for (i, name) in names.enumerate() {
        if let Some((family, weight)) = find_family(name) {
            return (family.into(), weight, i > 0);
        }
    }
    ("Segoe UI".into(), None, true)
}

/// Steps it does not know are left out.
fn read_transform(value: &str) -> Result<Matrix, Unreadable> {
    let mut result = Matrix::IDENTITY;
    for step in value.split_inclusive(')') {
        let Some((name, inside)) = step.strip_suffix(')').and_then(|s| s.split_once('(')) else { continue };
        let name = name.trim_end();
        let is = |word: &str| name.ends_with(word);
        let n = numbers(inside)?;
        let at = |i: usize| n.get(i).copied();
        let or0 = |i: usize| at(i).unwrap_or(0.0);
        let step = if is("translate") {
            Matrix::shift(or0(0), or0(1))
        } else if is("scale") {
            let x = at(0).unwrap_or(1.0);
            Matrix::scale(x, at(1).unwrap_or(x))
        } else if is("rotate") {
            Matrix::turn_at(or0(0), pt(or0(1), or0(2)))
        } else if is("skewX") {
            Matrix::new(1.0, 0.0, or0(0).to_radians().tan(), 1.0, 0.0, 0.0)
        } else if is("skewY") {
            Matrix::new(1.0, or0(0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0)
        } else if let (true, [a, b, c, d, e, f]) = (is("matrix"), &n[..]) {
            Matrix::new(*a, *b, *c, *d, *e, *f)
        } else {
            Matrix::IDENTITY
        };
        // SVG does the rightmost step first.
        result = step.then(result);
    }
    Ok(result)
}

fn number(value: &str, whole: f64, em: f64) -> Result<f64, Unreadable> {
    let units = [("%", whole / 100.0), ("em", em), ("px", 1.0)];
    let (text, unit) = units.iter().find_map(|(end, unit)| value.strip_suffix(end).map(|t| (t, *unit))).unwrap_or((value, 1.0));
    match text.trim().parse::<f64>() {
        Ok(n) if n.abs() <= 1e6 => Ok(n * unit),
        _ => Err(NOT_A_NUMBER),
    }
}

/// Every number in the text; whatever is between them is skipped.
fn numbers(text: &str) -> Result<Vec<f64>, Unreadable> {
    let b = text.as_bytes();
    let digits = |mut i: usize| {
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let sign = |i: usize| if matches!(b.get(i), Some(b'+' | b'-')) { i + 1 } else { i };
    let (mut found, mut at) = (vec![], 0);
    while at < b.len() {
        let first = sign(at);
        let whole = digits(first);
        let mut end = if b.get(whole) == Some(&b'.') { digits(whole + 1) } else { whole };
        if end == first || (end == first + 1 && whole == first) {
            at += 1;
            continue;
        }
        if matches!(b.get(end), Some(b'e' | b'E')) {
            let power = sign(end + 1);
            if digits(power) > power {
                end = digits(power);
            }
        }
        found.push(number(&text[at..end], 1.0, 1.0)?);
        at = end;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(body: &str, size: i32) -> Surface {
        let (group, view) =
            parse(&format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\">{body}</svg>"), None).unwrap();
        picture(size, size, 1.0, |c| {
            c.fill_rect(view, Color::WHITE);
            group.draw(c);
        })
        .unwrap()
    }
    fn at(s: &Surface, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * s.width() + x) * 4) as usize;
        [s.pixels()[i + 2], s.pixels()[i + 1], s.pixels()[i]]
    }
    /// The box around everything that is not white, between two rows.
    fn inked(s: &Surface, top: i32, bottom: i32) -> Option<(i32, i32, i32, i32)> {
        let spots =
            (top..bottom).flat_map(|y| (0..s.width()).map(move |x| (x, y))).filter(|(x, y)| at(s, *x, *y).iter().any(|v| *v <= 200));
        spots.fold(None, |b, (x, y)| {
            Some(b.map_or((x, y, x, y), |(l, t, r, d): (i32, i32, i32, i32)| (l.min(x), t.min(y), r.max(x), d.max(y))))
        })
    }
    fn words(body: &str) -> Rect {
        let group = parse(&format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 720 450\">{body}</svg>"), None).unwrap().0;
        group.groups().last().unwrap().bounds()
    }
    fn kettle(font: &str) -> String {
        format!("<text x=\"20\" y=\"100\" font-size=\"30\" font-weight=\"800\" font-family=\"{font}\">Your kettle needs it</text>")
    }

    #[test]
    fn words_in_a_missing_font_are_narrowed_to_fit() {
        // The face that stands in is wider than the one asked for: it must not run under the panel, out of its button or off the page.
        for shape in [
            "<rect x=\"300\" width=\"420\" height=\"450\" fill=\"#C8A165\"/>",
            "<g transform=\"translate(100 0)\"><rect x=\"200\" width=\"420\" height=\"450\" fill=\"#C8A165\"/></g>",
            "<rect x=\"10\" y=\"70\" width=\"290\" height=\"50\" fill=\"#C8A165\"/>",
        ] {
            let free = words(&kettle("No Such Face"));
            assert!((300.0..390.0).contains(&free.right()), "{free:?}");
            let fitted = words(&format!("{shape}{}", kettle("No Such Face")));
            assert!((288.0..300.0).contains(&fitted.right()) && (free.x - fitted.x).abs() < 0.5, "{fitted:?}");
            // A font this PC has is drawn as it is.
            assert!((free.right() - words(&format!("{shape}{}", kettle("Segoe UI"))).right()).abs() < 0.5);
        }
    }

    #[test]
    fn words_meant_to_cross_a_picture_stay_as_they_are() {
        let crossed = words(&format!("<rect x=\"120\" width=\"600\" height=\"450\" fill=\"#C8A165\"/>{}", kettle("No Such Face")));
        assert!((words(&kettle("No Such Face")).right() - crossed.right()).abs() < 0.5);
    }

    #[test]
    fn shapes_and_transforms_land_where_a_browser_puts_them() {
        for (svg, x, y) in [
            ("<g transform=\"translate(10 20)\"><rect x=\"5\" y=\"5\" width=\"10\" height=\"10\" fill=\"#f00\"/></g>", 20, 30),
            ("<g fill=\"red\"><g transform=\"translate(40,40) scale(2)\"><circle r=\"5\"/></g></g>", 40, 40),
            ("<rect width=\"20\" height=\"4\" transform=\"rotate(90 50 50)\" x=\"48\" y=\"48\" fill=\"rgb(255,0,0)\"/>", 50, 60),
            ("<polygon points=\"10,10 90,10 50,90\" fill=\"#FF0000FF\"/>", 50, 30),
            ("<polyline points=\"10 50 90 50\" fill=\"none\" stroke=\"red\" stroke-width=\"6\"/>", 50, 50),
            ("<path d=\"M10 10h80v80h-80z\" fill=\"red\"/>", 50, 50),
            ("<path d=\"M20 50a30 30 0 1160 0\" fill=\"red\"/>", 50, 30),
            ("<path d=\"M10,90C10,10,90,10,90,90Z\" fill=\"red\"/>", 50, 60),
            ("<rect width=\"50%\" height=\"50%\" style=\"fill:red\"/>", 25, 25),
            ("<rect width=\"100\" height=\"100\" fill=\"red\" transform=\"matrix(.5 0 0 .5 50 50)\"/>", 75, 75),
        ] {
            assert_eq!(at(&draw(svg, 100), x, y), [255, 0, 0], "{svg}");
        }
    }

    #[test]
    fn tspan_lines_align_on_their_own() {
        let body = "<text x=\"100\" y=\"60\" text-anchor=\"middle\" font-size=\"30\" font-family=\"Arial\">WWWW<tspan x=\"100\" dy=\"60\">II</tspan></text>";
        let image = draw(body, 200);
        let (first, second) = (inked(&image, 30, 65).unwrap(), inked(&image, 90, 125).unwrap());
        for line in [first, second] {
            assert!((194..=206).contains(&(line.0 + line.2)), "{line:?}");
        }
        assert!(first.2 - first.0 > (second.2 - second.0) * 3);
        // Text sits on its baseline, as in SVG, not below it.
        assert!((36..=42).contains(&first.1), "{first:?}");
    }

    #[test]
    fn opacity_and_half_transparent_fills_mix_with_what_is_behind() {
        for attribute in ["opacity", "fill-opacity"] {
            let v = at(&draw(&format!("<rect width=\"100\" height=\"100\" fill=\"#000\" {attribute}=\".5\"/>"), 100), 50, 50)[0];
            assert!((126..=129).contains(&v), "{attribute}: {v}");
        }
    }

    #[test]
    fn broken_deep_and_huge_drawings_are_refused() {
        let deep = format!("<svg viewBox=\"0 0 9 9\">{}{}</svg>", "<g>".repeat(5000), "</g>".repeat(5000));
        let huge = format!("<svg viewBox=\"0 0 9 9\">{}</svg>", "<rect/>".repeat(500));
        for svg in [
            "",
            "<svg",
            "<svg viewBox=\"0 0 9 9\">",
            "<svg viewBox=\"0 0 9 9\"/><svg/>",
            "<html/>",
            "<svg viewBox=\"0 0 0 10\"/>",
            "<svg viewBox=\"0 0 10 10\"><path d=\"L5 5\"/></svg>",
            "<svg viewBox=\"0 0 10 10\"><path d=\"M0 0 A5 5 0 2 1 9 9\"/></svg>",
            "<svg viewBox=\"0 0 10 10\"><rect width=\"abc\" height=\"5\"/></svg>",
            "<!DOCTYPE svg [<!ENTITY a \"b\">]><svg viewBox=\"0 0 10 10\"/>",
            &deep,
            &huge,
        ] {
            assert!(parse(svg, None).is_err(), "{}", &svg[..svg.len().min(60)]);
        }
    }

    #[test]
    fn nothing_outside_the_drawing_is_touched() {
        let body = "<image href=\"file:///C:/Windows/win.ini\" width=\"100\" height=\"100\"/><script>x</script><text y=\"50\" font-family=\"file:///C:/x/#Evil\">a</text>";
        assert!(inked(&draw(body, 100), 0, 100).is_some());
    }

    #[test]
    fn colors_are_read_as_css_writes_them() {
        let read = |v| read_color(v, None);
        assert_eq!(read("LightGrey"), Some(Color::rgb(0xD3, 0xD3, 0xD3)));
        assert_eq!(read("#0f08"), Some(Color::argb(0x88, 0, 255, 0)));
        assert_eq!(read("rgba(10 20% 30 / 50%)"), Some(Color::argb(128, 10, 51, 30)));
        assert_eq!(read_color("nonsense", Some(Color::WHITE)), Some(Color::WHITE));
        assert!(NAMES.is_sorted_by_key(|n| n.0));
    }

    #[test]
    fn words_and_their_marks_are_kept() {
        assert_eq!(single_spaces(" a\n  b "), " a b ");
        let e = read_xml("<svg><text>a &amp; <![CDATA[<b>]]> &#x111;</text></svg>").unwrap();
        let Node::Element(text) = &e.nodes[0] else { panic!() };
        assert!(matches!(&text.nodes[..], [Node::Text(t)] if t == "a & <b> đ"));
    }
}
