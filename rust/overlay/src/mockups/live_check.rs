//! Looks at a page again after another AI changed it: which of the user's changes are there, which are not, and whether everything that
//! could be pressed or filled in still exists. What Windows tells is compared, so a page that says nothing about itself cannot be checked.

use std::collections::{HashMap, HashSet};
use std::fmt::Display;

use fuse_contracts::{DesignFlaw, FlawSeverity, Mockup, MockupArrangement, MockupElement, MockupKind, PixelRect};

use super::art::parse;
use super::brief::{MOST_OWN_CHARS, clean, name};
use super::editor::union;
use super::live_tree::{ById, LiveTree, by_id, holds, moved, smallest};
use crate::drawing::pixels::distance;
use crate::panels::words::{fill, get};

const MOST_FLAWS: usize = 12;
/// How much of what has a name must be there again for it to be the same page: little, for it may be scrolled.
const SAME_PAGE: f64 = 0.4;
/// The same under another title. Two documents of one app share its bars and often their layout, so nearly everything the user left alone
/// must be there; what a title counts, or a new one, still does not hide the page.
const SAME_PAGE_RENAMED: f64 = 0.9;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checked {
    /// How many of the changes are there, of how many that could be checked.
    pub landed: usize,
    pub wanted: usize,
    /// Changes to something without a name, which nobody can tell about.
    pub unnamed: usize,
    /// Changes to something out of the window now. These can be told once the page is scrolled to them.
    pub out_of_view: usize,
    /// What is not, each with where it is now and what to do; also what got lost, and the notes only the user can judge.
    pub left: Vec<DesignFlaw>,
}

impl Checked {
    /// Changes nobody can tell about now.
    pub fn unknown(&self) -> usize {
        self.unnamed + self.out_of_view
    }
}

/// The things of the new page not yet known to be one of the old, by what they are and say.
struct Free<'a> {
    things: HashMap<String, Vec<&'a MockupElement>>,
    /// How far the page is scrolled, as far as that is known.
    scrolled: (i32, i32),
}

impl<'a> Free<'a> {
    fn on(page: &'a Mockup) -> Self {
        let mut things: HashMap<String, Vec<&MockupElement>> = HashMap::new();
        for e in &page.elements {
            if let Some(key) = candidate_key(e) {
                things.entry(key).or_default().push(e);
            }
        }
        Self { things, scrolled: (0, 0) }
    }
    fn away(&self, e: &MockupElement, near: &[PixelRect]) -> i32 {
        let (x, y) = self.scrolled;
        near.iter().map(|n| (e.bounds.x - n.x - x).abs() + (e.bounds.y - n.y - y).abs()).min().unwrap_or(i32::MAX)
    }
    fn nearest(&self, key: &str, near: &[PixelRect]) -> i32 {
        self.things.get(key).into_iter().flatten().map(|e| self.away(e, near)).min().unwrap_or(i32::MAX)
    }
    /// The one with this key that is nearest to one of these places.
    fn take(&mut self, key: &str, near: &[PixelRect]) -> Option<&'a MockupElement> {
        let same = self.things.get(key)?;
        let nearest = (0..same.len()).min_by_key(|i| self.away(same[*i], near))?;
        Some(self.things.get_mut(key)?.remove(nearest))
    }
}

/// Which part of the page now is which part of the page before.
struct Matches<'a> {
    /// Found under its old words.
    seen: ById<'a>,
    /// Found under the words the user gave it.
    reads: ById<'a>,
    scrolled: (i32, i32),
    /// What the user left alone and is there: where it was, and where it is.
    still: Vec<(PixelRect, PixelRect)>,
}

