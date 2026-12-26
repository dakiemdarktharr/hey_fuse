//! What Claude is told about mockups, and the strict reading of what it answers.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use fuse_contracts::{Mockup, MockupElement, MockupKind, MockupMotion, PixelRect};
use regex::Regex;
use serde_json::{Map, Value as Out, json};

use crate::brand_lines;
use crate::frame::Frame;
use crate::json::{self, Json, Value};
use crate::region_image::round;
use crate::text::length;

const MAX_ELEMENTS: usize = 80;
const MAX_JSON: usize = 300_000;
const MAX_TEXT: usize = 1000;
/// In image pixels. A thicker real rule loses nothing by staying a picture.
const THICKEST_RULE: i32 = 8;

pub const SYSTEM: &str = include_str!("../prompts/mockup.txt");

const KINDS: [(&str, MockupKind); 8] = [
    ("box", MockupKind::Box),
    ("title", MockupKind::Title),
    ("text", MockupKind::Text),
    ("button", MockupKind::Button),
    ("input", MockupKind::Input),
    ("image", MockupKind::Image),
    ("icon", MockupKind::Icon),
    ("line", MockupKind::Line),
];
const MOTIONS: [(&str, MockupMotion); 6] = [
    ("none", MockupMotion::None),
    ("fade", MockupMotion::Fade),
    ("slideUp", MockupMotion::SlideUp),
    ("slideLeft", MockupMotion::SlideLeft),
    ("scale", MockupMotion::Scale),
    ("pop", MockupMotion::Pop),
];

fn named<T: Copy>(names: &[(&str, T)], name: &str) -> Option<T> {
    names.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, value)| *value)
}

