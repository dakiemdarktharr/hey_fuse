//! Looks at a page again after another AI changed it: which of the user's changes are there, which are not, and whether everything that
//! could be pressed or filled in still exists. What Windows tells is compared, so a page that says nothing about itself cannot be checked.

use std::collections::{HashMap, HashSet};
use std::fmt::Display;

use fuse_contracts::{DesignFlaw, FlawSeverity, Mockup, MockupElement, MockupKind, PixelRect};

use super::art::parse;
use super::brief::{clean, name};
use super::live_tree::{ById, LiveTree, by_id, holds, moved, smallest};
use crate::drawing::pixels::distance;
use crate::panels::words::{fill, get};

const MOST_FLAWS: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    /// How many of the changes are there, of how many.
    pub landed: usize,
    pub wanted: usize,
    /// What is not, each with where it is now and what to do; also what got lost, and the notes only the user can judge.
    pub left: Vec<DesignFlaw>,
}

/// The things of the new page not yet known to be one of the old.
struct Free<'a>(HashMap<String, Vec<&'a MockupElement>>);

impl<'a> Free<'a> {
    fn find(&self, e: &MockupElement, near: PixelRect) -> Option<&'a MockupElement> {
        let same = self.0.get(&key(e)?)?;
        same.iter().copied().min_by_key(|s| (s.bounds.x - near.x).abs() + (s.bounds.y - near.y).abs())
    }
    fn take(&mut self, e: &MockupElement) -> Option<&'a MockupElement> {
        let found = self.find(e, e.bounds)?;
        self.0.get_mut(&key(e)?)?.retain(|s| s.id != found.id);
        Some(found)
    }
}

struct Report {
    page: PixelRect,
    checked: Checked,
}

impl Report {
    fn flaw(&self, title: String, fix: String, severity: FlawSeverity, at: PixelRect) -> DesignFlaw {
        // What is off the page is shown in its corner.
        let bounds = at.intersect(self.page).unwrap_or(PixelRect::new(0, 0, 40, 40));
        DesignFlaw { title, fix, severity, bounds, ..Default::default() }
    }
    fn add(&mut self, title: String, fix: String, severity: FlawSeverity, at: PixelRect) {
        let flaw = self.flaw(title, fix, severity, at);
        self.checked.left.push(flaw);
    }
    fn say(&mut self, is_there: bool, title: String, fix: String, severity: FlawSeverity, at: PixelRect) {
        self.checked.wanted += 1;
        if is_there {
            self.checked.landed += 1;
        } else {
            self.add(title, fix, severity, at);
        }
    }
}

/// `before`: the page as the user found it. `wanted`: the same page as they changed it. `now`: the page taken apart again. None when
/// this is another page.
pub fn compare(before: &Mockup, wanted: &Mockup, now: &Mockup) -> Option<Checked> {
    let tree = LiveTree::new(before);
    let all = by_id(wanted);
    let mut free = Free(HashMap::new());
    for e in &now.elements {
        if let Some(key) = key(e) {
            free.0.entry(key).or_default().push(e);
        }
    }

    // Unchanged things first: they tell whether this is the page, and how far it is scrolled.
    let named: Vec<_> = before.elements.iter().filter(|e| key(e).is_some()).collect();
    let seen: ById = named.iter().filter_map(|e| Some((&*e.id, free.take(e)?))).collect();
    if named.is_empty() || (seen.len() as f64) < (named.len() as f64 * 0.4).max(1.0) {
        return None;
    }
    let still = named.iter().filter(|e| all.get(&*e.id).is_some_and(|w| w.bounds == e.bounds));
    let gone: Vec<_> = still.filter_map(|e| Some(moved(e.bounds, seen.get(&*e.id)?.bounds))).collect();
    let scrolled = (middle(gone.iter().map(|g| g.0)), middle(gone.iter().map(|g| g.1)));

    let mut report =
        Report { page: PixelRect::new(0, 0, now.source.width, now.source.height), checked: Checked { landed: 0, wanted: 0, left: vec![] } };
    check_arranged(&mut report, wanted, &seen);
    let arranged: HashSet<&str> = wanted.arranged.iter().flat_map(|a| a.ids.iter().map(|i| &**i)).collect();
    let page = Pages { before, now, tree: &tree, all: &all, seen: &seen, free: &free, arranged: &arranged, scrolled };
    for was in &before.elements {
        page.check(&mut report, was);
    }

    // Nothing that worked may be lost. What has scrolled out of the window cannot be told.
    for was in &before.elements {
        let is_kept = all.get(&*was.id).is_some_and(|kept| kept.text == was.text);
        if let Some(control) = was.control.as_ref().filter(|_| is_kept && key(was).is_some() && !seen.contains_key(&*was.id))
            && let Some(spot) = shift(was.bounds, scrolled).intersect(report.page)
        {
            let lost = report.flaw(fill("CheckLost", &[&name(was)]), fill("CheckLostFix", &[control]), FlawSeverity::Critical, spot);
            report.checked.left.insert(0, lost);
        }
    }
    // The user's words cannot be measured, so they judge them.
    for note in &wanted.notes {
        let at = note.area.map_or(PixelRect::new(0, 0, 40, 40), |area| shift(area, scrolled));
        report.add(clean(&note.text, 80), get("CheckNote").into(), FlawSeverity::Minor, at);
    }
    report.checked.left.truncate(MOST_FLAWS);
    Some(report.checked)
}

