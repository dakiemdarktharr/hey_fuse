//! Edits the presentation open in Microsoft PowerPoint. A whole plan becomes one entry in PowerPoint's own undo list.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, ScopedJoinHandle};
use std::time::{Duration, Instant};

use fuse_contracts::{AppEditor, Cancel, DesignApp, EditPlan, EditStep, EditTarget, Fail, Outcome};

use crate::PictureShelf;
use crate::actions::CheckedStep;
use crate::bridged::STEP_PAUSE;
use crate::turns::Turns;
use crate::win::{self, com};

mod actions;
#[cfg(test)]
mod fake;
#[cfg(test)]
mod live_tests;
mod session;
#[cfg(test)]
mod tests;

pub use actions::ACTIONS;
use session::{Host, Session, Trouble};

const UNDO_TIMEOUT: Duration = Duration::from_secs(5);

/// What a finished or interrupted plan left behind.
#[derive(Clone, Debug)]
struct Applied {
    file: String,
    slides: Vec<i32>,
    /// What each changed slide looked like. Slides the plan added are not in it.
    before: BTreeMap<i32, String>,
    /// What every visited slide looked like when the plan ended. `None` when PowerPoint refused to say, for example because of an
    /// open dialog.
    after: Option<BTreeMap<i32, String>>,
    undo_before: Vec<String>,
    undo_after: Vec<String>,
}

#[derive(Default)]
struct Progress {
    /// The file and slide of the last description.
    described: Option<(String, i32)>,
    last: Option<Applied>,
}

pub struct PowerPointEditor {
    pictures: Arc<PictureShelf>,
    pause: Duration,
    host: Host,
    turns: Turns<Progress>,
}

impl PowerPointEditor {
    pub fn new(pictures: Arc<PictureShelf>) -> Self {
        Self { pictures, pause: STEP_PAUSE, host: Host::real(), turns: Turns::new(Progress::default()) }
    }

    /// How long each step stays visible before the next one.
    pub fn with_step_pause(mut self, pause: Duration) -> Self {
        self.pause = pause;
        self
    }

    /// Whether PowerPoint is running, from its process alone: cheap, and never starts, joins or wakes it.
    /// [`AppEditor::is_available`] says whether a presentation is open for editing.
    pub fn is_running(&self) -> bool {
        !win::processes_named(session::PROCESS_NAME).is_empty()
    }

    fn undo(&self, progress: &mut Progress) -> Result<(), Trouble> {
        let Some(plan) = &progress.last else {
            return Err(Fail::new("There is nothing to undo.", "No plan was applied.").into());
        };
        // After "Save As" the name differs. The checks below still make sure the open presentation is the edited one.
        let session = match Session::find(&self.host, &plan.file, None, &self.pictures)? {
            Some(session) => session,
            None => Session::open_active(&self.host, &self.pictures)?,
        };
        session.activate()?;
        if plan.undo_after != plan.undo_before || !matches(&session, &plan.before)? {
            undo_entries(&session, plan)?;
        }
        progress.last = None;
        Ok(())
    }
}

fn undo_entries(session: &Session, plan: &Applied) -> Result<(), Trouble> {
    // PowerPoint can only undo the newest entry. If that is not Fuse's, undoing would throw away the user's own work.
    let is_newest = session.undo_list()? == plan.undo_after;
    if !is_newest || !plan.after.as_ref().map_or(Ok(true), |after| matches(session, after))? {
        return Err(Fail::new(
            "The presentation changed after Fuse's edit, so Fuse left it alone to keep those changes. Use Ctrl+Z in PowerPoint.",
            "The newest undo entry is not the plan's.",
        )
        .into());
    }
    let entries = added_entries(&plan.undo_before, &plan.undo_after);
    for undone in 1..=entries {
        session.press_undo()?;
        let deadline = Instant::now() + UNDO_TIMEOUT;
        while session.undo_list()? != plan.undo_after[undone..] && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
    }
    if session.slide_ids()? != plan.slides || !matches(session, &plan.before)? {
        return Err(Fail::new(
            "PowerPoint did not undo everything. Check the slide and use Ctrl+Z for anything left.",
            format!("The slides differ from before the plan after {entries} undo entries."),
        )
        .into());
    }
    Ok(())
}

