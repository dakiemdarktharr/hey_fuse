use super::*;
use crate::commands::normalize;

/// "rebuild", alone or followed by how.
pub(super) fn is_asked_by(text: &str) -> bool {
    let said = normalize(text);
    REBUILD_WORDS.iter().any(|word| {
        let rest = said.strip_prefix(normalize(word).as_str());
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    })
}

impl Conductor {
    /// Opens the editor on the area just circled, or else the window in front.
    pub(super) fn rebuild(&self, note: &str, references: &[PathBuf], cancel: &Cancel) -> Outcome<()> {
        let (circled, review) = {
            let state = self.state();
            let circled = state.last_area.filter(|(_, at)| at.elapsed() < AREA_STAYS_FRESH);
            let is_newest = |review: &&LastReview| {
                review.at.elapsed() < AREA_STAYS_FRESH && state.last_area.is_none_or(|(_, at)| at <= review.at) && !state.is_demo
            };
            (circled, state.last_review.as_ref().filter(is_newest).cloned())
        };
        // Right after a review, the rebuild is of exactly what was reviewed, with its flaws pinned on it.
        if let Some(reviewed) = review {
            return self.open_mockup(reviewed.seen, note, references, reviewed.review.flaws, reviewed.project, cancel);
        }
        let parts = &self.parts;
        let source = match circled {
            Some((area, _)) => parts.circled(area.center(), area, cancel)?,
            None if (parts.active_window)().is_some() => parts.capture.capture_window((parts.active_handle)(), cancel)?,
            None => {
                parts.overlay.show_error("There's no window to rebuild. Click the window you want to adjust, then try again.");
                return Ok(());
            }
        };
        let project = (parts.active_title)().and_then(|(process, title)| project_key(&process, &title));
        self.open_mockup(source, note, references, vec![], project, cancel)
    }

    /// The button on a review: exactly what was reviewed, however long ago and whatever was circled since.
    pub(super) fn on_rebuild_reviewed(&self) {
        if self.says_it_is_a_sample() {
            return;
        }
        let Some(shown) = self.state().shown_review.clone() else { return };
        self.start(move |me, cancel| me.open_mockup(shown.seen, "", &[], shown.review.flaws, shown.project, cancel));
    }

    fn open_mockup(
        &self,
        source: Screenshot,
        note: &str,
        references: &[PathBuf],
        flaws: Vec<DesignFlaw>,
        project: Option<String>,
        cancel: &Cancel,
    ) -> Outcome<()> {
        let parts = &self.parts;
        parts.overlay.set_mood(MascotMood::Thinking);
        parts.overlay.show_progress(Some("Rebuilding it so you can adjust it…"), None);
        let started = Instant::now();
        let facts =
            [("from_review", (!flaws.is_empty()).into()), ("references", references.len().into()), ("has_note", (!note.is_empty()).into())];
        let request = RebuildRequest {
            source,
            focus: None,
            note: note.into(),
            references: references.into(),
            known_brand: self.known_brand(project.as_deref()),
        };
        let made = parts.mockups.rebuild(&request, cancel);
        // Whatever happened, the wait is over.
        parts.overlay.show_progress(None, None);
        let (outcome, end) = match made {
            Ok(mockup) => {
                self.state().mockup_project = project.clone();
                self.remember_brand(project.as_deref(), &mockup.brand);
                parts.overlay.show_mockup(mockup, flaws, None);
                ("ok", Ok(()))
            }
            Err(Fail::Cancelled) => ("cancelled", Err(Fail::Cancelled)),
            Err(e @ Fail::Because { .. }) => {
                (parts.log)(&e.to_string());
                if let Fail::Because { message, .. } = e {
                    parts.overlay.show_error(&message);
                }
                ("mockup_failed", Ok(()))
            }
        };
        let [review, count, has_note] = facts;
        (parts.track)("rebuild", &[review, count, has_note, ("ms", started.into()), ("outcome", outcome.into())]);
        end
    }

    /// A note from the editor. It runs beside other jobs: the editor is its own window and waits on its own cord.
    pub(super) fn on_revision(&self, revision: MockupRevision) {
        let (stop, project) = (self.notes.lock().unwrap().clone(), self.state().mockup_project.clone());
        self.beside(move |me| {
            let parts = &me.parts;
            let started = Instant::now();
            let outcome = match parts.mockups.revise(&revision, &stop) {
                // Nobody is left to tell.
                _ if stop.is_cancelled() => "cancelled",
                Ok(change) => {
                    me.remember_brand(project.as_deref(), &change.result.brand);
                    parts.overlay.update_mockup(change);
                    "ok"
                }
                Err(Fail::Cancelled) => {
                    parts.overlay.show_mockup_problem("Stopped.");
                    "cancelled"
                }
                Err(Fail::Because { message, detail }) => {
                    (parts.log)(&format!("{message} ({detail})"));
                    parts.overlay.show_mockup_problem(&message);
                    "mockup_failed"
                }
            };
            let is_focused = revision.focus.is_some() || !revision.focus_ids.is_empty();
            let facts = [
                ("focused", is_focused.into()),
                ("references", revision.references.len().into()),
                ("ms", started.into()),
                ("outcome", outcome.into()),
            ];
            (parts.track)("revision", &facts);
        });
    }

    pub(super) fn known_brand(&self, project: Option<&str>) -> Vec<String> {
        if !self.parts.settings.current().keep_brand {
            return vec![];
        }
        self.parts.brand.read(project).unwrap_or_else(|e| {
            (self.parts.log)(&format!("Could not read the brand: {e}"));
            vec![]
        })
    }

    fn remember_brand(&self, project: Option<&str>, lines: &[String]) {
        if !self.parts.settings.current().keep_brand {
            return;
        }
        if let Err(e) = self.parts.brand.remember(project, lines) {
            (self.parts.log)(&format!("Could not remember the brand: {e}"));
        }
    }
}
