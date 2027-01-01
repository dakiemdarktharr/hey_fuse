use crate::{Cancel, Outcome, PixelRect, Png, Screenshot};

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteColor {
    pub hex: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub name: String,
    pub colors: Vec<PaletteColor>,
    pub why: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FlawSeverity {
    #[default]
    Minor,
    Major,
    Critical,
}

/// A design problem and where it is, in image pixels of the reviewed region's crop, not the full screenshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesignFlaw {
    pub title: String,
    pub fix: String,
    pub severity: FlawSeverity,
    pub bounds: PixelRect,
    /// One short line: the principle and who it fails, shown when the user taps the flaw. Empty when the model gave none.
    pub why: String,
    /// A short stable name such as "contrast" or "alignment", used to count repeats in the private skill log. Empty when unknown.
    pub principle: String,
    /// Current page members of a row or column check, including those away from its pin.
    pub arrangement_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutIdea {
    pub title: String,
    pub why: String,
    /// Rendered locally as the thumbnail, so suggestions cost no image credits.
    pub preview_svg: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesignReview {
    pub ideas: Vec<LayoutIdea>,
    pub palettes: Vec<Palette>,
    pub flaws: Vec<DesignFlaw>,
}

/// What the user typed in the review's objection box to argue against one or more flaws, as written.
#[derive(Clone, Debug, PartialEq)]
pub struct Objection(pub String);

/// One message of the objection thread under a review, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectionTurn {
    pub from_user: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectionReply {
    /// Fuse's answer: one or two short sentences in English.
    pub text: String,
    /// Flaws the user may keep, numbered from 1 in the review's order. Fix leaves them out from now on.
    pub kept: Vec<i32>,
    /// A flaw Fuse still thinks should change; the box asks Keep or Fix for it, and the user's choice stays in the box.
    pub confirm: Option<i32>,
}

pub trait DesignAdvisor: Send + Sync {
    /// Facts measured from pixels (contrast, dominant colors, alignment), so the model does not have to guess them.
    fn measure(&self, region: &Screenshot, cancel: &Cancel) -> Outcome<String>;
    /// Validates and repairs model output. The error says why it cannot be used.
    fn parse_review(&self, json: &str, region: &Screenshot) -> Result<DesignReview, String>;
}

/// Draft is the cheap default; Final is used only when the user keeps a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageTier {
    Draft,
    Final,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageRequest {
    pub prompt: String,
    pub tier: ImageTier,
    pub references: Vec<Png>,
    pub mask: Option<Png>,
    pub portrait: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeneratedImage {
    pub png: Png,
    /// None when the source does not report a price, such as a signed-in Codex account.
    pub cost_usd: Option<f64>,
}

pub trait ImageGenerator: Send + Sync {
    fn is_configured(&self) -> bool;
    fn generate(&self, request: &ImageRequest, cancel: &Cancel) -> Outcome<GeneratedImage>;
}
