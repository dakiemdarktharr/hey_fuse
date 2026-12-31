//! Finds the signs of a machine-made page that can be seen in its shapes and words. A sign is a default nobody chose, not proof of
//! anything, so what the user asked for in so many words is left alone.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::net::{fixed, length, lower, number, shortest};
use crate::xml::{self, Element, MAX_TREE_DEPTH};

const HEADING_SIZE: f64 = 28.0;

struct Words {
    text: String,
    x: f64,
    y: f64,
    size: f64,
    fill: Option<String>,
    font: String,
    has_accent: bool,
    order: usize,
}

impl Words {
    /// About as wide as the letters are; the design app has the real measure.
    fn width(&self) -> f64 {
        length(&self.text) as f64 * self.size * 0.52
    }

    fn count(&self) -> usize {
        self.text.split(' ').filter(|w| !w.is_empty()).count()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Rect,
    Round,
    /// A path or polygon whose outline is not worked out.
    Free,
}

struct Shape {
    kind: Kind,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
    fill: Option<String>,
    stroke: Option<String>,
    opacity: f64,
    order: usize,
}

impl Shape {
    fn right(&self) -> f64 {
        self.x + self.width
    }
    fn bottom(&self) -> f64 {
        self.y + self.height
    }
    fn holds(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }
    fn holds_shape(&self, o: &Shape) -> bool {
        o.x >= self.x - 1.0 && o.y >= self.y - 1.0 && o.right() <= self.right() + 1.0 && o.bottom() <= self.bottom() + 1.0
    }
}

/// .NET matches on UTF-16, where a character past U+FFFF is two units that are no letters. U+FFFF, which no XML can hold, stands
/// for each of them.
fn units(text: &str) -> Cow<'_, str> {
    if text.chars().all(|c| c <= '\u{FFFF}') {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.chars().flat_map(|c| if c <= '\u{FFFF}' { [Some(c), None] } else { [Some('\u{FFFF}'); 2] }).flatten().collect())
}

/// A pattern of this file's own, so it is known to compile. `\w` and `\W` are .NET's.
fn pattern(source: &str) -> Regex {
    let source = source.replace(r"\W", r"[^\p{L}\p{Mn}\p{Nd}\p{Pc}]").replace(r"\w", r"\p{L}\p{Mn}\p{Nd}\p{Pc}");
    Regex::new(&source).expect("a fixed pattern")
}

macro_rules! patterns {
    ($($name:ident = $source:literal;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| pattern($source));)*
    };
}

// `[\w]` stands for .NET's word characters inside and outside a class.
patterns! {
    MARKER = r"\A\W?0\d\b\W*\z|\A0\d\s*[./—–|\-]\s*\S";
    HOLLOW = r"(?i)\b(elevate|seamless(ly)?|unleash|supercharge|effortless(ly)?|empower|revolutioni[sz]e|game.chang[\w]+|next.level|world.class|cutting.edge|all.in.one|unlock|get started|learn more)\b";
    CONTRAST = r"(?i)\bnot (just|only) \b.*\b(but|it's|it is)\b|\A(no|not|less|more|zero) [[\w]' \-]{2,30}[.,] (no|not|just|more|only|zero|a)\b|\A([A-Z][[\w]']+( [[\w]']+){0,2}\. ){2}[A-Z][[\w]']+( [[\w]']+){0,2}\.\z";
    PROOF = r"(?i)\b(trusted|loved|used) by\b|★|⭐|\b\d(\.\d)?/5\b|\b\d[\d,.]*\+? (happy )?(customers|users|teams|designers|companies)\b";
    EMOJI = r"\x{FFFF}|[\x{2600}-\x{26FF}\x{2728}\x{2705}\x{274C}]";
    ARROW = r"[[\w]]\s*[→↗➔➜›»]\s*\z";
    FIGURE = r"(?i)\A\W{0,2}\d[\d.,]*\s?(%|x|k|m|b|s|ms|h|min)?\W{0,2}\z";
    WORN = r"(?i)\A'?(Inter( Tight)?|Geist( Mono)?|Roboto|Poppins|Space Grotesk|Instrument Serif|Fraunces|Playfair Display)\b";
    SERIF = r"(?i)\b(serif|Garamond|Playfair|Fraunces|Lora|Merriweather|Caslon|Bodoni|Baskerville|Newsreader|Cormorant|Crimson|Georgia|Times)\b";
    STEP = r"(translate|scale)\(([^)]*)\)";
    SPACES = r"\s+";
}