/// None when this is another page. `all`: the parts as the user wants them.
fn find<'a>(
    before: &'a Mockup, all: &ById, now: &'a Mockup, labels: Option<&HashMap<String, String>>, overtaken: Option<&HashSet<String>>,
) -> Option<Matches<'a>> {
    let mut free = Free::on(now);
    let named: Vec<(&MockupElement, String)> = before.elements.iter().filter_map(|e| Some((e, key(e)?))).collect();
    if named.is_empty() {
        return None;
    }
    let is_kept = |e: &MockupElement| all.get(&*e.id).is_some_and(|want| want.text == e.text);
    // A part moved by a later copy is not an anchor for measuring scroll.
    let is_still = |e: &MockupElement| {
        is_kept(e) && all.get(&*e.id).is_some_and(|want| want.bounds == e.bounds)
            && !overtaken.is_some_and(|ids| ids.contains(&e.id) || ids.contains(&format!("{}:move", e.id)))
    };

    // What there is only one of tells first how far the page is scrolled, or the nearest of several alike may be its neighbour.
    let is_single = |says: &String| named.iter().filter(|(_, other)| other == says).count() == 1;
    let mut gone = vec![];
    for (e, says) in named.iter().filter(|(e, says)| is_still(e) && is_single(says)) {
        if let Some([one]) = free.things.get(says).map(Vec::as_slice) {
            gone.push(moved(e.bounds, one.bounds));
        }
    }
    free.scrolled = middle_of(&gone);

    // Of several alike, those the user left alone have the first choice, then those they changed, and what they took away gets what is
    // left.
    let (mut seen, mut reads) = (ById::new(), ById::new());
    for (e, says) in named.iter().filter(|(e, _)| is_still(e)) {
        seen.extend(free.take(says, &[e.bounds]).map(|there| (&*e.id, there)));
    }
    let still: Vec<_> = named.iter().filter_map(|(e, _)| Some((e.bounds, seen.get(&*e.id)?.bounds))).collect();
    free.scrolled = middle_of(&still.iter().map(|(was, is)| moved(*was, *is)).collect::<Vec<_>>());
    for (e, says) in named.iter().filter(|(e, _)| !is_still(e)) {
        let Some(want) = all.get(&*e.id) else { continue };
        let near = [want.bounds, e.bounds];
        // The requested words may already be on a neighbour, as when two labels trade places.
        let closer = candidate_key(want).filter(|new| new != says).filter(|new| {
            let distance = free.nearest(new, &near);
            let original = free.nearest(says, &near);
            if key(want).is_some() {
                distance <= original
            } else {
                // An unrelated blank button is weaker evidence than the old label at the same distance.
                distance < original && distance <= 12.max(before.source.width / 40)
            }
        });
        let reworded = closer.and_then(|new| free.take(&new, &near));
        if let Some(there) = reworded {
            reads.insert(&*e.id, there);
        } else if let Some(there) = free.take(says, &near) {
            seen.insert(&*e.id, there);
        }
    }
    // A separate copy may already have renamed the part we are trying to locate.
    if let Some(labels) = labels {
        for (e, _) in &named {
            if !reads.contains_key(&*e.id) && !seen.contains_key(&*e.id)
                && let Some(label) = labels.get(&e.id)
                && let Some(target) = all.get(&*e.id)
            {
                let near = [target.bounds, e.bounds];
                if !label.ends_with(' ') || free.nearest(label, &near) <= 12.max(before.source.width / 40) {
                    seen.extend(free.take(label, &near).map(|there| (&*e.id, there)));
                }
            }
        }
    }
    for (e, says) in named.iter().filter(|(e, _)| !all.contains_key(&*e.id)) {
        seen.extend(free.take(says, &[e.bounds]).map(|there| (&*e.id, there)));
    }

    let found = Matches { seen, reads, scrolled: free.scrolled, still };
    let named: Vec<_> = named.into_iter().map(|(e, _)| e).collect();
    found.is_same_page(before, &named, all, now).then_some(found)
}