fn check_arranged(report: &mut Report, wanted: &Mockup, seen: &ById) {
    for switched in &wanted.arranged {
        let things: Vec<_> = switched.ids.iter().filter_map(|i| seen.get(&**i).copied()).collect();
        let [head, rest @ ..] = &things[..] else { continue };
        if rest.is_empty() {
            continue;
        }
        let first = head.bounds;
        // A few pixels over each other do not make a column.
        let is_under = |t: &&MockupElement| {
            let shared = t.bounds.right().min(first.right()) - t.bounds.x.max(first.x);
            shared as f64 > t.bounds.width.min(first.width) as f64 * 0.3
        };
        let is_column = rest.iter().all(is_under);
        let (wrong, right) = if switched.is_column { ("CheckNotColumn", "CheckMakeColumn") } else { ("CheckNotRow", "CheckMakeRow") };
        let names = things.iter().map(|t| name(t)).collect::<Vec<_>>().join(", ");
        report.say(is_column == switched.is_column, fill(wrong, &[&name(head)]), fill(right, &[&names]), FlawSeverity::Major, first);
    }
}

/// The page as it was, as it should be and as it is.
struct Pages<'a> {
    before: &'a Mockup,
    now: &'a Mockup,
    tree: &'a LiveTree,
    all: &'a ById<'a>,
    /// What each thing of the old page is on the new one.
    seen: &'a ById<'a>,
    free: &'a Free<'a>,
    arranged: &'a HashSet<&'a str>,
    scrolled: (i32, i32),
}

