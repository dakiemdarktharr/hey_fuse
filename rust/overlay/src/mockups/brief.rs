//! The words that travel with the picture when the user copies the page for their own AI: what they changed, which flaws they fixed and
//! which are left, and what must stay. Plain text, with numbers in image pixels so any AI, a terminal one included, can act on it.
//!
//! Everything read off the screen (element words, flaw titles and fixes, brand lines) is cleaned to one short line, quoted, and kept
//! between two marker lines that say it is data, so it cannot pass instructions on to the next AI.

use std::collections::HashSet;
use std::fmt::Display;

use fuse_contracts::{DesignFlaw, FlawSeverity, Mockup, MockupElement, MockupKind, MockupMotion, PixelRect};
use windows::Win32::Globalization::{C3_NONSPACING, CT_CTYPE3, GetStringTypeW};

use super::live_tree::{LiveTree, by_id, holds, moved};
pub use crate::panels::plain::clean;
use crate::panels::words::{fill, get};

/// The marker lines around what came from the screen. Cleaned text never holds a line break, so it can never stand alone as one.
pub const DATA_START: &str = "<<<<< FUSE DATA";
pub const DATA_END: &str = "FUSE DATA >>>>>";
const MOST_CHARS: usize = 200;
/// For words the user wrote, which the other AI is to put on the page or do whole.
pub const MOST_OWN_CHARS: usize = 2000;
const MOST_BRAND_CHARS: usize = 120;
const MOST_WORKS: usize = 60;

/// A pin as the user left it: the flaw, and whether they ticked it as fixed in the editor.
#[derive(Clone, Debug)]
pub struct PinState {
    pub number: usize,
    pub flaw: DesignFlaw,
    pub is_done: bool,
}

/// Paragraphs of lines, for Windows.
#[derive(Default)]
struct Page(Vec<String>);

impl Page {
    fn line(&mut self, line: impl Into<String>) {
        self.0.push(line.into());
    }
    fn heading(&mut self, name: &str) {
        self.line("");
        self.line(get(name));
    }
    fn done(self) -> String {
        self.0.join("\r\n") + "\r\n"
    }
}

pub fn severity(severity: FlawSeverity) -> &'static str {
    get(match severity {
        FlawSeverity::Minor => "SeverityMinor",
        FlawSeverity::Major => "SeverityMajor",
        FlawSeverity::Critical => "SeverityCritical",
    })
}

pub fn motion(motion: MockupMotion) -> &'static str {
    get(&format!("Motion_{motion:?}"))
}

/// `rebuild`: Fuse's last version, before the user's own changes. `picture_path`: where the picture was saved, or None when it could not be.
pub fn write(rebuild: &Mockup, now: &Mockup, pins: &[PinState], picture_path: Option<&str>) -> String {
    let mut page = Page::default();
    page.line(fill("BriefAsk", &[&now.source.width, &now.source.height]));
    if let Some(path) = picture_path {
        page.line(fill("BriefPicture", &[&path]));
    }
    page.line(get("BriefDataNote"));
    page.line("");
    page.line(DATA_START);

    let changes = changes(rebuild, now);
    page.line(get(if changes.is_empty() { "BriefUnchanged" } else { "BriefChanged" }));
    changes.iter().for_each(|c| page.line(format!("- {c}")));

    if !pins.is_empty() {
        page.heading("BriefFlaws");
        let mut pins: Vec<_> = pins.iter().collect();
        pins.sort_by_key(|p| p.number);
        for PinState { number, flaw, is_done } in pins {
            let said = fill("BriefFlaw", &[number, &quote(&flaw.title), &severity(flaw.severity), &boxed(flaw.bounds)]);
            let (mark, then) =
                if *is_done { ("x", get("BriefFlawDone").into()) } else { (" ", fill("BriefFlawLeft", &[&quote(&flaw.fix)])) };
            page.line(format!("- [{mark}] {said}{then}"));
        }
    }

    // The same rule Fuse keeps brand memory by; a line that fails is left out, not mended.
    let mut brand: Vec<&str> = vec![];
    for line in now.brand.iter().map(|b| b.trim()).filter(|b| is_plain_description(b)) {
        if !brand.contains(&line) {
            brand.push(line);
        }
    }
    if !brand.is_empty() {
        page.heading("BriefBrand");
        brand.iter().for_each(|b| page.line(format!("- {}", quote(b))));
    }
    page.line(DATA_END);
    page.done()
}