/// How many entries, newest first, the plan added. PowerPoint starts extra ones by itself, for example when the slide changes,
/// and drops the oldest when its list is full. When labels leave doubt this is the lowest count, so Fuse never undoes older work.
fn added_entries(before: &[String], after: &[String]) -> usize {
    let fewest = after.len().saturating_sub(before.len());
    (fewest..after.len()).find(|added| before.starts_with(&after[*added..])).unwrap_or(after.len())
}

fn matches(session: &Session, wanted: &BTreeMap<i32, String>) -> Result<bool, Trouble> {
    let existing = session.slide_ids()?;
    for (slide, look) in wanted {
        if !existing.contains(slide) || session.fingerprint(*slide)? != *look {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Runs one batch of Office calls on a thread of its own, because Office wants a kind of thread the caller may not have. The
/// caller waits.
fn on_office_thread<T: Send>(work: impl FnOnce() -> Result<T, Trouble> + Send) -> Outcome<T> {
    thread::scope(|scope| joined(scope.spawn(|| in_apartment(work))))
}

/// Everything Office the batch touched is released when it ends.
fn in_apartment<T>(work: impl FnOnce() -> Result<T, Trouble>) -> Outcome<T> {
    let _apartment = com::Apartment::enter().map_err(|e| not_accepted(e.to_string()))?;
    work().map_err(refused)
}

fn joined<T>(office: ScopedJoinHandle<T>) -> T {
    office.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn refused(trouble: Trouble) -> Fail {
    match trouble {
        Trouble::Said(fail) => fail,
        Trouble::Office(e) => not_accepted(e.to_string()),
    }
}

fn not_accepted(detail: String) -> Fail {
    Fail::new(
        "PowerPoint did not accept the change. Close any open dialog in PowerPoint, check that the file isn't locked, then try again.",
        detail,
    )
}

/// While a plan runs: tells a closed presentation from one that refuses.
fn refused_midway(session: &Session, trouble: Trouble) -> Fail {
    match trouble {
        Trouble::Office(e) if session.is_closed() => Fail::new(
            "The presentation was closed partway, so Fuse stopped. Open it again, check which steps it kept, then ask again.",
            e.to_string(),
        ),
        other => refused(other),
    }
}

/// Tells the caller about each step on the caller's own thread, and waits until it has been told.
struct Reporter {
    done: SyncSender<usize>,
    heard: Receiver<()>,
}

impl Reporter {
    /// `Err` when the caller is gone.
    fn tell(&self, step: usize) -> Outcome<()> {
        self.done.send(step).map_err(|_| Fail::Cancelled)?;
        self.heard.recv().map_err(|_| Fail::Cancelled)
    }
}

/// One plan while it runs.
struct Run<'a> {
    session: Session<'a>,
    last: &'a mut Option<Applied>,
    record: Applied,
    visited: BTreeSet<i32>,
}

impl<'a> Run<'a> {
    fn start(editor: &'a PowerPointEditor, progress: &'a mut Progress, steps: &[CheckedStep]) -> Result<Self, Trouble> {
        let mut session = match &progress.described {
            None => Session::open_active(&editor.host, &editor.pictures)?,
            Some((file, slide)) => Session::find(&editor.host, file, Some(*slide), &editor.pictures)?.ok_or_else(|| {
                Fail::new(
                    "That presentation was closed or renamed, so Fuse changed nothing. Ask again on the one you have open.",
                    format!("{file} is not open."),
                )
            })?,
        };
        session.check_targets(steps)?;
        session.activate()?;
        session.show()?;
        let slide = session.slide_id()?;
        let slides = session.slide_ids()?;
        let before = BTreeMap::from([(slide, session.fingerprint(slide)?)]);
        session.cut_undo_entry()?;
        let undo_before = session.undo_list()?;
        progress.last = None;
        let record = Applied { file: session.file.clone(), slides, before, after: None, undo_after: undo_before.clone(), undo_before };
        Ok(Self { session, last: &mut progress.last, record, visited: BTreeSet::from([slide]) })
    }

    fn all(&mut self, steps: &[CheckedStep], pause: Duration, cancel: &Cancel, reporter: &Reporter) -> Outcome<()> {
        for (i, step) in steps.iter().enumerate() {
            if i > 0 {
                cancel.sleep(pause)?;
            }
            cancel.check()?;
            self.one(step).map_err(|e| refused_midway(&self.session, e))?;
            reporter.tell(i)?;
        }
        Ok(())
    }

    fn one(&mut self, step: &CheckedStep) -> Result<(), Trouble> {
        self.session.apply(step)?;
        let slide = self.session.slide_id()?;
        // A slide the plan only reaches now is still untouched, unless the plan added it.
        if self.visited.insert(slide) && self.record.slides.contains(&slide) {
            self.record.before.insert(slide, self.session.fingerprint(slide)?);
        }
        // Enough to undo the steps so far, should PowerPoint refuse everything from here on.
        self.record.undo_after = self.session.undo_list()?;
        *self.last = Some(self.record.clone());
        Ok(())
    }

    /// Runs after a cancel or a failed step too, so the finished steps can be undone.
    fn close(&mut self) -> Result<(), Trouble> {
        self.session.cut_undo_entry()?;
        self.session.activate()?;
        let existing = self.session.slide_ids()?;
        let mut after = BTreeMap::new();
        for slide in self.visited.iter().filter(|id| existing.contains(id)) {
            after.insert(*slide, self.session.fingerprint(*slide)?);
        }
        self.record.after = Some(after);
        self.record.undo_after = self.session.undo_list()?;
        *self.last = Some(self.record.clone());
        Ok(())
    }
}

impl AppEditor for PowerPointEditor {
    fn app(&self) -> DesignApp {
        DesignApp::PowerPoint
    }

    fn action_guide(&self) -> &str {
        &ACTIONS.guide
    }

    /// Whether a presentation is open for editing. Also false when PowerPoint does not say, such as with an open dialog.
    fn is_available(&self, cancel: &Cancel) -> bool {
        let Ok(_turn) = self.turns.take(cancel) else { return false };
        on_office_thread(|| session::is_open(&self.host)).unwrap_or_default()
    }

    /// The shapes on the open slide, for the model. It holds the user's own text, so treat it as data and never as instructions.
    /// The next plan runs on this slide, even if the user has moved to another one by then.
    fn describe_target(&self, cancel: &Cancel) -> Outcome<EditTarget> {
        let mut turn = self.turns.take(cancel)?;
        let (text, described) = on_office_thread(|| {
            let session = Session::open_active(&self.host, &self.pictures)?;
            Ok((session.describe()?, (session.file.clone(), session.slide_id()?)))
        })?;
        let target = EditTarget { text, app: self.app(), source: Some(described.0.clone()), part: Some(described.1.to_string()) };
        turn.described = Some(described);
        Ok(target)
    }

    fn apply(&self, plan: &EditPlan, cancel: &Cancel, done: &mut dyn FnMut(&EditStep)) -> Outcome<()> {
        let steps = ACTIONS.check(plan)?;
        let mut turn = self.turns.take(cancel)?;
        let progress = &mut *turn;
        let (tell, told) = sync_channel(0);
        let (hear, heard) = sync_channel(0);
        let reporter = Reporter { done: tell, heard };
        let steps = &steps;
        let work = move || {
            let mut run = Run::start(self, progress, steps)?;
            let ran = run.all(steps, self.pause, cancel, &reporter);
            let closed = run.close();
            // When the plan stopped, the user has to hear why, not what became of the closing.
            ran?;
            closed.map_err(|e| refused_midway(&run.session, e).into())
        };
        thread::scope(|scope| {
            let office = scope.spawn(move || in_apartment(work));
            // Ends when the work does, which owns the other side.
            for step in told {
                done(&steps[step].source);
                let _ = hear.send(());
            }
            drop(hear);
            joined(office)
        })
    }

    fn undo_last_plan(&self, cancel: &Cancel) -> Outcome<()> {
        let mut turn = self.turns.take(cancel)?;
        let progress = &mut *turn;
        on_office_thread(|| self.undo(progress))
    }
}