impl Pages<'_> {
    fn check(&self, report: &mut Report, was: &MockupElement) {
        use FlawSeverity::{Major, Minor};
        let there = self.seen.get(&*was.id).copied();
        let on = self.tree.parent(&was.id);
        let Some(want) = self.all.get(&*was.id).copied() else {
            // Taking a panel away takes what is on it; one line for the panel says it.
            if key(was).is_some() && on.is_none_or(|p| self.all.contains_key(&*p.id)) {
                let at = there.map_or(was.bounds, |t| t.bounds);
                report.say(there.is_none(), fill("CheckStillThere", &[&name(was)]), get("CheckTakeAway").into(), Major, at);
            }
            return;
        };
        if self.tree.is_carried(want, self.all) || key(was).is_none() {
            return;
        }
        let is_retyped = want.text != was.text;
        let found = if is_retyped { self.free.find(want, want.bounds) } else { there };
        let found = found.or_else(|| self.panel_of(was));
        let place = shift(want.bounds, self.scrolled);
        if is_retyped {
            let fix = fill("CheckTextNow", &[&clean(want.text.as_deref().unwrap_or_default(), 80)]);
            report.say(found.is_some(), fill("CheckText", &[&name(was)]), fix, Major, there.map_or(place, |t| t.bounds));
        }
        let Some(it) = found else {
            // Something the user did not take away and that is not there is said later, if it did something.
            if !is_retyped && was.control.is_none() {
                report.say(false, fill("CheckGone", &[&name(was)]), get("CheckBring").into(), Minor, place);
            }
            return;
        };
        let near = (self.before.source.width / 40).max(12);
        let (a, b) = (was.bounds, want.bounds);
        if want.angle != 0.0 {
            // Windows gives the box around a turned thing.
            let (w, h) = around(want);
            let is_near = |has: i32, wants: f64| (has as f64 - wants).abs() <= (near as f64).max(wants * 0.12);
            let is_turned = is_near(it.bounds.width, w) && is_near(it.bounds.height, h);
            report.say(is_turned, fill("CheckTurn", &[&name(it)]), fill("CheckTurnTo", &[&want.angle]), Major, it.bounds);
        } else if (a.width, a.height) != (b.width, b.height) {
            let is_sized = is_close(it.bounds.width, b.width) && is_close(it.bounds.height, b.height);
            report.say(is_sized, fill("CheckSize", &[&name(it)]), fill("CheckSizeTo", &[&b.width, &b.height]), Major, it.bounds);
        }
        let went = moved(a, b);
        // Not only along with what it lies on.
        let is_shifted = on.is_none_or(|p| self.all.get(&*p.id).is_none_or(|panel| moved(p.bounds, panel.bounds) != went));
        let is_arranged = self.arranged.contains(&*was.id) || self.tree.around(&was.id).any(|p| self.arranged.contains(&*p.id));
        if went != (0, 0) && is_shifted && want.angle == 0.0 && !is_arranged {
            let off = moved(it.bounds, place);
            let is_placed = off.0.abs() <= near && off.1.abs() <= near;
            report.say(is_placed, fill("CheckPlace", &[&name(it)]), fill("CheckPlaceTo", &[&toward(off)]), Major, it.bounds);
        }
        self.check_paint(report, was, want, it);
    }

    /// A panel is known by its words; when those changed, by what still lies on it.
    fn panel_of(&self, was: &MockupElement) -> Option<&MockupElement> {
        if was.kind != MockupKind::Box {
            return None;
        }
        let children: Vec<_> = self.before.elements.iter().filter(|c| self.tree.parent(&c.id).is_some_and(|p| p.id == was.id)).collect();
        let has_child = |e: &&MockupElement| children.iter().any(|c| self.seen.get(&*c.id).is_some_and(|c| holds(e.bounds, c.bounds)));
        smallest(self.now.elements.iter().filter(|e| e.kind == MockupKind::Box).filter(has_child))
    }

    fn check_paint(&self, report: &mut Report, was: &MockupElement, want: &MockupElement, it: &MockupElement) {
        let pairs = [(&was.fill_hex, &want.fill_hex, &it.fill_hex), (&was.text_hex, &want.text_hex, &it.text_hex)];
        let is_painted = |now: &Option<String>, wants: &str| {
            parse(now.as_deref()).zip(parse(Some(wants))).is_some_and(|(now, wants)| distance(now, wants) <= 24)
        };
        let is_wrong = |(was, want, now): &(&Option<String>, &Option<String>, &Option<String>)| {
            was != want && want.as_ref().is_some_and(|want| !is_painted(now, want))
        };
        let wrong: Vec<&str> = pairs.iter().filter(|p| is_wrong(p)).filter_map(|p| p.1.as_deref()).collect();
        let (title, fix) = (fill("CheckColour", &[&name(it)]), fill("CheckColourTo", &[&wrong.join(", ")]));
        let is_repainted = |now: &ById, p: &MockupElement| now.get(&*p.id).is_some_and(|panel| panel.fill_hex != p.fill_hex);
        // Words that Fuse made readable on a panel's new colour belong to the change of the panel.
        let is_along =
            was.text_hex != want.text_hex && was.fill_hex == want.fill_hex && self.tree.around(&was.id).any(|p| is_repainted(self.all, p));
        if is_along {
            // Not a change the user made, but words nobody can read must still be said.
            let is_ground_new =
                |p: &MockupElement| self.seen.get(&*p.id).is_some_and(|on| on.fill_hex.is_some()) && is_repainted(self.seen, p);
            if it.text_hex.is_some() && !wrong.is_empty() && self.tree.around(&was.id).any(is_ground_new) {
                report.add(title, fix, FlawSeverity::Major, it.bounds);
            }
        } else if was.fill_hex != want.fill_hex || was.text_hex != want.text_hex {
            report.say(wrong.is_empty(), title, fix, FlawSeverity::Major, it.bounds);
        }
    }
}

/// The same thing on two looks at a page: what it does, or that it is a panel or a picture, and what it says.
fn key(e: &MockupElement) -> Option<String> {
    let words = e.text.as_deref()?.to_lowercase();
    let words: Vec<_> = words.split_whitespace().collect();
    let kind = match e.kind {
        MockupKind::Box => "Box",
        MockupKind::Image => "Image",
        _ => "words",
    };
    (!words.is_empty()).then(|| format!("{} {}", e.control.as_deref().unwrap_or(kind), words.join(" ")))
}

fn shift(r: PixelRect, by: (i32, i32)) -> PixelRect {
    PixelRect { x: r.x + by.0, y: r.y + by.1, ..r }
}
fn is_close(has: i32, wants: i32) -> bool {
    (has - wants).abs() as f64 <= (wants as f64 * 0.08).max(8.0)
}
fn middle(values: impl Iterator<Item = i32>) -> i32 {
    let mut values: Vec<_> = values.collect();
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}
fn around(e: &MockupElement) -> (f64, f64) {
    let (sin, cos) = e.angle.to_radians().sin_cos();
    let (w, h) = (e.bounds.width as f64, e.bounds.height as f64);
    (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs())
}
fn toward((x, y): (i32, i32)) -> String {
    let way =
        |by: i32, more: &str, less: &str| (by.abs() > 4).then(|| fill(if by > 0 { more } else { less }, &[&by.abs() as &dyn Display]));
    [way(x, "CheckRight", "CheckLeft"), way(y, "CheckDown", "CheckUp")].into_iter().flatten().collect::<Vec<_>>().join(", ")
}