fn name_of<T: PartialEq>(names: &[(&'static str, T)], value: T) -> &'static str {
    names.iter().find(|(_, v)| *v == value).map_or("", |(name, _)| name)
}

#[derive(Debug)]
pub struct Answer {
    pub background_hex: String,
    pub elements: Vec<MockupElement>,
    pub brand: Vec<String>,
    pub summary: String,
}

/// The mockup being changed, by id; None for a first rebuild.
pub type Current<'a> = Option<&'a HashMap<&'a str, &'a MockupElement>>;

/// Anything that is not exactly as asked is refused. Only boxes that reach past the picture are cut to it.
pub fn read(reply: &str, frame: Frame, current: Current, report: &dyn Fn(String)) -> Result<Answer, String> {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)^```[^\n{]*\n(?<json>.*)```$").unwrap());
    const OPEN: &str = "[MOCKUP]";
    let (start, end) = match (reply.find(OPEN), reply.rfind("[/MOCKUP]")) {
        (Some(start), Some(end)) if end > start => (start + OPEN.len(), end),
        _ => return Err("The answer has no [MOCKUP] block.".into()),
    };
    if reply[start..].contains(OPEN) {
        return Err("The answer has more than one [MOCKUP] block.".into());
    }
    let json = reply[start..end].trim();
    let json = FENCE.captures(json).and_then(|c| c.name("json")).map_or(json, |inside| inside.as_str());
    if length(json) > MAX_JSON {
        return Err("The mockup is too long to be real.".into());
    }
    const WHAT: &str = "The mockup";
    let document = json::parse_relaxed(json).map_err(|e| format!("The mockup: {e}"))?;
    let root = Fields::of(&document, WHAT)?;
    let background_hex = root.hex("background")?.ok_or("The mockup has no background.")?;

    let brand = root.get("brand").and_then(Json::list).ok_or("The mockup has no brand list.")?;
    // Lines that are not short and plain are dropped, never fatal: they are replayed into later prompts.
    let brand: Vec<_> = brand.iter().map(|line| line.text().map_or_else(|| format!("[{}]", line.kind()), str::to_owned)).collect();
    let brand = brand_lines::plain(brand.iter().map(String::as_str), report);

    let summary = root.text("summary")?.unwrap_or_default().trim();
    if length(summary) > 600 {
        return Err("The summary is too long.".into());
    }
    if current.is_some() && summary.is_empty() {
        return Err("The changed mockup has no summary.".into());
    }

    let list = root.get("elements").and_then(Json::list).ok_or("The mockup has no element list.")?;
    if list.is_empty() || list.len() > MAX_ELEMENTS {
        return Err(format!("The mockup needs 1 to {MAX_ELEMENTS} elements; it has {}.", list.len()));
    }
    let mut elements = vec![];
    let mut ids = HashSet::new();
    for (i, item) in list.iter().enumerate() {
        let what = format!("Element {}", i + 1);
        let element = element(item, &what, frame, current, report)?;
        if !ids.insert(element.id.clone()) {
            return Err(format!("{what} has the id of an earlier one."));
        }
        elements.push(element);
    }
    // In a first rebuild nothing has an id the editor follows yet, so a headline cut into overlapping pieces can still become one.
    if current.is_none() {
        merge_lettering(&mut elements, report);
    }
    Ok(Answer { background_hex, elements, brand, summary: summary.into() })
}

fn element(item: &Json, what: &str, frame: Frame, current: Current, report: &dyn Fn(String)) -> Result<MockupElement, String> {
    let f = Fields::of(item, what)?;
    let id = f.text("id")?.unwrap_or_default().trim();
    if id.is_empty() || length(id) > 40 {
        return Err(format!("{what} needs a short id."));
    }
    let kind = f.text("kind")?.ok_or_else(|| format!("{what} has no kind."))?;
    let mut kind = named(&KINDS, kind).ok_or_else(|| format!("{what} has an unknown kind."))?;
    let motion = named(&MOTIONS, f.text("motion")?.unwrap_or("none")).ok_or_else(|| format!("{what} has an unknown motion."))?;

    let numbers: Option<Vec<f64>> = f.get("box").and_then(Json::list).and_then(|list| list.iter().map(Json::number).collect());
    let Some(&[x, y, w, h]) = numbers.as_deref() else { return Err(format!("{what} needs a box of four numbers.")) };
    if w <= 0.0 || h <= 0.0 {
        return Err(format!("{what} has an empty box."));
    }
    let whole =
        [round(x / frame.scale_x()), round(y / frame.scale_y()), round((x + w) / frame.scale_x()), round((y + h) / frame.scale_y())];
    let cut = [whole[0].max(0), whole[1].max(0), whole[2].min(frame.source_width), whole[3].min(frame.source_height)];
    let [left, top, right, bottom] = cut;
    if right <= left || bottom <= top {
        return Err(format!("{what} is outside the picture."));
    }
    if cut != whole {
        report(format!("{what} reached past the picture and was cut to it."));
    }
    let bounds = PixelRect::new(left, top, right - left, bottom - top);
    let shorter = bounds.width.min(bounds.height);

    let text = f.text("text")?;
    if text.is_some_and(|text| length(text) > MAX_TEXT) {
        return Err(format!("{what} has too much text."));
    }
    let size = f.number("size", 0.0, frame.height.into())?;
    let mut pixels = f.flag("pixels")?;
    // The editor draws a line as its filled box, so a slanted one would be a solid block. As a picture it stays as it was.
    if current.is_none() && kind == MockupKind::Line && !pixels && shorter > THICKEST_RULE {
        (kind, pixels) = (MockupKind::Image, true);
        report(format!("{what} is a line too thick for a rule; its pixels are kept."));
    }
    // Lettering kept as pixels is shown as the picture, so it needs no size.
    let says = matches!(kind, MockupKind::Title | MockupKind::Text | MockupKind::Button | MockupKind::Input);
    if says && text.is_some_and(|text| !text.trim().is_empty()) && size == 0.0 && !pixels {
        return Err(format!("{what} has text but no size."));
    }
    let scale = f64::midpoint(frame.scale_x(), frame.scale_y());
    let radius = (f.number("radius", 0.0, frame.width.max(frame.height).into())? / scale).min(f64::from(shorter) / 2.0);
    let z = f.number("z", -1000.0, 1000.0)?;
    if z != z.floor() {
        return Err(format!("{what} has a z that is not a whole number."));
    }
    // The editor takes these pixels from where the element was first rebuilt. Something new has nothing there to show.
    if pixels && current.is_some_and(|current| !current.get(id).is_some_and(|was| was.uses_source_pixels)) {
        return Err(format!("{what} shows source pixels but had none before."));
    }
    Ok(MockupElement {
        id: id.into(),
        kind,
        bounds,
        text: text.filter(|text| !text.is_empty()).map(str::to_owned),
        fill_hex: f.hex("fill")?,
        text_hex: f.hex("color")?,
        font_size: tenths(size / frame.scale_y()),
        corner_radius: tenths(radius),
        bold: f.flag("bold")?,
        uses_source_pixels: pixels,
        z: z as i32,
        motion,
        angle: 0.0,
        control: None,
    })
}

fn tenths(value: f64) -> f64 {
    (value * 10.0).round_ties_even() / 10.0
}

/// Pieces of one piece of display lettering that overlap, such as a headline and the script word laid over it, become one element
/// around all of them: moved apart they would show torn halves of the same pixels. Retyped text is never merged.
fn merge_lettering(elements: &mut Vec<MockupElement>, report: &dyn Fn(String)) {
    let is_lettering = |e: &MockupElement| e.uses_source_pixels && matches!(e.kind, MockupKind::Title | MockupKind::Text);
    let mut i = 0;
    while i < elements.len() {
        let a = &elements[i];
        let overlapping = |b: &MockupElement| is_lettering(b) && a.bounds.intersect(b.bounds).is_some();
        let next = if is_lettering(a) { elements[i + 1..].iter().position(overlapping) } else { None };
        let Some(next) = next else {
            i += 1;
            continue;
        };
        let b = elements.remove(i + 1 + next);
        let a = &mut elements[i];
        let (left, top) = (a.bounds.x.min(b.bounds.x), a.bounds.y.min(b.bounds.y));
        let (right, bottom) = (a.bounds.right().max(b.bounds.right()), a.bounds.bottom().max(b.bounds.bottom()));
        // Words in reading order.
        let texts = if a.bounds.y <= b.bounds.y { [&a.text, &b.text] } else { [&b.text, &a.text] };
        let words: Vec<_> = texts.into_iter().flatten().map(String::as_str).filter(|text| !text.trim().is_empty()).collect();
        a.text = if words.is_empty() { None } else { Some(words.join(" ")) };
        a.kind = if a.kind == MockupKind::Title { a.kind } else { b.kind };
        a.bounds = PixelRect::new(left, top, right - left, bottom - top);
        a.z = a.z.max(b.z);
        report("Two overlapping pieces of lettering became one element.".into());
        // The larger one may now reach an element that was passed over.
        i = 0;
    }
}

/// The mockup as Claude should see it: in the frame's pixels, with the same keys it answers with.
pub fn write(mockup: &Mockup, frame: Frame) -> String {
    let elements = mockup.elements.iter().map(|e| {
        let at = frame.to_model(e.bounds);
        let mut o = Map::new();
        let mut set = |name: &str, value: Out| drop(o.insert(name.into(), value));
        set("id", json!(e.id));
        set("kind", json!(name_of(&KINDS, e.kind)));
        set("box", json!([at.x, at.y, at.width, at.height]));
        if let Some(text) = e.text.as_deref().filter(|text| !text.is_empty()) {
            set("text", json!(text));
        }
        if let Some(fill) = &e.fill_hex {
            set("fill", json!(fill));
        }
        if let Some(color) = &e.text_hex {
            set("color", json!(color));
        }
        if e.font_size > 0.0 {
            set("size", short(tenths(e.font_size * frame.scale_y())));
        }
        if e.corner_radius > 0.0 {
            set("radius", short(tenths(e.corner_radius * (frame.scale_x() + frame.scale_y()) / 2.0)));
        }
        if e.bold {
            set("bold", json!(true));
        }
        if e.uses_source_pixels {
            set("pixels", json!(true));
        }
        if e.z != 0 {
            set("z", json!(e.z));
        }
        if e.motion != MockupMotion::None {
            set("motion", json!(name_of(&MOTIONS, e.motion)));
        }
        Out::Object(o)
    });
    let elements: Vec<_> = elements.collect();
    let brand = brand_lines::plain(mockup.brand.iter().map(String::as_str), &|_| {});
    json!({ "brand": brand, "background": mockup.background_hex, "elements": elements }).to_string()
}

/// A whole number without a fraction, so nothing longer than needed is sent.
fn short(value: f64) -> Out {
    if value.fract() == 0.0 && value.abs() < 1e15 { json!(value as i64) } else { json!(value) }
}

/// An object's fields. A name given twice would let one reading differ from another, so it is refused.
struct Fields<'a> {
    fields: HashMap<&'a str, &'a Json>,
    what: &'a str,
}

impl<'a> Fields<'a> {
    fn of(json: &'a Json, what: &'a str) -> Result<Self, String> {
        let mut fields = HashMap::new();
        for (name, value) in json.fields().ok_or_else(|| format!("{what} is not an object."))? {
            if fields.insert(name.as_str(), value).is_some() {
                return Err(format!("{what} has a field twice."));
            }
        }
        Ok(Self { fields, what })
    }

    fn get(&self, name: &str) -> Option<&'a Json> {
        self.fields.get(name).copied()
    }

    fn set(&self, name: &str) -> Option<&'a Json> {
        self.get(name).filter(|value| !value.is_null())
    }

    fn text(&self, name: &str) -> Result<Option<&'a str>, String> {
        let Some(value) = self.set(name) else { return Ok(None) };
        value.text().map(Some).ok_or_else(|| format!("{}: \"{name}\" is not text.", self.what))
    }

    fn number(&self, name: &str, min: f64, max: f64) -> Result<f64, String> {
        let Some(value) = self.set(name) else { return Ok(0.0) };
        let n = value.number().ok_or_else(|| format!("{}: \"{name}\" is not a number.", self.what))?;
        if n >= min && n <= max { Ok(n) } else { Err(format!("{}: \"{name}\" is {n}, outside {min}..{max}.", self.what)) }
    }

    fn flag(&self, name: &str) -> Result<bool, String> {
        match self.set(name).map(|value| &value.value) {
            None => Ok(false),
            Some(Value::Bool(yes)) => Ok(*yes),
            Some(_) => Err(format!("{}: \"{name}\" is not true or false.", self.what)),
        }
    }

    fn hex(&self, name: &str) -> Result<Option<String>, String> {
        let Some(hex) = self.text(name)? else { return Ok(None) };
        let is_color = hex.len() == 7 && hex.starts_with('#') && hex[1..].bytes().all(|b| b.is_ascii_hexdigit());
        if is_color { Ok(Some(hex.to_uppercase())) } else { Err(format!("{}: \"{name}\" is \"{hex}\", not a #RRGGBB colour.", self.what)) }
    }
}
