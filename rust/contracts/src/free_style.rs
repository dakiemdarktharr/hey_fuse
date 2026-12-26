use crate::{Cancel, ForegroundApp, Outcome, PixelPoint, Png, Screenshot, UiElement};

/// Fuse marks every key and mouse event it makes itself, so its hooks can tell them from the user's.
pub const OWN_INPUT_MARKER: usize = 0x4655_5345;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserInputKind {
    Key,
    Escape,
    Button,
    Wheel,
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserInput {
    pub kind: UserInputKind,
    pub at: PixelPoint,
}

/// What the user themselves does with the keyboard and mouse, never what Fuse does. Which key it was is not told, except Esc.
pub trait UserInputWatch: Send + Sync {
    /// Calls `on` in order on a background thread until the returned guard is dropped.
    fn watch(&self, on: Box<dyn FnMut(UserInput) + Send>) -> Box<dyn Send>;
}

/// One look at the screen while FreeStyle works.
#[derive(Clone, Debug)]
pub struct FreeStyleTurn {
    /// What to reach, in the user's or Fuse's own words.
    pub goal: String,
    /// The screen now. Places in the answer are pixels of this image.
    pub screen: Screenshot,
    pub app: ForegroundApp,
    pub elements: Vec<UiElement>,
    /// What became of each line of the previous turn, oldest first.
    pub results: Vec<String>,
    /// The picture the work should end up looking like, if there is one. Sent once, with the first turn.
    pub target: Option<Png>,
    /// Whether the "paste" line is offered: Fuse holds a finished design to put on the canvas.
    pub has_paste: bool,
    /// From 1. Turn 1 starts a new conversation.
    pub turn: u32,
}

/// Decides what to do next on the screen. Lines arrive one at a time, so the first is done while the rest is still being written.
pub trait FreeStyleBrain: Send + Sync {
    fn plan(&self, turn: &FreeStyleTurn, cancel: &Cancel, line: &mut dyn FnMut(String) -> Outcome<()>) -> Outcome<()>;
}