impl Matches<'_> {
    fn there(&self, id: &str) -> Option<&MockupElement> {
        self.reads.get(id).or_else(|| self.seen.get(id)).copied()
    }

    /// How far the page went at one height: a header may stay where everything under it moves up.
    fn at(&self, place: PixelRect) -> (i32, i32) {
        let off = |was: PixelRect| (was.y - place.bottom() + 1).max(place.y - was.bottom() + 1).max(0);
        let Some(least) = self.still.iter().map(|s| off(s.0)).min() else { return self.scrolled };
        let row: Vec<_> = self.still.iter().filter(|s| off(s.0) == least).map(|(was, is)| moved(*was, *is)).collect();
        middle_of(&row)
    }

    /// `named`: the parts of the page before that have a name.
    fn is_same_page(&self, before: &Mockup, named: &[&MockupElement], all: &ById, now: &Mockup) -> bool {
        let is_kept = |e: &MockupElement| all.get(&*e.id).is_some_and(|want| want.text == e.text);
        // What the user took away or gave other words is no sign of another page when it is not there.
        let mut kept: Vec<_> = named.iter().filter(|e| is_kept(e)).collect();
        if kept.is_empty() {
            kept = named.iter().filter(|e| all.contains_key(&*e.id)).collect();
        }
        if kept.is_empty() {
            kept = named.iter().collect();
        }
        let there = kept.iter().filter(|e| self.there(&e.id).is_some()).count();
        if (there as f64) < (kept.len() as f64 * SAME_PAGE).max(1.0) {
            return false;
        }
        if before.window_title == now.window_title {
            return true;
        }
        // Not a panel, which is named after what is on it, nor what has scrolled out of the window.
        let is_in_view = |e: &MockupElement| shift(e.bounds, self.scrolled).intersect(whole(now)).is_some();
        let alone: Vec<_> = named.iter().filter(|e| e.kind != MockupKind::Box && is_kept(e) && is_in_view(e)).collect();
        let there = alone.iter().filter(|e| self.seen.contains_key(&*e.id)).count();
        !alone.is_empty() && there as f64 >= alone.len() as f64 * SAME_PAGE_RENAMED
    }
}

// Another copy may start from this label while the rest of this copy is still pending.
pub fn requested_labels(before: &Mockup, wanted: &Mockup) -> HashMap<String, String> {
    let all = by_id(wanted);
    before.elements.iter().filter_map(|e| {
        let target = all.get(&*e.id).filter(|target| target.text != e.text)?;
        Some((e.id.clone(), candidate_key(target)?))
    }).collect()
}

pub fn remember_labels(before: &Mockup, other: &Mockup, changes: &Mockup, labels: &mut HashMap<String, String>) {
    remember_changes(before, other, changes, labels, &mut HashSet::new());
}

/// Other requested labels and removals, keyed by this copy's ids. Only match across looks at the same page.
pub fn remember_changes(
    before: &Mockup, other: &Mockup, changes: &Mockup, labels: &mut HashMap<String, String>, overtaken: &mut HashSet<String>,
) {
    let all = by_id(changes);
    let changed: Vec<_> = other.elements.iter().filter(|e| all.get(&*e.id).is_none_or(|target| target.text != e.text)).collect();
    if changed.is_empty() {
        return;
    }
    let found = find(other, &all, before, None, None);
    // After a second rename only this copy knows how to match the intermediate words.
    let mut aliases = HashMap::new();
    if !labels.is_empty()
        && let Some(back) = find(before, &by_id(before), other, Some(labels), None)
    {
        for (id, there) in back.seen {
            if labels.contains_key(id) {
                aliases.insert(there.id.as_str(), id);
            }
        }
    }
    for e in changed {
        let direct = found.as_ref().and_then(|m| m.seen.get(&*e.id)).map(|here| here.id.as_str());
        let Some(id) = direct.or_else(|| aliases.get(&*e.id).copied()) else { continue };
        if let Some(target) = all.get(&*e.id) {
            if let Some(label) = candidate_key(target) {
                labels.insert(id.to_owned(), label);
            }
        } else {
            overtaken.insert(format!("{id}:lost"));
        }
    }
}

// Only competing instructions replace each other. An id on its own retires the entire part.
pub(super) fn changes(was: &MockupElement, want: &MockupElement, page: &Mockup) -> HashSet<&'static str> {
    let mut fields = HashSet::new();
    if was.text != want.text {
        fields.insert("text");
    }
    if was.angle != want.angle {
        fields.insert("turn");
    }
    if is_repainted(was, want) {
        fields.insert("paint");
    }
    let (a, b) = (was.bounds, want.bounds);
    if (a.width, a.height) != (b.width, b.height) {
        fields.insert("size");
    }
    if page.arranged.iter().any(|a| a.ids.contains(&was.id)) {
        fields.insert("arrange");
    }
    if (a.x, a.y) != (b.x, b.y) || fields.contains("arrange") {
        fields.insert("move");
    }
    fields
}

pub fn overtaken(before: &Mockup, wanted: &Mockup, later_before: &Mockup, later_wanted: &Mockup) -> HashSet<String> {
    overtaken_with_labels(before, wanted, later_before, later_wanted, &HashMap::new())
}