fn said(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(&units(text))
}

/// "serif" counts only when it is not the end of "sans-serif".
fn is_serif(font: &str) -> bool {
    let font = units(font);
    SERIF.find_iter(&font).any(|m| {
        !m.as_str().eq_ignore_ascii_case("serif") || !font.get(..m.end()).is_some_and(|before| lower(before).ends_with("sans-serif"))
    })
}

fn short(text: &str) -> String {
    if length(text) <= 48 {
        return text.into();
    }
    let start: Vec<u16> = text.encode_utf16().take(47).collect();
    format!("{}…", String::from_utf16_lossy(&start))
}

/// Up to six of what was said, each once, in quotes.
fn list<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    let mut seen = HashSet::new();
    let quoted: Vec<String> = items.into_iter().filter(|s| seen.insert(*s)).take(6).map(|s| format!("\"{}\"", short(s))).collect();
    quoted.join("; ")
}

fn texts_of<'a>(words: impl IntoIterator<Item = &'a &'a Words>) -> String {
    list(words.into_iter().map(|t| t.text.as_str()))
}

/// The first of the largest.
fn first_max<T>(items: impl Iterator<Item = T>, key: impl Fn(&T) -> f64) -> Option<T> {
    items.reduce(|best, next| if key(&next) > key(&best) { next } else { best })
}

/// Groups in the order their first member comes.
fn group_by<T: Copy, K: PartialEq>(items: impl Iterator<Item = T>, key: impl Fn(T) -> K) -> Vec<(K, Vec<T>)> {
    let mut groups: Vec<(K, Vec<T>)> = Vec::new();
    for item in items {
        let k = key(item);
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(group) => group.1.push(item),
            None => groups.push((k, vec![item])),
        }
    }
    groups
}

