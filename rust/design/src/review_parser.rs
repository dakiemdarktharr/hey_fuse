//! Keeps what is usable in a model's review and reports what is not. Never invents content. Reports go to the log, so they never
//! quote the review.

use std::sync::LazyLock;

use fuse_contracts::{DesignFlaw, DesignReview, FlawSeverity, LayoutIdea, Palette, PaletteColor, PixelRect};
use regex::Regex;
use serde_json::{Map, Value};

use crate::PRINCIPLES;
use crate::net::{length, lower};
use crate::svg_sanitizer::{self, PREVIEW};

const MAX_JSON: usize = 200_000;
const MAX_FLAWS: usize = 5;
const MAX_PALETTES: usize = 3;
const MAX_COLORS: usize = 6;
const MAX_IDEAS: usize = 4;
const MAX_WHY: usize = 200;
const MAX_TITLE: usize = 120;
const MAX_FIX: usize = 400;
const MAX_NESTING: usize = 64;

type Object = Map<String, Value>;
type Report<'a> = dyn FnMut(String) + 'a;

/// A flaw's principle and why it matters.
type Reason = (String, String);

pub(crate) fn parse(json: &str, width: i32, height: i32, report: &mut Report) -> Result<DesignReview, String> {
    if length(json) > MAX_JSON {
        return Err("The review is too long to be real.".into());
    }
    let Value::Object(root) = read(json)? else { return Err("The review is not a JSON object.".into()) };

    let mut given = 0;
    let reasons = reasons(&root, report);
    let mut flaws =
        items(&root, "flaws", report, &mut given, |e, at, report| flaw(e, reasons.as_ref().and_then(|r| r.get(at)), width, height, report));
    flaws.sort_by_key(|f| std::cmp::Reverse(f.severity));
    let mut palettes = items(&root, "palettes", report, &mut given, |e, _, report| palette(e, report));
    let mut ideas = items(&root, "ideas", report, &mut given, |e, _, report| idea(e, report));

    cap(&mut flaws, MAX_FLAWS, "flaws", report);
    cap(&mut palettes, MAX_PALETTES, "palettes", report);
    cap(&mut ideas, MAX_IDEAS, "ideas", report);

    if flaws.is_empty() && palettes.is_empty() && ideas.is_empty() {
        return Err(if given == 0 { "The review is empty." } else { "Nothing in the review could be used." }.into());
    }
    Ok(DesignReview { ideas, palettes, flaws })
}

fn read(json: &str) -> Result<Value, String> {
    let mut text = json.trim();
    // Models sometimes wrap JSON in a Markdown code fence.
    if text.starts_with("```")
        && let (Some(start), Some(end)) = (text.find('\n'), text.rfind("```"))
        && end > start
    {
        text = &text[start..end];
    }
    let strict = strict_json(text).map_err(|why| format!("The review is not valid JSON: {why}"))?;
    serde_json::from_str(&strict).map_err(|e| format!("The review is not valid JSON: {:?} at line {}.", e.classify(), e.line()))
}

/// The same JSON as strict readers take it. Comments and trailing commas go, as the C# reader allows them. A number too large to
/// hold becomes null and half a surrogate pair becomes U+FFFD, so one bad value cannot cost the whole review.
fn strict_json(text: &str) -> Result<String, &'static str> {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut at, mut depth) = (0, 0usize);
    // Where a comma after a value waits to see whether anything follows it, and the last mark that was not space.
    let (mut comma, mut last) = (None::<usize>, ' ');
    while at < bytes.len() {
        let start = at;
        match bytes[at] {
            b' ' | b'\t' | b'\r' | b'\n' => {
                at += 1;
                out.push_str(&text[start..at]);
                continue;
            }
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                at = text[at..].find(['\n', '\r']).map_or(text.len(), |n| at + n);
                out.push(' ');
                continue;
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                at += 2 + text[at + 2..].find("*/").ok_or("a comment is not closed")? + 2;
                out.push(' ');
                continue;
            }
            _ => {}
        }
        if let Some(waiting) = comma.take()
            && matches!(bytes[at], b']' | b'}')
        {
            out.replace_range(waiting..=waiting, " ");
        }
        let mark = char::from(bytes[at]);
        match bytes[at] {
            b'"' => {
                at = string(text, at, &mut out);
            }
            b'-' | b'0'..=b'9' => {
                at += bytes[at..].iter().take_while(|b| matches!(b, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E')).count();
                let number = &text[start..at];
                out.push_str(if is_too_large(number) { "null" } else { number });
            }
            b',' => {
                if !matches!(last, '[' | '{' | ',' | ':') {
                    comma = Some(out.len());
                }
                out.push(',');
                at += 1;
            }
            _ => {
                if matches!(mark, '[' | '{') {
                    depth += 1;
                    if depth > MAX_NESTING {
                        return Err("it is nested too deeply");
                    }
                } else if matches!(mark, ']' | '}') {
                    depth = depth.saturating_sub(1);
                }
                at += text[at..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&text[start..at]);
            }
        }
        last = mark;
    }
    Ok(out)
}