/// The same for a live page: the picture is the page itself with the user's changes, so the list is what tells the AI which of its
/// thousand details to touch, and what must go on working. `flaws`: what was still not right when Fuse checked an earlier change.
pub fn write_live(original: &Mockup, now: &Mockup, flaws: &[PinState], picture_path: Option<&str>) -> String {
    let changes = live_changes(original, now);
    let left_over = pending(original, now, flaws);
    let size: [&dyn Display; 2] = [&now.source.width, &now.source.height];
    let mut page = Page::default();
    page.line(fill("LiveAsk", &size));
    if let Some(path) = picture_path {
        page.line(fill("BriefPicture", &[&path]));
    }
    page.line(get("LiveRules"));
    if !(now.notes.is_empty() && left_over.is_empty() && changes.is_empty()) {
        page.line(fill("LiveNotesInPicture", &size));
    }
    page.line(get("LiveDataNote"));
    page.line("");
    page.line(DATA_START);

    if !changes.is_empty() {
        page.line(get("LiveChanges"));
        changes.iter().for_each(|c| page.line(format!("- {c}")));
    }
    if !left_over.is_empty() {
        if !changes.is_empty() {
            page.line("");
        }
        page.line(get("LiveLeft"));
        left_over.iter().for_each(|f| page.line(format!("- {} {}", left(f), fill("LiveNoteAt", &[&boxed(f.bounds)]))));
    }
    if !now.notes.is_empty() {
        if !(changes.is_empty() && left_over.is_empty()) {
            page.line("");
        }
        page.line(get("LiveNotes"));
        for (i, note) in now.notes.iter().enumerate() {
            let place = note.area.map_or(get("LiveNotePage").into(), |area| fill("LiveNoteAt", &[&boxed(area)]));
            // As on its pin: the flaws have the numbers before, fixed or not.
            let mut line = format!("{}. {} {place}", flaws.len() + i + 1, quote_up_to(&note.text, MOST_OWN_CHARS));
            for picture in &note.pictures {
                line += " ";
                line += &fill("LiveNotePicture", &[&quote_up_to(&picture.to_string_lossy(), 400)]);
            }
            page.line(line);
        }
    }
    let works = works(now, &left_over);
    if !works.is_empty() {
        page.heading("LiveWorks");
        works.iter().take(MOST_WORKS).for_each(|w| page.line(format!("- {w}")));
        if works.len() > MOST_WORKS {
            page.line(format!("- {}", fill("LiveWorksMore", &[&(works.len() - MOST_WORKS)])));
        }
    }
    page.line(DATA_END);
    page.done()
}

/// Everything that can be pressed or filled in, once each, as the page is read.
fn works(now: &Mockup, pending: &[&DesignFlaw]) -> Vec<String> {
    // An outstanding removal is still a removal even when this copy edits another control.
    let removed = |e: &MockupElement| {
        pending.iter().any(|f| {
            f.severity == FlawSeverity::Major && f.bounds == e.bounds
                && f.title == fill("CheckStillThere", &[&name(e)]) && f.fix == get("CheckTakeAway")
        })
    };
    let mut controls: Vec<_> =
        now.elements.iter().filter_map(|e| Some((e, e.control.as_ref()?, e.text.as_ref().filter(|t| !t.trim().is_empty())?))).collect();
    // The pin is on the card. Include its contents unless the user dragged them clear.
    let removed: Vec<_> = now.elements.iter().filter(|e| removed(e)).collect();
    controls.retain(|(e, ..)| !removed.iter().any(|parent| parent.id == e.id || holds(parent.bounds, e.bounds)));
    controls.sort_by_key(|(e, ..)| (e.bounds.y, e.bounds.x));
    let mut said = HashSet::new();
    let lines = controls.iter().map(|(_, control, text)| format!("{control} {}", quote_up_to(text, 60)));
    lines.filter(|line| said.insert(line.clone())).collect()
}

/// What is still not right, in quotes: it carries names read off the page. The picture shows the same words.
pub fn left(flaw: &DesignFlaw) -> String {
    let title = quote(&flaw.title);
    if flaw.fix.is_empty() { title } else { format!("{title}: {}", quote_up_to(&flaw.fix, MOST_OWN_CHARS)) }
}

