use std::path::PathBuf;

use crate::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MascotMood {
    Hidden,
    #[default]
    Idle,
    Listening,
    Thinking,
    Talking,
    Pointing,
    Happy,
    Confused,
    Wink,
    Surprised,
}

/// Fuse's three functions are Adjust, Ask and Terms. Review, which looks at the window the user is working in, and Region, which lets
/// them draw a loop without holding keys, are commands in the box that Ask opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuChoice {
    Ask,
    Review,
    Region,
    Adjust,
    Terms,
}

/// What the user does in Fuse's own windows. Raised on the UI thread; whoever listens returns quickly.
#[derive(Clone, Debug)]
pub enum OverlayEvent {
    IdeaChosen(LayoutIdea),
    /// The user picked an entry on the island.
    MenuChosen(MenuChoice),
    /// The user approved fixing these flaws from the review. No further confirmation is needed.
    FixRequested(Vec<DesignFlaw>),
    /// The user wants the review on the screen as a rebuild they can adjust. The panel is closed by then.
    RebuildRequested,
    /// The user finished the step being pointed at and wants the next one.
    NextStepRequested,
    CancelRequested,
    UndoRequested,
    NewConversationRequested,
    /// The user chose a command from the text box, by its [`CommandEntry::id`]. The typed text is discarded.
    CommandChosen(String),
    /// A diagnostics row was clicked, by its [`DiagnosticRow::action_id`].
    DiagnosticAction(String),
    CopyReportRequested,
    OpenLogRequested,
    MockupRevisionRequested(Box<MockupRevision>),
    /// An editor closed; counts only, raised whether or not usage stats are on.
    MockupClosed(MockupSession),
    /// The user copied a live page for their own AI: the page as it was, and as they want it. Fuse can check later whether it got there.
    MockupCopied {
        original: Box<Mockup>,
        wanted: Box<Mockup>,
    },
    /// A button in the Claude setup panel.
    ClaudeSetupChosen(ClaudeSetupAction),
    /// The user left the practice before its end.
    TutorialSkipped,
    /// The user sent text from the objection box under the open review.
    ObjectionSent(Objection),
}