/// Copies the string that starts at `at` and returns where it ends. What is wrong in it is left for the reader to find.
fn string(text: &str, at: usize, out: &mut String) -> usize {
    let bytes = text.as_bytes();
    let unit = |from: usize| {
        let hex = bytes.get(from..from + 6)?.strip_prefix(b"\\u")?;
        hex.iter().try_fold(0u32, |all, b| Some(all * 16 + char::from(*b).to_digit(16)?))
    };
    let (mut end, mut copied) = (at + 1, at);
    while end < bytes.len() && bytes[end] != b'"' {
        if bytes[end] != b'\\' {
            end += 1;
            continue;
        }
        let paired = match unit(end) {
            Some(0xD800..=0xDBFF) if matches!(unit(end + 6), Some(0xDC00..=0xDFFF)) => {
                end += 12;
                continue;
            }
            Some(0xD800..=0xDFFF) => false,
            _ => true,
        };
        if paired {
            end += 2;
        } else {
            out.push_str(&text[copied..end]);
            out.push_str("\\uFFFD");
            end += 6;
            copied = end;
        }
    }
    let end = (end + 1).min(bytes.len());
    // A backslash at the very end can step past it, into the middle of nothing.
    out.push_str(text.get(copied..end).unwrap_or_default());
    end
}

fn is_too_large(number: &str) -> bool {
    // Only what the JSON grammar takes is replaced; anything else stays for the reader to refuse.
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?\z").expect("a fixed pattern"));
    NUMBER.is_match(number) && number.parse::<f64>().is_ok_and(f64::is_infinite)
}

fn items<T>(
    root: &Object,
    name: &str,
    report: &mut Report,
    given: &mut usize,
    mut read: impl FnMut(&Object, usize, &mut Report) -> Option<T>,
) -> Vec<T> {
    let mut kept = Vec::new();
    match root.get(name) {
        None => {}
        Some(Value::Array(array)) => {
            for (at, item) in array.iter().enumerate() {
                *given += 1;
                match item {
                    Value::Object(item) => kept.extend(read(item, at, report)),
                    _ => report(format!("An entry of \"{name}\" is not an object.")),
                }
            }
        }
        Some(_) => {
            *given += 1;
            report(format!("\"{name}\" is not a list."));
        }
    }
    kept
}

fn cap<T>(items: &mut Vec<T>, max: usize, name: &str, report: &mut Report) {
    if items.len() > max {
        report(format!("Kept {max} of {} {name}.", items.len()));
        items.truncate(max);
    }
}

/// The principle and reason of each flaw, in the order the flaws were written. None when there are none, or when their number
/// differs from the flaws', because a reason next to the wrong flaw would teach something false.
fn reasons(root: &Object, report: &mut Report) -> Option<Vec<Reason>> {
    let array = root.get("reasons")?.as_array().filter(|a| !a.is_empty())?;
    let flaws = root.get("flaws").and_then(Value::as_array).map_or(0, Vec::len);
    if array.len() != flaws {
        report(format!("Dropped the reasons: {} for {flaws} flaws.", array.len()));
        return None;
    }
    Some(
        array
            .iter()
            .map(|e| match e {
                Value::Object(e) => (principle(e, report), why(e, report)),
                _ => Reason::default(),
            })
            .collect(),
    )
}

fn principle(json: &Object, report: &mut Report) -> String {
    let mut said = lower(text(json, "principle"));
    if said == "color" {
        said = "colour".into();
    }
    if said.is_empty() || PRINCIPLES.contains(&said.as_str()) {
        return said;
    }
    report(format!("Unknown principle of {} characters.", length(&said)));
    String::new()
}

