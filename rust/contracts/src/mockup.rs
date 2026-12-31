use std::path::PathBuf;
use std::time::Duration;

use crate::{Cancel, Outcome, PixelPoint, PixelRect, Png, Screenshot};

/// What an element of a rebuilt screen is, so the editor draws and moves it the right way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MockupKind {
    #[default]
    Box,
    Title,
    Text,
    Button,
    Input,
    Image,
    Icon,
    Line,
}

/// A short entrance animation the user can give an element and play back in the editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MockupMotion {
    #[default]
    None,
    Fade,
    SlideUp,
    SlideLeft,
    Scale,
    Pop,
}

/// One element of a rebuilt screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MockupElement {
    /// Stable within one mockup and kept by a revision, so the editor can follow each element across changes.
    pub id: String,
    pub kind: MockupKind,
    /// In image pixels of the mockup's source picture, the top-left at 0, 0; before turning.
    pub bounds: PixelRect,
    /// What it says, for titles, text, buttons and inputs.
    pub text: Option<String>,
    /// Background such as "#1F6FEB", or None.
    pub fill_hex: Option<String>,
    /// Text colour, or None for the editor's choice.
    pub text_hex: Option<String>,
    /// In image pixels; 0 when the element has no text.
    pub font_size: f64,
    pub corner_radius: f64,
    pub bold: bool,
    /// The editor shows that part of the source picture instead of drawing it, so real graphics stay as they are. A revision that
    /// moves the element keeps the pixels; one that changes its look sets this to false and describes it with `text`.
    pub uses_source_pixels: bool,
    /// Drawing order, higher on top.
    pub z: i32,
    pub motion: MockupMotion,
    /// Degrees it is turned around its middle, clockwise. Only in a live page.
    pub angle: f64,
    /// What it does on the live page, such as "button", "link" or "field"; None for what is only looked at.
    pub control: Option<String>,
}

/// Things the user put side by side, or one under another, in one step.
#[derive(Clone, Debug, PartialEq)]
pub struct MockupArrangement {
    pub ids: Vec<String>,
    pub is_column: bool,
    /// Where each of them was before, so switching back brings back the very layout it had.
    pub was: Vec<PixelRect>,
    /// The things of the row or column, each made of one or more of `ids`, such as a picture with its words under it.
    pub groups: Vec<Vec<String>>,
    /// Where each of them was put, as if what it lies on had never moved. Anywhere else, the user moved it there afterwards.
    pub put: Vec<PixelPoint>,
}

/// What the user wrote about a spot of a live page.
#[derive(Clone, Debug, PartialEq)]
pub struct MockupNote {
    pub text: String,
    /// In image pixels; None for a note about the whole page.
    pub area: Option<PixelRect>,
    /// Pictures they added as an example.
    pub pictures: Vec<PathBuf>,
    /// The line they drew round the spot, in image pixels, so the copied picture shows it as they drew it.
    pub ring: Vec<PixelPoint>,
}

/// An editable copy of what Fuse saw: the user moves, resizes and retypes elements, and asks Fuse to change them.
#[derive(Clone, Debug, PartialEq)]
pub struct Mockup {
    /// The picture it was rebuilt from; element bounds are in its image pixels.
    pub source: Screenshot,
    pub background_hex: String,
    pub elements: Vec<MockupElement>,
    /// What makes the design theirs and must survive changes, in English, such as "Blue logo #1F6FEB, 12 px corners".
    pub brand: Vec<String>,
    /// The page itself, taken apart without any AI: every element shows its own source pixels over the source picture, and
    /// `fill_hex` and `text_hex` are the colours measured there.
    pub is_live: bool,
    /// The title of the window a live page was in, to tell it from another document that looks alike. Kept in memory with the page's own
    /// picture for as long as that is; never in a brief, the log or the usage stats.
    pub window_title: Option<String>,
    pub arranged: Vec<MockupArrangement>,
    pub notes: Vec<MockupNote>,
}

/// What the user asked to change in the editor.
#[derive(Clone, Debug)]
pub struct MockupRevision {
    /// The mockup as it is now, after the user's own moves.
    pub current: Mockup,
    /// The editor's picture of `current`, the size of its source picture.
    pub current_png: Png,
    pub note: String,
    /// The area they circled, in image pixels. A hint about where to look, never a crop: the brain still sees everything.
    pub focus: Option<PixelRect>,
    /// Elements inside or touching the circled area.
    pub focus_ids: Vec<String>,
    /// Pictures they pasted or dropped, to take ideas from.
    pub references: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MockupChange {
    pub result: Mockup,
    /// One or two sentences in English saying what changed and what was kept for the brand.
    pub summary: String,
}

/// What a rebuild starts from.
#[derive(Clone, Debug)]
pub struct RebuildRequest {
    pub source: Screenshot,
    /// The circled area in image pixels, if any: rebuild everything, but take most care there.
    pub focus: Option<PixelRect>,
    pub note: String,
    /// Pasted pictures: the first rebuild already follows them, keeping the brand.
    pub references: Vec<PathBuf>,
    /// The project's brand as remembered from earlier work; the rebuild's [`Mockup::brand`] starts from it.
    pub known_brand: Vec<String>,
}

/// Turns a picture into an editable mockup and changes it on request.
pub trait MockupBrain: Send + Sync {
    fn rebuild(&self, request: &RebuildRequest, cancel: &Cancel) -> Outcome<Mockup>;
    fn revise(&self, revision: &MockupRevision, cancel: &Cancel) -> Outcome<MockupChange>;
}

/// For usage stats only: how one editor was used, as counts, raised once when it closes. Never what it showed or said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MockupSession {
    pub moves: u32,
    pub resizes: u32,
    pub retypes: u32,
    pub motions_set: u32,
    pub notes: u32,
    pub pins_done: u32,
    pub copies: u32,
    pub open: Duration,
}