/// Everything Fuse draws. Safe to call from any thread but the UI's own where it waits for the user. Never takes focus unless the user
/// types or clicks in it. Its events are [`OverlayEvent`].
pub trait Overlay: Send + Sync {
    fn set_cursor_glow(&self, on: bool);
    fn add_trail_point(&self, point: PixelPoint);
    fn clear_trail(&self);
    /// The user drew but did not close the loop, so nothing happens: the trail fades with a short hint instead of vanishing.
    fn show_missed_loop(&self);
    fn set_mood(&self, mood: MascotMood);
    /// Returns when Tia's cord has arrived.
    fn point_at(&self, target: PixelRect, label: &str, cancel: &Cancel) -> Outcome<()>;
    fn show_marks(&self, source: &Screenshot, marks: Vec<ScreenMark>);
    fn clear_marks(&self);
    /// Clears the previous reply and shows that Fuse is working until text arrives.
    fn begin_reply(&self);
    fn append_reply(&self, text: &str);
    /// Longer work with a cancel button, such as making a picture. None hides it. `done` is the share done from 0 to 1, when known.
    fn show_progress(&self, message: Option<&str>, done: Option<f64>);
    fn show_review(&self, review: DesignReview, region: Screenshot);
    /// Fuse's answer under the user's objection, in the box below the review. The flaws in [`ObjectionReply::kept`] are marked
    /// kept and left out of Fix. The thread stays until a new review replaces it.
    fn show_objection_reply(&self, reply: ObjectionReply);
    /// Small text box by the cursor that also accepts dropped files. None when dismissed.
    fn ask_for_text(&self, near: PixelPoint, cancel: &Cancel) -> Outcome<Option<TypedRequest>>;
    /// One approval for the whole plan.
    fn confirm_plan(&self, plan: &EditPlan, cancel: &Cancel) -> Outcome<bool>;
    /// Shows progress while a plan runs. When every step is finished, offers one undo for the whole plan.
    fn show_plan_progress(&self, plan: &EditPlan, finished_steps: usize);
    /// Shows the exact query before anything is sent. Dismissing means Deny.
    fn confirm_search(&self, query: &str, cancel: &Cancel) -> Outcome<SearchPermission>;
    /// Before a picture of the screen goes to the picture maker, another company than Claude's: shows exactly that picture and the
    /// words sent with it. Dismissing means no.
    fn confirm_picture(&self, picture: &Screenshot, prompt: &str, cancel: &Cancel) -> Outcome<bool>;
    /// One plain question before Fuse does something that reaches other people or loses something. Dismissing means no.
    fn confirm(&self, question: &str, cancel: &Cancel) -> Outcome<bool>;
    /// Dismissing means Discard.
    fn show_image(&self, image: &GeneratedImage, cancel: &Cancel) -> Outcome<ImageChoice>;
    /// The recreate-and-annotate board for large loops. None when dismissed.
    fn open_board(&self, context: &ScreenContext, region: PixelRect, cancel: &Cancel) -> Outcome<Option<ReferenceBoardResult>>;
    fn show_error(&self, message: &str);
    /// After a plan finished: the same area before and after, offered from the done bubble next to Undo. Both are crops in the same image pixels.
    fn offer_comparison(&self, before: Screenshot, after: Screenshot);
    /// While true, Undo is offered for the last plan, even after the done bubble has closed.
    fn set_undo_available(&self, available: bool);
    /// Once, on the first launch: how to call Fuse. `problems` lists what is not ready (such as Claude Code missing), plainly.
    fn show_welcome(&self, problems: Vec<String>);
    /// What the text box can do besides asking: matched as the user types, and the first ones offered in an empty box. Replaces the
    /// previous list. With `list_all` an empty box lists every command instead of two, for someone new to Fuse.
    fn set_commands(&self, commands: Vec<CommandEntry>, list_all: bool);
    /// The panel that connects Fuse to Claude Code, step by step. Calling it again moves it to the given step; None closes it.
    fn show_claude_setup(&self, setup: Option<ClaudeSetup>);
    /// The first-launch practice on a sample picture, one step at a time; None ends it.
    fn show_tutorial(&self, step: Option<TutorialStep>);
    /// Tia appears for a few seconds with one line, such as after an update, then goes back to rest.
    fn show_hello(&self, text: &str);
    /// The diagnostics panel. Rows with an action act when clicked; the panel has two buttons, copy report and open log.
    fn show_diagnostics(&self, rows: Vec<DiagnosticRow>);
    /// What was found out since, for the diagnostics panel. Nothing happens when the user has closed it or is looking at something else.
    fn update_diagnostics(&self, rows: Vec<DiagnosticRow>);
    /// Opens the editor on a rebuilt screen: elements can be moved, resized, retyped and given a motion; a loop drawn in it marks an
    /// area and opens the note box, which takes text and pasted pictures. The flaws are pinned where they are, in image pixels of the
    /// mockup's source; the pins are never part of the copied picture. `say` is one line in the editor's strip.
    fn show_mockup(&self, mockup: Mockup, flaws: Vec<DesignFlaw>, say: Option<&str>);
    /// As `show_mockup`, and waits. True once the editor is on the screen; false when it could not be drawn, which the user has then been
    /// told. Called off before the editor opened, it stays shut. Never called on the UI thread.
    fn open_mockup(&self, mockup: Mockup, flaws: Vec<DesignFlaw>, say: Option<&str>, cancel: &Cancel) -> Outcome<bool>;
    /// Replaces the editor's mockup with the changed one and shows the summary; the user's earlier version stays one undo away.
    fn update_mockup(&self, change: MockupChange);
    /// Ends the wait in the editor with a message; the mockup stays as it was.
    fn show_mockup_problem(&self, message: &str);
    /// The terminology window, over the monitor at this place.
    fn open_terms(&self, near: PixelPoint);
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypedRequest {
    pub text: String,
    /// Files dropped into the box.
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageChoice {
    Use,
    TryAgain,
    Discard,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceBoardResult {
    /// The arranged and annotated reference.
    pub image: Screenshot,
    /// Plain-language list of what was moved, deleted or noted.
    pub changes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandEntry {
    pub id: String,
    pub label: String,
    /// What the user may type for it, Vietnamese and English; matched accent- and case-blind from the start of a word.
    pub words: Vec<String>,
    /// Offered in an empty box when greater than 0, lower first, at most two. 0 means only when typed.
    pub empty_box_rank: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiagnosticRow {
    pub id: String,
    /// One plain line, such as "Claude Code 2.1, signed in".
    pub text: String,
    pub is_problem: bool,
    /// Raised as [`OverlayEvent::DiagnosticAction`] when the row is clicked; None for a row that only informs.
    pub action_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClaudeSetupStage {
    Checking,
    NotInstalled,
    Installing,
    NotSignedIn,
    SigningIn,
    Ready,
    Failed,
}

/// What the setup panel shows: one stage, its one action, and for Failed what went wrong.
#[derive(Clone, Debug, PartialEq)]
pub struct ClaudeSetup {
    pub stage: ClaudeSetupStage,
    /// Share of an install that is done, 0 to 1, when known.
    pub done: Option<f64>,
    /// What failed and what to do.
    pub problem: Option<String>,
    /// Claude Code's version once found.
    pub version: Option<String>,
}

/// Install runs Anthropic's official installer; SignIn opens Claude's sign-in in the browser; Later closes the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClaudeSetupAction {
    Install,
    SignIn,
    Retry,
    Later,
}

/// The practice: hold the keys, circle on the sample, then read the review. Done says where to find everything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TutorialStep {
    HoldKeys,
    Circle,
    ReadReview,
    Done,
}