fn why(json: &Object, report: &mut Report) -> String {
    let why = text(json, "why").split_whitespace().collect::<Vec<_>>().join(" ");
    if length(&why) <= MAX_WHY {
        return why;
    }
    report(format!("Dropped a reason of {} characters.", length(&why)));
    String::new()
}

fn flaw(json: &Object, reason: Option<&Reason>, width: i32, height: i32, report: &mut Report) -> Option<DesignFlaw> {
    let title = text(json, "title");
    let fix = text(json, "fix");
    if title.is_empty() || fix.is_empty() {
        report("Dropped a flaw without a title or a fix.".into());
        return None;
    }
    // Title and fix go back to Claude when the user presses Fix. A real one is a short sentence; a page of text is not a flaw.
    if length(title) > MAX_TITLE || length(fix) > MAX_FIX {
        report(format!("Dropped a flaw with a title of {} and a fix of {} characters.", length(title), length(fix)));
        return None;
    }
    let Some(bounds) = bounds(json, width, height) else {
        report(format!("Dropped a flaw: its bounds are missing or outside the {width}x{height} image."));
        return None;
    };
    let severity = match lower(text(json, "severity")).as_str() {
        "critical" => FlawSeverity::Critical,
        "major" => FlawSeverity::Major,
        "minor" => FlawSeverity::Minor,
        _ => {
            report("A flaw has no usable severity; shown as minor.".into());
            FlawSeverity::Minor
        }
    };
    let (principle, why) = reason.cloned().unwrap_or_default();
    Some(DesignFlaw { title: title.into(), fix: fix.into(), severity, bounds, why, principle, arrangement_ids: vec![] })
}

/// [x,y,w,h] cut to the image. None when it has no size or does not touch the image.
fn bounds(json: &Object, width: i32, height: i32) -> Option<PixelRect> {
    let array = json.get("bounds")?.as_array()?;
    let &[x, y, w, h] = array.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()?.as_slice() else { return None };
    if ![x, y, w, h].iter().all(|n| n.is_finite()) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let cut = |v: f64, most: i32| v.clamp(0.0, f64::from(most.max(0))).round_ties_even() as i32;
    let (left, top, right, bottom) = (cut(x, width), cut(y, height), cut(x + w, width), cut(y + h, height));
    (right > left && bottom > top).then(|| PixelRect::new(left, top, right - left, bottom - top))
}

fn palette(json: &Object, report: &mut Report) -> Option<Palette> {
    let name = text(json, "name");
    let mut colors = Vec::new();
    for color in json.get("colors").and_then(Value::as_array).into_iter().flatten() {
        match color.as_object().and_then(|c| Some((hex(text(c, "hex"))?, text(c, "role")))) {
            Some((hex, role)) => colors.push(PaletteColor { hex, role: role.into() }),
            None => report("Dropped a color without a valid HEX from a palette.".into()),
        }
    }
    if colors.len() < 2 {
        report("Dropped a palette: fewer than two usable colors.".into());
        return None;
    }
    cap(&mut colors, MAX_COLORS, "colors", report);
    Some(Palette { name: name.into(), colors, why: text(json, "why").into() })
}

/// #RGB or #RRGGBB, with or without the #, as #RRGGBB. None for anything else.
fn hex(value: &str) -> Option<String> {
    let digits = value.strip_prefix('#').unwrap_or(value);
    if !matches!(digits.len(), 3 | 6) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let twice = if digits.len() == 3 { 2 } else { 1 };
    let full: String = digits.chars().flat_map(|c| std::iter::repeat_n(c.to_ascii_uppercase(), twice)).collect();
    Some(format!("#{full}"))
}

fn idea(json: &Object, report: &mut Report) -> Option<LayoutIdea> {
    let title = text(json, "title");
    if title.is_empty() {
        report("Dropped a layout idea without a title.".into());
        return None;
    }
    match svg_sanitizer::clean(text(json, "previewSvg"), report, PREVIEW) {
        Ok(preview_svg) => Some(LayoutIdea { title: title.into(), why: text(json, "why").into(), preview_svg }),
        Err(why) => {
            report(format!("Dropped a layout idea: {why}"));
            None
        }
    }
}

fn text<'a>(json: &'a Object, name: &str) -> &'a str {
    json.get(name).and_then(Value::as_str).map_or("", str::trim)
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