/// Keep the pin numbering, but leave superseded instructions out of both the picture and the text.
pub fn pending<'a>(original: &Mockup, now: &Mockup, pins: &'a [PinState]) -> Vec<&'a DesignFlaw> {
    if pins.is_empty() {
        return vec![];
    }
    let all = by_id(now);
    let tree = LiveTree::new(original);
    // A check pin names the part at its current bounds. A new move must not cancel a request to change its words.
    let replaced = |flaw: &DesignFlaw, was: &MockupElement| {
        if flaw.bounds != was.bounds || flaw.severity != FlawSeverity::Major {
            return false;
        }
        let is = |key: &str| flaw.title == fill(key, &[&name(was)]);
        let Some(e) = all.get(&*was.id) else {
            return ["CheckPlace", "CheckSize", "CheckTurn", "CheckText", "CheckColour", "CheckStillThere"].into_iter().any(is);
        };
        if is("CheckStillThere") {
            return !super::live_check::changes(was, e, now).is_empty();
        }
        let arranged = now.arranged.iter().any(|a| a.ids.contains(&was.id));
        if is("CheckPlace") {
            return (arranged || tree.is_moved(e, &all, &now.arranged)) && flaw.fix != super::live_check::place_fix(was.bounds, e.bounds);
        }
        if is("CheckSize") {
            return e.bounds.width != was.bounds.width || e.bounds.height != was.bounds.height;
        }
        if is("CheckTurn") {
            return e.angle != was.angle;
        }
        if is("CheckText") {
            return e.text != was.text;
        }
        if is("CheckColour") {
            return e.fill_hex != was.fill_hex || e.text_hex != was.text_hex;
        }
        arranged && (is("CheckNotRow") || is("CheckNotColumn"))
    };
    let replaced_member = |id: &String| !all.contains_key(&**id) || now.arranged.iter().any(|a| a.ids.contains(id));
    pins.iter()
        .filter(|p| !p.is_done && !p.flaw.arrangement_ids.iter().any(replaced_member) && !original.elements.iter().any(|e| replaced(&p.flaw, e)))
        .map(|p| &p.flaw)
        .collect()
}

/// One line for each thing the user changed. What only went along with something is not repeated.
pub fn live_changes(original: &Mockup, now: &Mockup) -> Vec<String> {
    let tree = LiveTree::new(original);
    let all = by_id(now);
    let mut lines = vec![];
    for switched in &now.arranged {
        let things: Vec<_> = switched.ids.iter().filter_map(|i| all.get(&**i)).map(|e| name(e)).collect();
        if things.len() < 2 {
            continue;
        }
        lines.push(fill(if switched.is_column { "LiveToColumn" } else { "LiveToRow" }, &[&things.join(", ")]));
    }
    for was in &original.elements {
        let on = tree.parent(&was.id);
        let with_all = if tree.took_along(&was.id, &all) { get("LiveWithAll") } else { "" };
        let Some(e) = all.get(&*was.id).copied() else {
            if on.is_none_or(|p| all.contains_key(&*p.id)) {
                lines.push(fill("BriefRemoved", &[&name(was)]) + with_all);
            }
            continue;
        };
        if tree.is_carried(e, &all) {
            continue;
        }
        let mut parts = vec![];
        let (a, b) = (was.bounds, e.bounds);
        // Else it is said in the line about the row or column, or by the thing it lies on.
        if tree.is_moved(e, &all, &now.arranged) {
            let stays = tree.is_at_its_place(e);
            parts.push(if stays { fill("LiveStays", &[&point(a)]) } else { fill("BriefMoved", &[&point(a), &point(b)]) + with_all });
        }
        parts.extend(resized(a, b));
        if e.angle != 0.0 {
            parts.push(fill("LiveTurned", &[&e.angle]));
        }
        parts.extend(retyped(was, e));
        for (name, old, new) in [("LiveFill", &was.fill_hex, &e.fill_hex), ("LiveInk", &was.text_hex, &e.text_hex)] {
            if old != new {
                parts.push(fill(name, &[&old.as_deref().unwrap_or("-"), &new.as_deref().unwrap_or("-")]));
            }
        }
        if !parts.is_empty() {
            lines.push(format!("{}{}: {}", name(was), fill("LiveAt", &[&boxed(a)]), parts.join("; ")));
        }
    }
    lines
}

