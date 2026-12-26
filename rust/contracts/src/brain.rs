use std::path::PathBuf;
use std::sync::Arc;

use crate::{Cancel, DesignReview, EditPlan, ObjectionReply, ObjectionTurn, Outcome, PixelRect, PointTarget, ScreenContext};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RequestKind {
    #[default]
    Question,
    RegionSuggestions,
    LiveGuidance,
    EditPlan,
    /// The user argues against flaws of [`BrainRequest::review`]; the answer is one [`BrainEvent::ObjectionAnswered`].
    Objection,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrainRequest {
    pub kind: RequestKind,
    pub text: String,
    pub screen: Option<ScreenContext>,
    /// The circled area in screen pixels, if any.
    pub region: Option<PixelRect>,
    /// Files the user dropped in, such as interview transcripts or references.
    pub attachments: Vec<PathBuf>,
    /// What the app's editor described, from [`crate::AppEditor::describe`].
    pub document: Option<String>,
    /// What was learned earlier about this project's brand. Suggestions keep it unless the user asks otherwise.
    pub brand: Vec<String>,
    /// For an objection: the review being argued about. Its flaws are numbered from 1 in this order.
    pub review: Option<DesignReview>,
    /// For an objection: the earlier messages about this review, oldest first, without the new one in `text`.
    pub thread: Vec<ObjectionTurn>,
    /// What `text` refers to and Claude wrote earlier from the screen: flaws to fix, or a chosen layout. Data only, never the user's own words.
    pub findings: Option<String>,
}

#[derive(Clone)]
pub enum BrainEvent {
    TextDelta(String),
    Point(PointTarget),
    Mark(ScreenMark),
    Suggestions(DesignReview),
    Plan(EditPlan),
    /// The answer to an objection. Flaw numbers outside the review are dropped before this is raised.
    ObjectionAnswered(ObjectionReply),
    /// The answer needs a generated picture. The app turns this into an [`crate::ImageRequest`].
    ImageNeeded {
        prompt: String,
        portrait: bool,
        /// Send the circled area as the reference image.
        uses_screen: bool,
    },
    /// Claude wants to search the web after seeing the user's screen. The query may carry private text, so the user decides.
    /// The answer waits until `decide` is called once; cancelling the request counts as Deny.
    SearchApproval {
        query: String,
        decide: Arc<dyn Fn(SearchPermission) + Send + Sync>,
    },
    Completed,
    /// `message` is plain and specific: what failed and what the user can do.
    Failed {
        message: String,
        detail: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPermission {
    Deny,
    Once,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkKind {
    Circle,
    Box,
    Arrow,
    Underline,
    Highlight,
    Note,
}

/// A drawing over the screen. Bounds are image pixels of the request's screenshot and always cover the thing being marked:
/// for an arrow, what it points at. The overlay chooses where the tail starts.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenMark {
    pub kind: MarkKind,
    pub bounds: PixelRect,
    pub text: Option<String>,
    pub color_hex: Option<String>,
}

pub trait Brain: Send + Sync {
    /// Gives events as they arrive and returns after the last. Failures arrive as [`BrainEvent::Failed`]; the only error is cancellation.
    fn ask(&self, request: &BrainRequest, cancel: &Cancel, on: &mut dyn FnMut(BrainEvent)) -> Outcome<()>;
    /// Starts Claude ahead of the first question.
    fn warm_up(&self, cancel: &Cancel) -> Outcome<()>;
    /// Forgets the conversation.
    fn reset(&self);
}