pub fn overtaken_with_labels(
    before: &Mockup, wanted: &Mockup, later_before: &Mockup, later_wanted: &Mockup, labels: &HashMap<String, String>,
) -> HashSet<String> {
    let all = by_id(wanted);
    let Some(found) = find(before, &all, later_before, Some(labels), None) else { return HashSet::new() };
    let later = by_id(later_wanted);
    let tree = LiveTree::new(before);
    let (mut removed, mut replaced) = (HashSet::new(), HashSet::new());
    for was in &before.elements {
        let Some(there) = found.there(&was.id) else { continue };
        let Some(next) = later.get(&*there.id) else {
            removed.insert(was.id.as_str());
            continue;
        };
        let changed = changes(there, next, later_wanted);
        if changed.is_empty() {
            continue;
        }
        if all.get(&*was.id).is_none_or(|want| changes(was, want, wanted).is_subset(&changed)) {
            replaced.insert(was.id.clone());
        } else {
            replaced.extend(changed.iter().map(|field| format!("{}:{field}", was.id)));
        }
    }
    for was in &before.elements {
        // A child may have been dragged clear before the user deleted its old panel.
        if removed.contains(&*was.id) || found.there(&was.id).is_none() && tree.around(&was.id).any(|p| removed.contains(&*p.id)) {
            replaced.insert(was.id.clone());
        }
    }
    replaced
}

/// How far the user's changes may move what is under them.
fn grown(before: &Mockup, wanted: &Mockup, tree: &LiveTree, all: &ById) -> i32 {
    let arranged: HashSet<_> = wanted.arranged.iter().flat_map(|a| &a.ids).collect();
    let outer = before.elements.iter().filter(|e| tree.parent(&e.id).is_none_or(|p| all.contains_key(&*p.id)));
    let height = |e: &MockupElement| match all.get(&*e.id) {
        Some(want) if !arranged.contains(&e.id) => (want.bounds.height - e.bounds.height).abs(),
        _ => e.bounds.height,
    };
    outer.map(height).sum()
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

/// `before`: the page as the user found it. `wanted`: the same page as they changed it. `now`: the page taken apart again. `overtaken`:
/// parts to say nothing about, because the user has asked for something else there since. None when this is another page.
pub fn compare(before: &Mockup, wanted: &Mockup, now: &Mockup, overtaken: &HashSet<String>) -> Option<Checked> {
    compare_with_labels(before, wanted, now, overtaken, &HashMap::new())
}

pub fn compare_with_labels(
    before: &Mockup, wanted: &Mockup, now: &Mockup, overtaken: &HashSet<String>, labels: &HashMap<String, String>,
) -> Option<Checked> {
    let all = by_id(wanted);
    let found = find(before, &all, now, Some(labels), Some(overtaken))?;
    let tree = LiveTree::new(before);
    let mut report = Report { page: whole(now), checked: Checked::default() };
    let grown = grown(before, wanted, &tree, &all);
    let page = Pages { before, wanted, now, tree: &tree, all: &all, found: &found, grown, overtaken };
    let asked: Vec<_> = before.elements.iter().filter(|e| !overtaken.contains(&e.id)).collect();
    for switched in wanted.arranged.iter().filter(|a| !a.ids.iter().any(|id| overtaken.contains(id) || overtaken.contains(&format!("{id}:arrange")))) {
        page.check_arranged(&mut report, switched);
    }
    for was in &asked {
        page.check(&mut report, was);
    }

    // Nothing that worked may be lost. What has scrolled out of the window cannot be told.
    for was in &asked {
        let is_kept = all.get(&*was.id).is_some_and(|kept| {
            (kept.text == was.text || key(kept).is_none())
                && (!overtaken.contains(&format!("{}:lost", was.id)) || !changes(was, kept, wanted).is_empty())
        });
        if let Some(control) = was.control.as_ref().filter(|_| is_kept && key(was).is_some() && found.there(&was.id).is_none())
            && let Some(spot) = page.in_view(was.bounds)
        {
            let lost = report.flaw(fill("CheckLost", &[&name(was)]), fill("CheckLostFix", &[control]), FlawSeverity::Critical, spot);
            report.checked.left.insert(0, lost);
        }
    }
    // The user's words cannot be measured, so they judge them.
    for note in &wanted.notes {
        let at = note.area.map_or(PixelRect::new(0, 0, 40, 40), |area| shift(area, found.scrolled));
        report.add(clean(&note.text, 80), get("CheckNote").into(), FlawSeverity::Minor, at);
    }
    report.checked.left.truncate(MOST_FLAWS);
    Some(report.checked)
}

/// The page as it was, as it should be and as it is.
struct Pages<'a> {
    before: &'a Mockup,
    wanted: &'a Mockup,
    now: &'a Mockup,
    tree: &'a LiveTree,
    all: &'a ById<'a>,
    /// What each thing of the old page is on the new one.
    found: &'a Matches<'a>,
    /// How far the user's changes may move what is under them.
    grown: i32,
    overtaken: &'a HashSet<String>,
}

