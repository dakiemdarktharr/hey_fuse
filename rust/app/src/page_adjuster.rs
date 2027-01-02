use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fuse_contracts::*;
use fuse_overlay::live::{self, Checked};

use crate::jobs::both;
use crate::log::Say;
use crate::usage::Track;

pub const SAYS_NOTHING: &str = "This window doesn't tell Windows what is in it, so Fuse can't take it apart.";
const MOST_COPIED: usize = 8;
/// Longer than for a question: here every part counts, and nothing else is waited for.
const PAGE_BUDGET: Duration = Duration::from_millis(1500);
/// Which way of counting an "adjust" event follows, as in the C# version. Events without it are older: their "ok" also covers failures,
/// and an attempt without a window is missing. Raise it when an outcome or what counts as an attempt changes.
const COUNTING: i32 = 2;

/// What the user copied for their own AI: the page before, and as they want it.
struct Copied {
    before: Mockup,
    wanted: Mockup,
}

impl Copied {
    /// The parts of which a later copy asks something else.
    fn overtaken_by(&self, later: &Self, labels: &HashMap<String, String>) -> HashSet<String> {
        live::overtaken_with_labels(&self.before, &self.wanted, &later.before, &later.wanted, labels)
    }
}

/// A copy not yet seen done.
#[derive(Clone)]
struct Wish {
    copy: Arc<Copied>,
    /// Parts that a later copy, done and gone from the list, asked something else of.
    overtaken: HashSet<String>,
    labels: HashMap<String, String>,
}

/// One attempt, counted when dropped, so also when it stops on a mistake in Fuse.
struct Attempt<'a> {
    track: &'a Track,
    started: Instant,
    parts: usize,
    outcome: &'static str,
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        let (parts, ms, outcome) = (self.parts.into(), self.started.into(), self.outcome.into());
        (self.track)("adjust", &[("parts", parts), ("ms", ms), ("outcome", outcome), ("counting", COUNTING.into())]);
    }
}

pub struct Setup {
    pub overlay: Arc<dyn Overlay>,
    pub reader: Arc<dyn ScreenReader>,
    pub capture: Arc<dyn ScreenCapture>,
    /// The window the user works in, 0 when there is none.
    pub window: Arc<dyn Fn() -> WindowHandle + Send + Sync>,
    pub bounds: Arc<dyn Fn() -> Option<PixelRect> + Send + Sync>,
    /// The main window a window belongs to, which is how the reader names a dialog.
    pub main_window: Arc<dyn Fn(WindowHandle) -> WindowHandle + Send + Sync>,
    pub log: Say,
    pub track: Track,
    /// Said of a window that cannot be taken apart: why, and what to do instead.
    pub no_parts: String,
}

/// The page in front, at once as parts to drag, without any AI. When the user copied changes of this same page before, it also says which
/// of them their AI has made, with what is left pinned on the page.
pub struct PageAdjuster {
    with: Setup,
    /// Oldest first.
    copied: Mutex<Vec<Wish>>,
}

impl PageAdjuster {
    pub fn new(with: Setup) -> Self {
        Self { with, copied: Mutex::default() }
    }

    /// The user copied changes in the editor.
    pub fn copied(&self, before: Mockup, wanted: Mockup) {
        let mut copied = self.copied.lock().unwrap();
        // The same editor copied again: the newer wish counts. Another look at the same page has a picture of its own.
        copied.retain(|w| !Arc::ptr_eq(&w.copy.before.source.png, &before.source.png));
        let labels = live::requested_labels(&before, &wanted);
        copied.push(Wish { copy: Arc::new(Copied { before, wanted }), overtaken: HashSet::new(), labels });
        if copied.len() > MOST_COPIED {
            copied.remove(0);
        }
    }

    /// One attempt. However it ends, it is counted once, also when it was called off before it began.
    pub fn adjust(&self, cancel: &Cancel) -> Outcome<()> {
        let mut counted = Attempt { track: &self.with.track, started: Instant::now(), parts: 0, outcome: "error" };
        match cancel.check().and_then(|()| self.take_apart(&mut counted, cancel)) {
            Ok(outcome) => {
                counted.outcome = outcome;
                Ok(())
            }
            Err(e) => {
                // One nobody asked for is a part of Fuse that gave up: an error, as the user is told.
                if e.is_cancelled() && cancel.is_cancelled() {
                    counted.outcome = "cancelled";
                }
                Err(e)
            }
        }
    }