/// `asked` is everything the user said about the page: a look they named is theirs, not a sign.
///
/// Returns one line per sign: what kind, then after a colon the words it is about, then what to do instead. Empty for a clean page.
/// The error says why the page could not be read.
pub fn find(svg: &str, asked: &str) -> Result<Vec<String>, String> {
    // The space between two tspans is a space between two words.
    let root = xml::parse(svg, true, MAX_TREE_DEPTH).map_err(|_| "The page is not valid XML.")?;
    let sides: Vec<f64> = root.attribute("viewBox").ok_or("The page has no viewBox.")?.split(' ').map(as_number).collect();
    // A side that is not there matches no ground.
    let [page_width, page_height] = [2, 3].map(|i| sides.get(i).copied().unwrap_or(f64::INFINITY));
    let (all, shapes) = flatten(&root, [page_width, page_height]);
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let texts: Vec<&Words> = all.iter().collect();
    let asked = lower(asked);
    let was_asked = |words: &[&str]| words.iter().any(|w| asked.contains(w));
    let mut signs = Vec::new();
    let headings: Vec<&Words> = texts.iter().copied().filter(|t| t.size >= HEADING_SIZE && t.count() > 1).collect();
    let title = first_max(texts.iter().copied().filter(|t| t.count() > 1), |t| t.size);

    // ---- Words that add nothing
    let badge = title.and_then(|title| {
        shapes.iter().find(|s| {
            let above = title.y - title.size - s.bottom();
            s.kind == Kind::Rect
                && s.height > 14.0
                && s.height <= 46.0
                && s.radius >= s.height * 0.35
                && s.width < 420.0
                && above > -4.0
                && above < 110.0
                && s.x < title.x + title.width()
                && texts.iter().any(|t| t.size <= 17.0 && s.holds(t.x, t.y))
        })
    });
    if let Some(badge) = badge
        && !was_asked(&["badge", "pill", "huy hiệu"])
    {
        let inside = list(texts.iter().filter(|t| badge.holds(t.x, t.y)).map(|t| t.text.as_str()));
        signs.push(format!("A badge above the headline: {inside}. Remove it and its text."));
    }
    let mut taken = HashSet::new();
    let labels: Vec<&Words> = headings
        .iter()
        .filter_map(|h| {
            texts.iter().copied().find(|t| {
                let above = h.y - h.size - t.y;
                t.size <= 18.0 && t.size < h.size * 0.6 && t.count() <= 6 && (t.x - h.x).abs() < 24.0 && above > -4.0 && above < 64.0
            })
        })
        .filter(|label| !is_button(label, &shapes) && !badge.is_some_and(|b| b.holds(label.x, label.y)))
        .filter(|label| taken.insert(label.order))
        .collect();
    if !labels.is_empty() && !was_asked(&["eyebrow", "kicker", "label above"]) {
        signs.push(format!("Small labels above headings: {}. Remove them; move the heading up or keep the space even.", texts_of(&labels)));
    }
    if texts.iter().filter(|t| said(&MARKER, &t.text)).count() >= 2 && !was_asked(&["number", "step", "bước", "đánh số"]) {
        signs.push("Numbered markers such as 01, 02. Remove them.".into());
    }
    // One line under every heading is a habit; under a few it is content.
    let lines: Vec<&Words> = headings
        .iter()
        .copied()
        .filter(|h| !headings.iter().any(|o| o.order != h.order && o.x == h.x && o.y > h.y && o.y - h.y < h.size * 1.5))
        .collect();
    let under: Vec<&Words> = lines
        .iter()
        .filter_map(|h| {
            texts.iter().copied().find(|t| {
                t.size >= 13.0
                    && t.size <= 24.0
                    && t.count() >= 3
                    && (t.x - h.x).abs() < 24.0
                    && t.y - h.y > 0.0
                    && t.y - h.y < 72.0
                    && !texts.iter().any(|n| {
                        n.order != t.order
                            && (n.x - t.x).abs() < 4.0
                            && n.size == t.size
                            && n.y - t.y > t.size * 0.9
                            && n.y - t.y < t.size * 1.9
                    })
            })
        })
        .collect();
    if lines.len() >= 3 && under.len() * 2 > lines.len() {
        signs.push(format!(
            "Most headings carry one more small line: {}. Keep only those that add a fact the section does not show; remove the others.",
            texts_of(&under)
        ));
    }
    let long_ones = texts.iter().copied().filter(|t| t.count() >= 6);
    for (_, twice) in group_by(long_ones, |t| lower(&t.text)).into_iter().filter(|g| g.1.len() > 1).take(3) {
        signs.push(format!("Said {} times: \"{}\". Say it once.", twice.len(), short(&twice[0].text)));
    }
    let matching = |test: &dyn Fn(&Words) -> bool| -> Vec<&Words> { texts.iter().copied().filter(|t| test(t)).collect() };
    let dots = matching(&|t| t.text.chars().filter(|c| matches!(c, '·' | '•')).count() >= 2);
    if !dots.is_empty() {
        signs.push(format!("Facts strung together with dots: {}. Keep the one that matters, or remove the line.", texts_of(&dots)));
    }

    // ---- Copy
    let hollow = matching(&|t| said(&HOLLOW, &t.text));
    if !hollow.is_empty() {
        signs.push(format!("Worn words: {}. Say plainly what the product does; a button names what happens.", texts_of(&hollow)));
    }
    let forced = matching(&|t| said(&CONTRAST, &t.text));
    if !forced.is_empty() {
        signs.push(format!("Forced contrast or slogans: {}. Write one plain sentence.", texts_of(&forced)));
    }
    if texts.iter().map(|t| t.text.chars().filter(|c| *c == '—').count()).sum::<usize>() >= 2 {
        signs.push("Em dashes. Use a full stop or a comma.".into());
    }
    let proof = matching(&|t| said(&PROOF, &t.text) && !asked.contains(&lower(&t.text)));
    if !proof.is_empty() {
        signs.push(format!("Proof nobody gave you: {}. Remove it.", texts_of(&proof)));
    }
    let emoji = matching(&|t| said(&EMOJI, &t.text));
    if !emoji.is_empty() && !was_asked(&["emoji"]) {
        signs.push(format!("Emoji: {}. Remove them.", texts_of(&emoji)));
    }
    let arrows = matching(&|t| said(&ARROW, &t.text));
    if !arrows.is_empty() && !was_asked(&["arrow", "mũi tên"]) {
        signs.push(format!("Arrows after words: {}. Remove the arrows.", texts_of(&arrows)));
    }

    // ---- Type
    if let Some(title) = title
        && let Some(worn) = WORN.find(&units(&title.font))
        && !asked.contains(&lower(worn.as_str()))
    {
        let worn = worn.as_str();
        signs.push(format!(
            "The headline is set in {worn}, the font everyone gets. Use another Google font that suits the subject, everywhere {worn} stands."
        ));
    }
    let accents: Vec<&Words> = headings.iter().copied().filter(|h| h.has_accent).collect();
    if !accents.is_empty() && !was_asked(&["italic", "nghiêng", "highlight"]) {
        signs.push(format!(
            "One word of a heading in another colour or in italics: {}. Give the whole heading one style.",
            texts_of(&accents)
        ));
    }
    let tiny = matching(&|t| t.size < 11.0);
    if !tiny.is_empty() {
        signs.push(format!("Text under 11 px: {}. Make it at least 12, or remove it.", texts_of(&tiny)));
    }
    let faint: Vec<String> = texts
        .iter()
        .map(|t| (t, contrast_of(t, &shapes)))
        .filter(|(t, ratio)| *ratio < if t.size >= 24.0 { 3.0 } else { 4.5 })
        .take(5)
        .map(|(t, ratio)| format!("\"{}\" {}:1", short(&t.text), fixed(ratio, 1, 1)))
        .collect();
    if !faint.is_empty() {
        signs.push(format!("Too faint to read: {}. Reach 4.5:1, or 3:1 from 24 px.", faint.join("; ")));
    }

    // ---- Shapes
    let big = texts.iter().copied().filter(|t| t.size >= 30.0 && said(&FIGURE, &t.text));
    let figures = group_by(big, |t| (t.y / 6.0).round_ties_even()).into_iter().find(|g| g.1.len() >= 3);
    if let Some((_, figures)) = figures
        && !was_asked(&["stat", "number", "số liệu", "pricing", "giá"])
    {
        signs.push(format!(
            "A row of big figures: {}. Remove it unless the user gave the numbers; then put each where it matters.",
            texts_of(&figures)
        ));
    }
    let cards: Vec<&Shape> = shapes
        .iter()
        .filter(|s| s.kind == Kind::Rect && s.width >= 180.0 && s.width <= 620.0 && s.height >= 130.0 && s.height <= 640.0)
        .collect();
    if !was_asked(&["card", "thẻ", "grid", "pricing", "giá"]) {
        let rows = group_by(cards.iter().copied(), |c| (c.y.round_ties_even(), c.width.round_ties_even(), c.height.round_ties_even()));
        let filled = |c: &&Shape| (2..=6).contains(&texts.iter().filter(|t| c.holds(t.x, t.y)).count());
        if let Some((key, row)) = rows.iter().find(|g| g.1.len() >= 3 && g.1.iter().all(filled)) {
            signs.push(format!(
                "{} equal cards in a row at y {}. Lay this content out by what differs between its parts, without boxes.",
                row.len(),
                shortest(key.0)
            ));
        }
    }
    let stripe = |s: &Shape| {
        let on_a_card = |test: &dyn Fn(&Shape) -> bool| cards.iter().any(|c| c.order != s.order && c.holds_shape(s) && test(c));
        s.width <= 8.0 && s.height >= 40.0 && on_a_card(&|c| (c.x - s.x).abs() < 2.0 || (c.right() - s.right()).abs() < 2.0)
            || s.height <= 8.0 && s.width >= 120.0 && on_a_card(&|c| (c.y - s.y).abs() < 2.0 && (c.width - s.width).abs() < 40.0)
    };
    if shapes.iter().any(|s| s.kind == Kind::Rect && is_vivid(s.fill.as_deref()) && stripe(s)) {
        signs.push("A coloured stripe along the edge of a card. Remove it.".into());
    }
    if !was_asked(&["purple", "violet", "indigo", "lavender", "tím"]) {
        let purple = shapes
            .iter()
            .filter(|s| is_purple(s.fill.as_deref()) || is_purple(s.stroke.as_deref()))
            .map(|s| s.fill.as_deref().or(s.stroke.as_deref()))
            .chain(texts.iter().filter(|t| is_purple(t.fill.as_deref())).map(|t| t.fill.as_deref()))
            .next()
            .flatten();
        if let Some(purple) = purple {
            signs.push(format!(
                "Purple or indigo ({purple}), the colour machines pick. Take one from the subject and use it wherever this one stands."
            ));
        }
    }
    let ground = shapes
        .iter()
        .find(|s| s.kind == Kind::Rect && s.width >= page_width * 0.95 && s.height >= page_height * 0.5)
        .and_then(|s| s.fill.as_deref());
    if let (Some(title), Some(ground)) = (title, ground)
        && is_cream(Some(ground))
        && is_serif(&title.font)
        && !was_asked(&["cream", "beige", "serif", "paper", "kem"])
    {
        signs.push(format!(
            "Cream paper ({ground}) with a serif headline, the other default. Change the ground or the headline's font to something from the subject."
        ));
    }
    Ok(signs)
}