impl Pages<'_> {
    /// Where something of the old page belongs on the new one. What was taken away or has another size moves what is under it by about as
    /// much. A header that stays while the rest is scrolled looks the same but for the distance.
    fn placed(&self, old: PixelRect) -> PixelRect {
        let (scrolled, at) = (self.found.scrolled, self.found.at(old));
        shift(old, if self.grown > 0 && (at.1 - scrolled.1).abs() <= self.grown + 64 { at } else { scrolled })
    }
    /// What of it is in the window now, or would be if it were still there.
    fn in_view(&self, old: PixelRect) -> Option<PixelRect> {
        self.placed(old).intersect(whole(self.now))
    }
    fn is_in_view(&self, old: PixelRect) -> bool {
        self.in_view(old).is_some()
    }

    fn check_arranged(&self, report: &mut Report, switched: &MockupArrangement) {
        // Keep the request until we can see the named groups together.
        let scrolled_away = |id: &String| {
            self.tree.before(id).is_some_and(|was| key(was).is_some() && !self.is_in_view(was.bounds))
                && self.all.get(&**id).is_some_and(|target| !self.is_in_view(target.bounds))
        };
        if switched.groups.iter().any(|g| g.iter().all(|id| self.found.there(id).is_none()) && g.iter().any(scrolled_away)) {
            report.checked.out_of_view += 1;
            return;
        }
        let box_of = |group: &Vec<String>| {
            let boxes: Vec<_> = group.iter().filter_map(|id| Some(self.found.there(id)?.bounds)).collect();
            (!boxes.is_empty()).then(|| union(&boxes))
        };
        let boxes: Vec<_> = switched.groups.iter().filter_map(box_of).collect();
        let things: Vec<_> = switched.ids.iter().filter_map(|id| self.found.there(id)).collect();
        let ([_, _, ..], [head, ..]) = (&boxes[..], &things[..]) else {
            // Too little of it has a name to be found.
            let is_wanted = |group: &&Vec<String>| group.iter().any(|id| self.all.contains_key(&**id));
            report.checked.unnamed += (switched.groups.iter().filter(is_wanted).count() > 1) as usize;
            return;
        };
        let (wrong, right) = if switched.is_column { ("CheckNotColumn", "CheckMakeColumn") } else { ("CheckNotRow", "CheckMakeRow") };
        let names = things.iter().map(|t| name(t)).collect::<Vec<_>>().join(", ");
        let is_there = is_arranged(&boxes, switched.is_column);
        report.say(is_there, fill(wrong, &[&name(head)]), fill(right, &[&names]), FlawSeverity::Major, head.bounds);
        if !is_there && let Some(pin) = report.checked.left.last_mut() {
            pin.arrangement_ids = things.iter().map(|e| e.id.clone()).collect();
        }
    }

    fn check(&self, report: &mut Report, was: &MockupElement) {
        use FlawSeverity::{Major, Minor};
        let there = self.found.seen.get(&*was.id).copied();
        let Some(want) = self.all.get(&*was.id).copied() else {
            // Taking a panel away takes what is on it; one line for the panel says it.
            if self.tree.parent(&was.id).is_some_and(|p| !self.all.contains_key(&*p.id)) {
                return;
            }
            let title = name(there.unwrap_or(was));
            let there = there.or_else(|| {
                self.before.elements.iter()
                    .filter(|c| !self.all.contains_key(&*c.id) && self.tree.around(&c.id).any(|p| p.id == was.id))
                    .find_map(|c| self.found.there(&c.id))
            });
            if key(was).is_none() {
                report.checked.unnamed += 1;
            } else if there.is_none() && !self.is_in_view(was.bounds) {
                report.checked.out_of_view += 1;
            } else {
                let at = there.map_or(was.bounds, |t| t.bounds);
                report.say(there.is_none(), fill("CheckStillThere", &[&title]), get("CheckTakeAway").into(), Major, at);
            }
            return;
        };
        if self.tree.is_carried(want, self.all) {
            return;
        }
        let (a, b) = (was.bounds, want.bounds);
        let keep = |field: &str| !self.overtaken.contains(&format!("{}:{field}", was.id));
        let is_retyped = keep("text") && want.text != was.text;
        let is_resized = keep("size") && (a.width, a.height) != (b.width, b.height);
        let is_moved = keep("move") && self.tree.is_moved(want, self.all, &self.wanted.arranged);
        let turned = keep("turn") && want.angle != 0.0;
        // Else Fuse changed it along with something else, as the words on a panel that was painted dark.
        let is_painted = keep("paint") && is_repainted(was, want) && !self.is_painted_along(was, want);
        let other_change = is_resized || is_moved || turned || is_painted;
        let is_asked = is_retyped || other_change;
        if key(was).is_none() {
            report.checked.unnamed += is_asked as usize;
            return;
        }
        let under_old_words = there.filter(|_| !is_retyped || key(want) == key(was));
        let found = self.found.reads.get(&*was.id).copied().or(under_old_words).or_else(|| self.panel_of(was));
        let place = self.placed(b);
        let is_out = !self.is_in_view(a) && !self.is_in_view(b);
        if is_retyped {
            // Removing words may remove plain text, but a button must still be there.
            let is_done = if key(want).is_none() && was.control.is_none() {
                there.is_none()
            } else {
                found.is_some_and(|it| spaced(it) == spaced(want))
            };
            if found.is_none() && there.is_none() && is_out {
                report.checked.out_of_view += 1;
            } else {
                let fix = fill("CheckTextNow", &[&clean(want.text.as_deref().unwrap_or_default(), MOST_OWN_CHARS)]);
                let current = there.or(found);
                report.say(is_done, fill("CheckText", &[&name(current.unwrap_or(was))]), fix, Major, current.map_or(place, |t| t.bounds));
            }
        }
        // With its old words it still tells whether the rest was done.
        let Some(it) = found.or(there) else {
            if is_retyped {
                report.checked.unnamed += (other_change && !is_out) as usize;
                return;
            }
            if is_out {
                report.checked.out_of_view += is_asked as usize;
            } else if was.control.is_some() {
                // Something that did something and is not there is said later.
                report.checked.wanted += 1;
            } else {
                report.say(false, fill("CheckGone", &[&name(was)]), get("CheckBring").into(), Minor, place);
            }
            return;
        };
        let near = (self.before.source.width / 40).max(12);
        // There is some room in what counts as done, so what is asked for can be within it from the start: it also has to be nearer to that
        // than to what it was.
        if turned {
            // Windows only reports a bounding box. Compare all four combinations so
            // the evidence for a resize cannot also stand in for a turn (or vice versa).
            let original = (a.width as f64, a.height as f64);
            let sized = (b.width as f64, b.height as f64);
            let rotated = around(a, want.angle);
            let both = around(b, want.angle);
            let (width, height) = (it.bounds.width as f64, it.bounds.height as f64);
            let off = |(w, h): (f64, f64)| (width - w).abs() + (height - h).abs();
            let fits = |(w, h): (f64, f64), pixels: f64, fraction: f64| {
                (width - w).abs() <= pixels.max(w * fraction) && (height - h).abs() <= pixels.max(h * fraction)
            };
            let gap = |(w, h): (f64, f64)| (both.0 - w).abs().max((both.1 - h).abs());

            if gap(sized) < 6.0 || gap(original) < 6.0 {
                report.checked.unnamed += 1;
            } else {
                let without_turn = off(original).min(off(sized));
                let done = fits(both, near as f64, 0.12) && off(both) < without_turn
                    || is_resized && fits(rotated, near as f64, 0.12) && off(rotated) < without_turn;
                report.say(done, fill("CheckTurn", &[&name(it)]), fill("CheckTurnTo", &[&want.angle]), Major, it.bounds);
            }
            if is_resized {
                if gap(rotated) < 0.5 || gap(original) < 0.5 {
                    report.checked.unnamed += 1;
                } else {
                    let without_size = off(original).min(off(rotated));
                    let done = fits(sized, 8.0, 0.08) && off(sized) < without_size || fits(both, 8.0, 0.08) && off(both) < without_size;
                    report.say(done, fill("CheckSize", &[&name(it)]), fill("CheckSizeTo", &[&b.width, &b.height]), Major, it.bounds);
                }
            }
        } else if is_resized {
            let off = |size: PixelRect| (it.bounds.width - size.width).abs() + (it.bounds.height - size.height).abs();
            let is_sized = is_close(it.bounds.width, b.width) && is_close(it.bounds.height, b.height) && off(b) < off(a);
            report.say(is_sized, fill("CheckSize", &[&name(it)]), fill("CheckSizeTo", &[&b.width, &b.height]), Major, it.bounds);
        }
        if is_moved {
            let stays = self.tree.is_at_its_place(want);
            let home = self.tree.home(&was.id, self.all, &self.wanted.arranged).filter(|_| stays);
            let (mut to, mut from) = (b, home.map_or(a, |home| PixelRect { x: home.x, y: home.y, ..b }));
            if turned {
                // A turned thing is known by its middle.
                (to, from) = (over(to, it.bounds), over(from, it.bounds));
            }
            let ways = [moved(b, place), self.found.scrolled, self.found.at(b), self.found.at(a)];
            let is_placed = ways.iter().any(|way| {
                let (off, old) = (moved(it.bounds, shift(to, *way)), moved(it.bounds, shift(from, *way)));
                off.0.abs() <= near && off.1.abs() <= near && off.0.abs() + off.1.abs() < old.0.abs() + old.1.abs()
            });
            // What was to stay is no change until it went along.
            if moved(from, to) != (0, 0) && !(stays && is_placed) {
                let fix = place_fix(it.bounds, shift(to, ways[0]));
                report.say(is_placed, fill("CheckPlace", &[&name(it)]), fix, Major, it.bounds);
            }
        }
        if keep("paint") {
            self.check_paint(report, was, want, it);
        }
    }

    /// A panel is known by its words; when those changed, by what still lies on it.
    fn panel_of(&self, was: &MockupElement) -> Option<&MockupElement> {
        if was.kind != MockupKind::Box {
            return None;
        }
        let children: Vec<_> = self.before.elements.iter().filter(|c| self.tree.parent(&c.id).is_some_and(|p| p.id == was.id)).collect();
        let seen = &self.found.seen;
        let has_child = |e: &&MockupElement| children.iter().any(|c| seen.get(&*c.id).is_some_and(|c| holds(e.bounds, c.bounds)));
        smallest(self.now.elements.iter().filter(|e| e.kind == MockupKind::Box).filter(has_child))
    }

    /// Words that Fuse made readable on a panel's new colour belong to the change of the panel.
    fn is_painted_along(&self, was: &MockupElement, want: &MockupElement) -> bool {
        let is_new = |p: &MockupElement| self.all.get(&*p.id).is_some_and(|panel| panel.fill_hex != p.fill_hex);
        was.text_hex != want.text_hex && was.fill_hex == want.fill_hex && self.tree.around(&was.id).any(is_new)
    }

    fn check_paint(&self, report: &mut Report, was: &MockupElement, want: &MockupElement, it: &MockupElement) {
        let pairs = [(&was.fill_hex, &want.fill_hex, &it.fill_hex), (&was.text_hex, &want.text_hex, &it.text_hex)];
        let is_painted = |was: &Option<String>, want: &str, now: &Option<String>| {
            let Some((now, want)) = parse(now.as_deref()).zip(parse(Some(want))) else { return false };
            let off = distance(now, want);
            off <= 24 && parse(was.as_deref()).is_none_or(|was| distance(now, was) > off)
        };
        let is_wrong = |(was, want, now): &(&Option<String>, &Option<String>, &Option<String>)| {
            was != want && want.as_ref().is_some_and(|want| !is_painted(was, want, now))
        };
        let wrong: Vec<&str> = pairs.iter().filter(|p| is_wrong(p)).filter_map(|p| p.1.as_deref()).collect();
        let (title, fix) = (fill("CheckColour", &[&name(it)]), fill("CheckColourTo", &[&wrong.join(", ")]));
        if self.is_painted_along(was, want) {
            // Not a change the user made, but words nobody can read must still be said.
            let is_ground_new = |p: &MockupElement| {
                let on = self.found.seen.get(&*p.id);
                on.is_some_and(|on| on.fill_hex.is_some() && on.fill_hex != p.fill_hex)
            };
            if it.text_hex.is_some() && !wrong.is_empty() && self.tree.around(&was.id).any(is_ground_new) {
                report.add(title, fix, FlawSeverity::Major, it.bounds);
            }
        } else if is_repainted(was, want) {
            report.say(wrong.is_empty(), title, fix, FlawSeverity::Major, it.bounds);
        }
    }
}

