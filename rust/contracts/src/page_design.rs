use crate::{Cancel, LayoutIdea, Outcome, PixelPoint, PixelRect, Png, Screenshot};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageBrief {
    /// What the page is for, as the user said it.
    pub request: String,
    /// What the user said about how it should be, such as "don't make it slop", oldest first.
    pub guidelines: Vec<String>,
    /// The window the user had in front, when the request is about it.
    pub open: Option<Png>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PageIdea {
    /// What to look for on design sites. Comes first, so the sites can open while the layouts are drawn.
    Search(String),
    Layout(LayoutIdea),
}

/// What the user chose to go by.
#[derive(Clone, Debug, PartialEq)]
pub struct PageDirection {
    pub like: Reference,
    /// The colours and the font they picked beside it, in their voice. What they left alone is not in here, and is Fuse's to choose.
    pub wishes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reference {
    /// One of the layouts Fuse drew.
    Layout(LayoutIdea),
    Picture {
        /// Something the user pasted, or a part of a design site.
        png: Png,
        /// The user pasted it, so it is followed closely. A site's picture only gives the direction.
        is_theirs: bool,
    },
}

/// A finished page as a drawing that design apps open as shapes and text.
#[derive(Clone, Debug, PartialEq)]
pub struct PageDesign {
    /// Already checked: only shapes, text and plain attributes.
    pub svg: String,
    pub width: i32,
    pub height: i32,
    /// One short line for the user: what it is, or what changed.
    pub summary: String,
}

#[derive(Clone, Debug)]
pub struct PageChange {
    pub brief: PageBrief,
    pub current: PageDesign,
    /// The current page, drawn by Fuse.
    pub current_png: Png,
    /// What to change, oldest first.
    pub notes: Vec<String>,
    /// The part of the screen the user circled, where the first note belongs.
    pub circled: Option<Screenshot>,
    /// What the page should be like, to compare with.
    pub reference: Option<PageDirection>,
    /// Put Fuse's own mascot and name on the page; Fuse draws them itself where the page leaves room.
    pub add_fuse: bool,
}

pub trait PageDesigner: Send + Sync {
    fn ideas(&self, brief: &PageBrief, cancel: &Cancel, on: &mut dyn FnMut(PageIdea)) -> Outcome<()>;
    fn draw(&self, brief: &PageBrief, direction: &PageDirection, cancel: &Cancel) -> Outcome<PageDesign>;
    fn revise(&self, change: &PageChange, cancel: &Cancel) -> Outcome<PageDesign>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum IdeasEvent {
    /// The user picked a layout, the page they were looking at, or a picture of their own. The window has closed.
    Chosen(PageDirection),
    /// The user closed it without choosing.
    Dismissed,
}

/// The window with design ideas, three fifths of the screen wide and high: Fuse's own layouts, and design sites opened for what the
/// user is making. Its events are [`IdeasEvent`].
pub trait IdeasWindow: Send + Sync {
    /// Opens it empty, over the monitor at this place, or empties the one that is open.
    fn open(&self, near: PixelPoint);
    fn add_layout(&self, idea: LayoutIdea);
    /// Opens the design sites on these words.
    fn search(&self, query: &str);
    /// No more layouts will come. None when all went well.
    fn end_layouts(&self, problem: Option<&str>);
    fn close(&self);
    /// Picks what lies in this part of the screen, as if the user had pasted a picture from there.
    fn pick(&self, region: PixelRect);
    /// Where it is on the screen, or None while it is closed: a loop drawn in there picks what is in it.
    fn bounds(&self) -> Option<PixelRect>;
}