    /// What the attempt came to: "success" once the editor is on the screen, whatever the user then does in it.
    fn take_apart(&self, counted: &mut Attempt, cancel: &Cancel) -> Outcome<&'static str> {
        let with = &self.with;
        let window = (with.window)();
        let Some(bounds) = (with.bounds)() else {
            with.overlay.show_error("No window is open to adjust. Open your page, then try again.");
            return Ok("no_window");
        };
        let (shot, read) = both(|| with.capture.capture_window(window, cancel), || with.reader.read(bounds.center(), PAGE_BUDGET, cancel));
        let (shot, (mut app, mut elements)) = (shot?, read?);
        if window != 0 && app.window != window {
            if app.window != (with.main_window)(window) {
                with.overlay.show_error("Another window lies over your page. Move it away, then try again.");
                return Ok("covered");
            }
            // A dialog. Only it is in the picture, so what is visible of the window behind it stays out.
            app.page = None;
            elements.retain(|e| bounds.contains(e.bounds.center()));
        }
        let page = live::build(&shot, &app, &elements).map_err(|e| Fail::new("Fuse couldn't take the page apart. Try again.", e))?;
        let Some(page) = page else {
            with.overlay.show_error(&with.no_parts);
            return Ok("no_parts");
        };
        let parts = page.elements.len();
        counted.parts = parts;
        let copied = self.copied.lock().unwrap().clone();
        let checks = check(&copied, &page);
        let sum = |count: fn(&Checked) -> usize| checks.iter().map(|(_, c)| count(c)).sum::<usize>();
        let (landed, wanted, unknown) = (sum(|c| c.landed), sum(|c| c.wanted), sum(Checked::unknown));
        let mut left: Vec<DesignFlaw> = vec![];
        for flaw in checks.iter().flat_map(|(_, c)| &c.left) {
            // Two copies miss the same lost button.
            if !left.contains(flaw) {
                left.push(flaw.clone());
            }
        }
        let say = say(landed, wanted, unknown, !left.is_empty());
        if !with.overlay.open_mockup(page, left, say.as_deref(), cancel)? {
            (with.log)(&format!("Page taken apart into {parts} parts, but its editor could not be opened."));
            return Ok("error");
        }
        // Notes are judged by the user, once; what is measured stays until it is there. Only now that it was seen.
        let is_there = |c: &Checked| c.landed == c.wanted && c.out_of_view == 0;
        let is_done = |c: &Checked| is_there(c) && c.left.iter().all(|l| l.severity != FlawSeverity::Critical);
        checks.iter().filter(|(_, result)| is_done(result)).for_each(|(copy, _)| self.forget(copy));
        let landed = if checks.is_empty() { String::new() } else { format!(", {landed} of {wanted} changes landed") };
        (with.log)(&format!("Page taken apart: {parts} parts in {} ms{landed}.", counted.started.elapsed().as_millis()));
        Ok("success")
    }

    fn forget(&self, done: &Arc<Copied>) {
        let mut copied = self.copied.lock().unwrap();
        let Some(at) = copied.iter().position(|w| Arc::ptr_eq(&w.copy, done)) else { return };
        // An older wish must not come back because the one that replaced it is done.
        for older in &mut copied[..at] {
            let again = older.copy.overtaken_by(done, &older.labels);
            older.overtaken.extend(again);
        }
        for other in copied.iter_mut().filter(|w| !Arc::ptr_eq(&w.copy, done)) {
            live::remember_changes(&other.copy.before, &done.before, &done.wanted, &mut other.labels, &mut other.overtaken);
        }
        copied.remove(at);
    }
}

/// How much of each copy is on the page now. Copies of other pages are left out.
fn check(copied: &[Wish], page: &Mockup) -> Vec<(Arc<Copied>, Checked)> {
    let mut checks = vec![];
    for (i, Wish { copy, overtaken, labels }) in copied.iter().enumerate() {
        let mut overtaken = overtaken.clone();
        let mut labels = labels.clone();
        for (j, other) in copied.iter().enumerate() {
            if i < j {
                overtaken.extend(copy.overtaken_by(&other.copy, &labels));
            }
            if i != j {
                live::remember_changes(&copy.before, &other.copy.before, &other.copy.wanted, &mut labels, &mut overtaken);
            }
        }
        if let Some(result) = live::compare_with_labels(&copy.before, &copy.wanted, page, &overtaken, &labels) {
            checks.push((copy.clone(), result));
        }
    }
    checks
}