/// An unnamed control can confirm a cleared label near its old or intended position, but cannot identify a page.
fn candidate_key(e: &MockupElement) -> Option<String> {
    key(e).or_else(|| e.control.as_ref().map(|control| format!("{control} ")))
}

/// The same thing on two looks at a page: what it does, or that it is a panel or a picture, and what it says.
fn key(e: &MockupElement) -> Option<String> {
    let words = spaced(e).to_lowercase();
    let kind = match e.kind {
        MockupKind::Box => "Box",
        MockupKind::Image => "Image",
        _ => "words",
    };
    (!words.is_empty()).then(|| format!("{} {words}", e.control.as_deref().unwrap_or(kind)))
}
/// What it says, with one space between the words.
fn spaced(e: &MockupElement) -> String {
    e.text.as_deref().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_repainted(was: &MockupElement, now: &MockupElement) -> bool {
    was.fill_hex != now.fill_hex || was.text_hex != now.text_hex
}
fn whole(page: &Mockup) -> PixelRect {
    PixelRect::new(0, 0, page.source.width, page.source.height)
}

fn shift(r: PixelRect, by: (i32, i32)) -> PixelRect {
    PixelRect { x: r.x + by.0, y: r.y + by.1, ..r }
}
/// A box of that size with the same middle.
fn over(middle: PixelRect, size: PixelRect) -> PixelRect {
    PixelRect { x: middle.x + (middle.width - size.width) / 2, y: middle.y + (middle.height - size.height) / 2, ..size }
}
/// Compare alignment on both axes. Nearby controls can have overlapping hit boxes, but coincident boxes have no direction.
pub(super) fn is_arranged(boxes: &[PixelRect], column: bool) -> bool {
    let shared = |a: i32, size_a: i32, b: i32, size_b: i32| {
        ((a + size_a).min(b + size_b) - a.max(b)) as f64 / size_a.min(size_b) as f64
    };
    boxes.len() >= 2 && boxes.iter().enumerate().all(|(i, a)| {
        boxes[..i].iter().all(|b| {
            let x = shared(a.x, a.width, b.x, b.width);
            let y = shared(a.y, a.height, b.y, b.height);
            if column { x > y.max(0.3) } else { y > x.max(0.3) }
        })
    })
}
fn is_close(has: i32, wants: i32) -> bool {
    (has - wants).abs() as f64 <= (wants as f64 * 0.08).max(8.0)
}
fn middle_of(gone: &[(i32, i32)]) -> (i32, i32) {
    (middle(gone.iter().map(|g| g.0)), middle(gone.iter().map(|g| g.1)))
}
fn middle(values: impl Iterator<Item = i32>) -> i32 {
    let mut values: Vec<_> = values.collect();
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}
fn around(bounds: PixelRect, angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (w, h) = (bounds.width as f64, bounds.height as f64);
    (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs())
}
pub(super) fn place_fix(from: PixelRect, to: PixelRect) -> String {
    let (x, y) = moved(from, to);
    let way =
        |by: i32, more: &str, less: &str| (by != 0).then(|| fill(if by > 0 { more } else { less }, &[&by.abs() as &dyn Display]));
    let ways = [way(x, "CheckRight", "CheckLeft"), way(y, "CheckDown", "CheckUp")].into_iter().flatten().collect::<Vec<_>>().join(", ");
    fill("CheckPlaceTo", &[&ways])
}