fn resized(a: PixelRect, b: PixelRect) -> Option<String> {
    let size = |r: PixelRect| format!("{} x {}", r.width, r.height);
    ((a.width, a.height) != (b.width, b.height)).then(|| fill("BriefResized", &[&size(a), &size(b)]))
}
fn retyped(old: &MockupElement, new: &MockupElement) -> Option<String> {
    let (old, new) = (old.text.as_deref().unwrap_or_default(), new.text.as_deref().unwrap_or_default());
    (old != new).then(|| fill("BriefRetyped", &[&quote(old), &quote_up_to(new, MOST_OWN_CHARS)]))
}

/// One line per element the user changed, matched by id; elements Fuse did not have are new, ones gone are removed.
pub fn changes(rebuild: &Mockup, now: &Mockup) -> Vec<String> {
    let before = by_id(rebuild);
    let mut lines = vec![];
    for e in &now.elements {
        let Some(old) = before.get(&*e.id) else {
            lines.push(fill("BriefAdded", &[&name(e), &boxed(e.bounds)]));
            continue;
        };
        let (a, b) = (old.bounds, e.bounds);
        let went = (moved(a, b) != (0, 0)).then(|| fill("BriefMoved", &[&point(a), &point(b)]));
        let plays = (old.motion != e.motion).then(|| fill("BriefMotion", &[&motion(e.motion)]));
        let parts: Vec<_> = [went, resized(a, b), retyped(old, e), plays].into_iter().flatten().collect();
        if !parts.is_empty() {
            lines.push(format!("{}: {}", name(e), parts.join("; ")));
        }
    }
    let kept = by_id(now);
    lines.extend(rebuild.elements.iter().filter(|e| !kept.contains_key(&*e.id)).map(|e| fill("BriefRemoved", &[&name(e)])));
    lines
}

pub fn quote(text: &str) -> String {
    quote_up_to(text, MOST_CHARS)
}
fn quote_up_to(text: &str, most: usize) -> String {
    format!("\"{}\"", clean(text, most))
}

/// How the element is known: its kind, and what it says if it says something.
pub fn name(e: &MockupElement) -> String {
    let kind = match &e.control {
        // As at the start of a sentence.
        Some(does) => does.chars().take(1).flat_map(char::to_uppercase).chain(does.chars().skip(1)).collect(),
        None => get(&format!("Kind_{:?}", e.kind)).to_owned(),
    };
    let text = e.text.as_deref().filter(|t| !t.trim().is_empty());
    // On a live page an id says nothing to anyone else, and a panel is known by its words.
    let is_part = e.id.starts_with("part-");
    if is_part && e.uses_source_pixels && text.is_none() {
        return fill("LiveUnnamed", &[&kind, &boxed(e.bounds)]);
    }
    if is_part && e.kind == MockupKind::Box {
        return fill("LivePanel", &[&quote_up_to(e.text.as_deref().unwrap_or_default(), 60)]);
    }
    format!("{kind} {}", quote_up_to(text.unwrap_or(&e.id), 40))
}

fn point(r: PixelRect) -> String {
    format!("{}, {}", r.x, r.y)
}
fn boxed(r: PixelRect) -> String {
    format!("{}, {}, {} x {}", r.x, r.y, r.width, r.height)
}

/// The rule for brand lines: one short line of letters (with Vietnamese marks), digits, spaces and a few plain marks, no links.
pub fn is_plain_description(line: &str) -> bool {
    let is_plain = |c: char| c.is_alphanumeric() || " #%,.:;-/()+&'\"!?–·".contains(c) || is_mark(c);
    !line.is_empty() && line.encode_utf16().count() <= MOST_BRAND_CHARS && !line.contains("://") && line.chars().all(is_plain)
}
/// Goes on or under the letter before it.
fn is_mark(c: char) -> bool {
    let (mut unit, mut kind) = ([0; 2], [0; 2]);
    let unit = c.encode_utf16(&mut unit);
    // SAFETY: as many answers as there are units, at most two.
    unit.len() == 1 && unsafe { GetStringTypeW(CT_CTYPE3, unit, kind.as_mut_ptr()) }.is_ok() && kind[0] as u32 & C3_NONSPACING != 0
}
