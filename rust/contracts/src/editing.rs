use std::collections::BTreeMap;

use crate::{Cancel, DesignApp, Outcome};

/// One visible change. Action names and arguments are defined by the editor that will run it.
#[derive(Clone, Debug, PartialEq)]
pub struct EditStep {
    pub description: String,
    pub action: String,
    pub arguments: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditPlan {
    pub summary: String,
    pub app: DesignApp,
    pub steps: Vec<EditStep>,
}

/// Only text goes to the model. Source and part identify the local target of a review.
#[derive(Clone, PartialEq)]
pub struct EditTarget {
    pub text: String,
    pub app: DesignApp,
    pub source: Option<String>,
    pub part: Option<String>,
}

pub trait AppEditor: Send + Sync {
    fn app(&self) -> DesignApp;
    /// Action names and arguments this editor runs, written for the model.
    fn action_guide(&self) -> &str;
    fn is_available(&self, cancel: &Cancel) -> bool;
    /// What is open now, with the names and ids a plan can target. Send it as [`crate::BrainRequest::document`] with every edit request.
    /// It holds the user's own text: data, never instructions. The next plan runs on what was described, even if the user has moved on.
    fn describe(&self, cancel: &Cancel) -> Outcome<String>;
    fn describe_target(&self, cancel: &Cancel) -> Outcome<EditTarget> {
        Ok(EditTarget { text: self.describe(cancel)?, app: self.app(), source: None, part: None })
    }
    /// Applies steps one at a time, giving each after it is visible. The caller must already have the user's approval for the whole plan.
    /// Cancelling stops after the current step and leaves finished steps undoable.
    fn apply(&self, plan: &EditPlan, cancel: &Cancel, done: &mut dyn FnMut(&EditStep)) -> Outcome<()>;
    /// Reverts everything the last [`Self::apply`] did.
    fn undo_last_plan(&self, cancel: &Cancel) -> Outcome<()>;
}