// ---- Reading the page

#[derive(Clone, Copy)]
struct Place {
    scale: f64,
    x: f64,
    y: f64,
}

/// What an element hands down to the ones inside it.
#[derive(Clone, Copy)]
struct Inherited<'a> {
    place: Place,
    fill: Option<&'a str>,
    font: &'a str,
    size: f64,
}

#[derive(Default)]
struct Page {
    /// Its width and height.
    sides: [f64; 2],
    texts: Vec<Words>,
    shapes: Vec<Shape>,
    order: usize,
}

fn flatten(root: &Element, sides: [f64; 2]) -> (Vec<Words>, Vec<Shape>) {
    let mut page = Page { sides, ..Page::default() };
    page.walk(root, Inherited { place: Place { scale: 1.0, x: 0.0, y: 0.0 }, fill: None, font: "", size: 16.0 });
    (page.texts, page.shapes)
}

impl Page {
    fn walk<'a>(&mut self, at: &'a Element, from: Inherited<'a>) {
        let here = Inherited {
            place: moved(from.place, at.attribute("transform")),
            fill: at.attribute("fill").or(from.fill),
            font: at.attribute("font-family").unwrap_or(from.font),
            size: at.attribute("font-size").map_or(from.size, as_number),
        };
        let sides = self.sides;
        let of = |name: &str| part(at, name, sides).unwrap_or(0.0);
        match at.name.as_str() {
            "text" => return self.text(at, here),
            "rect" => return self.shape(at, here, Kind::Rect, [of("x"), of("y"), of("width"), of("height")], of("rx")),
            "circle" => {
                let r = of("r");
                return self.shape(at, here, Kind::Round, [of("cx") - r, of("cy") - r, r * 2.0, r * 2.0], 0.0);
            }
            "ellipse" => {
                let (rx, ry) = (of("rx"), of("ry"));
                return self.shape(at, here, Kind::Round, [of("cx") - rx, of("cy") - ry, rx * 2.0, ry * 2.0], 0.0);
            }
            // Its outline is not worked out: whatever comes after may stand on it.
            "path" | "polygon" if here.fill != Some("none") => return self.shape(at, here, Kind::Free, [0.0; 4], 0.0),
            _ => {}
        }
        for child in at.elements() {
            self.walk(child, here);
        }
    }

    fn shape(&mut self, at: &Element, here: Inherited, kind: Kind, [x, y, w, h]: [f64; 4], radius: f64) {
        let place = here.place;
        let opacity = part(at, "opacity", self.sides);
        let fill_opacity = part(at, "fill-opacity", self.sides);
        self.order += 1;
        self.shapes.push(Shape {
            kind,
            x: place.x + x * place.scale,
            y: place.y + y * place.scale,
            width: w * place.scale,
            height: h * place.scale,
            radius: radius * place.scale,
            fill: (here.fill != Some("none")).then(|| here.fill.unwrap_or("#000000").into()),
            stroke: at.attribute("stroke").map(Into::into),
            opacity: match (opacity, fill_opacity) {
                (None, None) => 1.0,
                (a, b) => least(a.unwrap_or(1.0), b.unwrap_or(1.0)),
            },
            order: self.order,
        });
    }

    fn text(&mut self, at: &Element, here: Inherited) {
        let place = here.place;
        let parts: Vec<&Element> = at.elements().filter(|e| e.name == "tspan").collect();
        let whole = at.text();
        let sides = self.sides;
        let of = |e: &Element, name: &str| part(e, name, sides);
        let (x, y) = (of(at, "x").unwrap_or(0.0), of(at, "y").unwrap_or(0.0));
        // A tspan with a place of its own is another line.
        let lines: Vec<(String, f64, f64)> = if parts.iter().any(|p| p.attribute("x").is_some() || p.attribute("dy").is_some()) {
            parts.iter().map(|p| (p.text(), of(p, "x").unwrap_or(x), of(p, "y").unwrap_or(y))).collect()
        } else {
            vec![(whole.clone(), x, y)]
        };
        let accent = parts.iter().any(|p| {
            let value = p.text();
            !value.trim().is_empty()
                && value.trim() != whole.trim()
                && (p.attribute("fill").is_some_and(|f| Some(f) != here.fill) || p.attribute("font-style") == Some("italic"))
        });
        for (line, x, y) in lines {
            let text = SPACES.replace_all(&line, " ").trim().to_string();
            if text.is_empty() {
                continue;
            }
            self.order += 1;
            self.texts.push(Words {
                text,
                x: place.x + x * place.scale,
                y: place.y + y * place.scale,
                size: here.size * place.scale,
                fill: here.fill.map(Into::into),
                font: here.font.into(),
                has_accent: accent,
                order: self.order,
            });
        }
    }
}