/// What the check came to, in one line; None when there is nothing to say.
fn say(landed: usize, wanted: usize, unknown: usize, is_something_left: bool) -> Option<String> {
    let cannot = match unknown {
        0 => None,
        1 => Some("1 change can't be checked.".to_owned()),
        _ => Some(format!("{unknown} changes can't be checked.")),
    };
    if wanted == 0 {
        return cannot.or_else(|| is_something_left.then(|| "What to look at is pinned on the page.".into()));
    }
    if landed == wanted && !is_something_left && cannot.is_none() {
        return Some("Every change is there.".into());
    }
    let there = format!("{landed} of {wanted} changes are there.");
    Some(cannot.map_or_else(|| there.clone(), |cannot| format!("{there} {cannot}")))
}

/// What was done in an editor that closed, as counts.
pub fn count_session(track: &Track, m: &MockupSession) {
    track(
        "editor_closed",
        &[
            ("moves", m.moves.into()),
            ("resizes", m.resizes.into()),
            ("retypes", m.retypes.into()),
            ("motions", m.motions_set.into()),
            ("notes", m.notes.into()),
            ("pins_done", m.pins_done.into()),
            ("copies_for_ai", m.copies.into()),
            ("open_s", (m.open.as_secs() as u32).into()),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::*;
    use crate::testing::Shared;
    use crate::usage::Fact;

    /// The page of `page_parts` in front, and what is counted.
    struct Rig {
        overlay: Arc<FakeOverlay>,
        screen: Arc<FakeScreen>,
        outcomes: Arc<Shared<Vec<Fact>>>,
        adjuster: PageAdjuster,
    }

    impl Rig {
        /// The window the user works in lies here; the reader names its main window, 7, when it is a dialog.
        fn new(place: PixelRect, seen: WindowHandle) -> Self {
            let (overlay, screen) = (Arc::<FakeOverlay>::default(), screen(DesignApp::Unknown));
            screen.with(|s| (s.window, s.elements) = (seen, page_parts()));
            let outcomes = Arc::<Shared<Vec<Fact>>>::default();
            let counted = outcomes.clone();
            let adjuster = PageAdjuster::new(Setup {
                overlay: overlay.clone(),
                reader: screen.clone(),
                capture: screen.clone(),
                window: Arc::new(|| 42),
                bounds: Arc::new(move || Some(place)),
                main_window: Arc::new(|window| if window == 42 { 7 } else { window }),
                log: Arc::new(|_| {}),
                track: Arc::new(move |_, facts| {
                    let outcome = facts.iter().find(|f| f.0 == "outcome").unwrap().1.clone();
                    counted.with(|c| c.push(outcome));
                }),
                no_parts: String::new(),
            });
            Self { overlay, screen, outcomes, adjuster }
        }
        fn page() -> Self {
            Self::new(MONITOR, 42)
        }

        /// The page as the editor shows it.
        fn adjust(&self) -> Mockup {
            self.adjuster.adjust(&Cancel::new()).unwrap();
            self.overlay.with(|o| o.mockup.clone()).unwrap()
        }
        fn said(&self) -> Option<String> {
            self.overlay.with(|o| o.said.clone())
        }
        fn pinned(&self) -> Vec<String> {
            self.overlay.with(|o| o.pinned.iter().map(|p| p.title.clone()).collect())
        }
        /// Opens the editor, changes the page in it and copies that.
        fn copy(&self, change: impl FnOnce(&mut Mockup)) {
            let before = self.adjust();
            let mut wanted = before.clone();
            change(&mut wanted);
            self.adjuster.copied(before, wanted);
        }
    }

    fn named<'a>(page: &'a mut Mockup, text: &str) -> &'a mut MockupElement {
        page.elements.iter_mut().find(|e| e.text.as_deref() == Some(text)).unwrap()
    }

    #[test]
    fn a_dialog_in_front_is_adjusted_with_only_what_is_in_it() {
        let rig = Rig::new(PixelRect::new(100, 100, 200, 100), 7);
        // The reader lists what is visible of the window behind it too.
        let (ok, behind) = (PixelRect::new(120, 120, 60, 30), PixelRect::new(60, 150, 60, 30));
        rig.screen.with(|s| s.elements = vec![part(1, "Button", "OK", ok), part(2, "Button", "Behind it", behind)]);
        let page = rig.adjust();
        assert_eq!(rig.overlay.error(), None);
        assert_eq!(rig.outcomes.with(|o| o.clone()), [Fact::from("success")]);
        let buttons: Vec<_> = page.elements.iter().filter(|e| e.kind == MockupKind::Button).filter_map(|e| e.text.as_deref()).collect();
        assert_eq!(buttons, ["OK"]);
    }

    fn buttons() -> Rig {
        let rig = Rig::page();
        rig.screen.with(|s| {
            s.elements.push(part(3, "Link", "About", PixelRect::new(300, 70, 60, 20)));
            s.elements.push(part(4, "Link", "FAQ", PixelRect::new(300, 110, 60, 20)));
        });
        rig
    }

    #[test]
    fn an_unrelated_copy_does_not_ask_to_restore_a_removed_button() {
        for together in [true, false] {
            let rig = buttons();
            rig.copy(|p| p.elements.retain(|e| e.text.as_deref() != Some("Save")));
            rig.copy(|p| named(p, "Help").bounds.y += 100);
            rig.screen.with(|s| s.elements.retain(|e| e.name != "Save"));
            if !together {
                rig.adjust();
                assert_eq!(rig.pinned().len(), 1);
                assert!(rig.pinned()[0].contains("Help"));
            }
            rig.screen.with(|s| s.elements[0].bounds.y += 100);
            rig.adjust();
            assert!(rig.pinned().is_empty(), "{:?}", rig.pinned());
            assert_eq!(rig.said().unwrap(), "Every change is there.");
            rig.adjust();
            assert!(rig.said().is_none() && rig.pinned().is_empty());
        }
    }

    #[test]
    fn losing_another_control_is_still_reported() {
        let rig = buttons();
        rig.copy(|p| p.elements.retain(|e| e.text.as_deref() != Some("Save")));
        rig.copy(|p| named(p, "Help").bounds.y += 100);
        rig.screen.with(|s| {
            s.elements[1].bounds.y += 100;
            s.elements.retain(|e| e.name != "Save" && e.name != "FAQ");
        });
        rig.adjust();
        assert_eq!(rig.pinned().len(), 1);
        assert!(rig.pinned()[0].contains("FAQ"));
    }

    #[test]
    fn a_cleared_label_is_recognized_across_copies_only_near_the_button() {
        for move_first in [true, false] {
            let rig = buttons();
            for moving in [move_first, !move_first] {
                rig.copy(|p| {
                    let save = named(p, "Save");
                    if moving {
                        save.bounds.y += 10;
                    } else {
                        save.text = Some(String::new());
                    }
                });
            }
            rig.screen.with(|s| {
                s.elements[0].name.clear();
                s.elements[0].bounds.y = 240;
            });
            rig.adjust();
            assert!(rig.pinned().iter().any(|title| title.contains("gone")));
            rig.screen.with(|s| s.elements[0].bounds.y = 50);
            rig.adjust();
            assert_eq!(rig.said().unwrap(), "Every change is there.");
            assert!(rig.pinned().is_empty());
        }
    }

    #[test]
    fn a_move_survives_a_second_rename_after_a_partial_edit() {
        for still_waiting in [false, true] {
            let rig = buttons();
            rig.copy(|page| {
                let save = named(page, "Save");
                save.text = Some("Keep".into());
                save.bounds.y += 140;
            });
            rig.screen.with(|s| s.elements[0].name = "Keep".into());
            rig.copy(|page| named(page, "Keep").text = Some("Store".into()));
            rig.screen.with(|s| s.elements[0].name = "Store".into());
            if still_waiting {
                rig.adjust();
                assert_eq!(rig.pinned().len(), 1);
            }
            rig.screen.with(|s| s.elements[0].bounds.y += 140);
            rig.adjust();
            assert_eq!(rig.said().unwrap(), "Every change is there.");
            assert!(rig.pinned().is_empty());
            rig.adjust();
            assert!(rig.said().is_none());
        }
    }

    #[test]
    fn a_move_and_a_rename_in_separate_copies_both_count() {
        for move_first in [false, true] {
            let rig = Rig::page();
            for moving in [move_first, !move_first] {
                rig.copy(|page| {
                    let save = named(page, "Save");
                    if moving {
                        save.bounds.y = 180;
                    } else {
                        save.text = Some("Keep".into());
                    }
                });
            }
            rig.screen.with(|s| {
                if move_first {
                    s.elements[0].name = "Keep".into();
                } else {
                    s.elements[0].bounds.y = 180;
                }
            });
            rig.adjust();
            assert_eq!(rig.said().unwrap(), "1 of 2 changes are there.");
            assert_eq!(rig.pinned().len(), 1);
            rig.screen.with(|s| {
                s.elements[0].name = "Keep".into();
                s.elements[0].bounds.y = 180;
            });
            rig.adjust();
            assert_eq!(rig.said().unwrap(), "Every change is there.");
            assert!(rig.pinned().is_empty());
        }
    }

    #[test]
    fn moving_a_renamed_button_replaces_the_first_move() {
        for twice in [false, true] {
            let rig = Rig::page();
            rig.copy(|p| named(p, "Save").bounds.y = 180);
            rig.copy(|p| named(p, "Save").text = Some("Keep".into()));
            rig.screen.with(|s| s.elements[0].name = "Keep".into());
            rig.adjust();
            assert_eq!(rig.said().unwrap(), "1 of 2 changes are there.");
            if twice {
                rig.copy(|p| named(p, "Keep").text = Some("Store".into()));
                rig.screen.with(|s| s.elements[0].name = "Store".into());
                rig.adjust();
                assert_eq!(rig.said().unwrap(), "1 of 2 changes are there.");
            }
            let label = if twice { "Store" } else { "Keep" };
            rig.copy(|p| named(p, label).bounds.y = 240);
            rig.screen.with(|s| s.elements[0].bounds.y = 240);
            rig.adjust();
            assert_eq!(rig.said().unwrap(), "Every change is there.");
            assert!(rig.pinned().is_empty());
            rig.adjust();
            assert_eq!(rig.said(), None);
        }
    }

    #[test]
    fn a_newer_wish_for_the_same_part_replaces_the_older_one() {
        let rig = Rig::page();
        rig.copy(|page| {
            named(page, "Help").bounds.y = 140;
            named(page, "Save").text = Some("Keep".into());
        });
        // They thought better of the link, and of nothing else.
        rig.copy(|page| named(page, "Help").bounds.y = 220);
        rig.screen.with(|s| s.elements[1].bounds.y = 220);
        rig.adjust();
        assert_eq!(rig.said().unwrap(), "1 of 2 changes are there.");
        let pinned = rig.pinned();
        assert!(pinned.len() == 1 && pinned[0].contains("Save"), "{pinned:?}");
        // The newer copy is done and forgotten, and the older wish for the link does not come back.
        rig.adjust();
        assert_eq!(rig.said().unwrap(), "0 of 1 changes are there.");
        rig.screen.with(|s| s.elements[0].name = "Keep".into());
        rig.adjust();
        assert_eq!(rig.said().unwrap(), "Every change is there.");
        rig.adjust();
        assert_eq!(rig.said(), None);
    }

    #[test]
    fn what_cannot_be_checked_is_never_called_done() {
        let rig = Rig::page();
        rig.screen.with(|s| s.elements.push(part(3, "Button", "", PixelRect::new(40, 200, 80, 40))));
        rig.copy(|page| page.elements.retain(|e| e.text.as_deref() != Some("")));
        rig.adjust();
        assert_eq!(rig.said().unwrap(), "1 change can't be checked.");
    }

    #[test]
    fn a_copy_with_only_a_note_is_not_counted_as_changes() {
        let rig = Rig::page();
        rig.copy(|page| page.notes.push(MockupNote { text: "Warmer".into(), area: None, pictures: vec![], ring: vec![] }));
        rig.adjust();
        assert_eq!(rig.said().unwrap(), "What to look at is pinned on the page.");
        assert_eq!(rig.pinned(), ["Warmer"]);
    }

    #[test]
    fn the_line_above_the_page_never_says_more_than_was_seen() {
        assert_eq!(say(0, 0, 0, false), None);
        assert_eq!(say(2, 2, 0, false).unwrap(), "Every change is there.");
        assert_eq!(say(2, 2, 0, true).unwrap(), "2 of 2 changes are there.");
        assert_eq!(say(1, 2, 1, true).unwrap(), "1 of 2 changes are there. 1 change can't be checked.");
        assert_eq!(say(2, 2, 3, false).unwrap(), "2 of 2 changes are there. 3 changes can't be checked.");
    }

    #[test]
    fn a_page_part_that_gives_up_by_itself_is_an_error_and_not_the_user_calling_it_off() {
        let rig = Rig::page();
        rig.screen.with(|s| s.window_fails = Some(Fail::Cancelled));
        assert_eq!(rig.adjuster.adjust(&Cancel::new()), Err(Fail::Cancelled));
        let called_off = Cancel::new();
        called_off.cancel();
        assert_eq!(rig.adjuster.adjust(&called_off), Err(Fail::Cancelled));
        assert_eq!(rig.outcomes.with(|o| o.clone()), [Fact::from("error"), Fact::from("cancelled")]);
    }
}