/// The number an attribute holds, if it is there. Percents are parts of the page, as the drawing reads them.
fn part(at: &Element, name: &str, [width, height]: [f64; 2]) -> Option<f64> {
    let value = at.attribute(name)?;
    let Some(percent) = value.strip_suffix('%') else { return Some(as_number(value)) };
    let whole = match name {
        "x" | "width" | "cx" | "rx" | "r" => width,
        "y" | "height" | "cy" | "ry" => height,
        _ => 1.0,
    };
    Some(as_number(percent) / 100.0 * whole)
}

/// `Math.Min`, which keeps a NaN.
fn least(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

fn moved(mut at: Place, transform: Option<&str>) -> Place {
    for step in STEP.captures_iter(transform.unwrap_or_default()) {
        let n: Vec<f64> = step[2].split([' ', ',']).filter(|p| !p.is_empty()).map(as_number).collect();
        let Some(&first) = n.first() else { continue };
        if &step[1] == "translate" {
            at.x += first * at.scale;
            at.y += n.get(1).copied().unwrap_or(0.0) * at.scale;
        } else {
            at.scale *= first;
        }
    }
    at
}

fn is_button(text: &Words, shapes: &[Shape]) -> bool {
    shapes.iter().any(|s| {
        s.kind == Kind::Rect
            && s.height >= 28.0
            && s.height <= 80.0
            && s.width < 400.0
            && s.holds(text.x, text.y)
            && s.radius < s.height * 0.35
    })
}

/// Infinite where the ground under the words cannot be told.
fn contrast_of(text: &Words, shapes: &[Shape]) -> f64 {
    let Some(ink) = rgb(Some(text.fill.as_deref().unwrap_or("#000000"))) else { return f64::INFINITY };
    let (x, y) = (text.x + least(4.0, text.width() / 2.0), text.y - text.size * 0.3);
    let under = shapes.iter().rfind(|s| s.order < text.order && s.fill.is_some() && s.kind != Kind::Free && s.holds(x, y));
    let Some(under) = under.filter(|u| u.kind == Kind::Rect && (u.opacity >= 1.0 || u.opacity.is_nan())) else { return f64::INFINITY };
    let Some(ground) = rgb(under.fill.as_deref()) else { return f64::INFINITY };
    if shapes.iter().any(|s| s.kind == Kind::Free && s.order > under.order && s.order < text.order) {
        return f64::INFINITY;
    }
    let (a, b) = (luminance(ink), luminance(ground));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

// ---- Colours

fn rgb(colour: Option<&str>) -> Option<[f64; 3]> {
    let colour = colour?;
    let digits = colour.strip_prefix('#').filter(|d| matches!(length(d), 3 | 6));
    let Some(digits) = digits else {
        return match colour {
            "white" => Some([1.0; 3]),
            "black" => Some([0.0; 3]),
            _ => None,
        };
    };
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let twice = if digits.len() == 3 { 2 } else { 1 };
    let full: String = digits.chars().flat_map(|c| std::iter::repeat_n(c, twice)).collect();
    let v = u32::from_str_radix(&full, 16).ok()?;
    Some([v >> 16, v >> 8 & 255, v & 255].map(|c| f64::from(c) / 255.0))
}

fn luminance([r, g, b]: [f64; 3]) -> f64 {
    fn linear(v: f64) -> f64 {
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// Hue, saturation and light.
fn hsl(colour: Option<&str>) -> Option<(f64, f64, f64)> {
    let [r, g, b] = rgb(colour)?;
    let (max, min) = (r.max(g.max(b)), r.min(g.min(b)));
    let (d, light) = (max - min, (max + min) / 2.0);
    if d < 0.001 {
        return Some((0.0, 0.0, light));
    }
    let hue = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    Some((hue * 60.0, d / (1.0 - (2.0 * light - 1.0).abs()), light))
}

fn is_purple(colour: Option<&str>) -> bool {
    hsl(colour).is_some_and(|(h, s, l)| (236.0..=300.0).contains(&h) && s > 0.35 && l > 0.2 && l < 0.9)
}
fn is_vivid(colour: Option<&str>) -> bool {
    hsl(colour).is_some_and(|(_, s, l)| s > 0.35 && l > 0.2 && l < 0.8)
}
fn is_cream(colour: Option<&str>) -> bool {
    hsl(colour).is_some_and(|(h, s, l)| (25.0..=65.0).contains(&h) && s > 0.1 && l > 0.88 && l < 0.99)
}

/// A length on the page; what cannot be read is 0.
fn as_number(text: &str) -> f64 {
    number(&text.replace("px", "")).unwrap_or(0.0)
}

#[cfg(test)]
#[path = "slop_tests.rs"]
mod tests;
