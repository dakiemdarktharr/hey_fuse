//! Turns parsed tags into events, checking every number and id against the image and control list that were sent.

use std::collections::BTreeMap;

use fuse_contracts::{
    BrainEvent, BrainRequest, DesignAdvisor, DesignApp, DesignFlaw, DesignReview, EditPlan, EditStep, Fail, MarkKind, Outcome, PixelRect,
    PointTarget, ScreenMark, Screenshot, UiElement,
};

use crate::json::{self, Json};
use crate::region_image::{round, to_image};
use crate::reply_parser::{Part, ReplyParser};
use crate::review_stream::{self, ReviewStream};
use crate::text::{length, lower};

const COLORS: [(&str, &str); 6] =
    [("red", "#E5484D"), ("orange", "#F76B15"), ("yellow", "#FFC53D"), ("green", "#30A46C"), ("blue", "#0090FF"), ("purple", "#8E4EC6")];

const MARKS: [(&str, MarkKind); 6] = [
    ("CIRCLE", MarkKind::Circle),
    ("BOX", MarkKind::Box),
    ("ARROW", MarkKind::Arrow),
    ("UNDERLINE", MarkKind::Underline),
    ("HIGHLIGHT", MarkKind::Highlight),
    ("NOTE", MarkKind::Note),
];

const SECOND_REVIEW: &str = "The answer has a second review, which could replace flaws the user already acted on.";

/// Where the events of an answer go, one after another.
pub type On<'a> = &'a mut dyn FnMut(BrainEvent);

pub struct ReplyReader<'a> {
    request: &'a BrainRequest,
    /// What Claude sees: the request's own screenshot, or a crop of it.
    image: Option<&'a Screenshot>,
    is_crop: bool,
    controls: &'a [&'a UiElement],
    advisor: &'a dyn DesignAdvisor,
    report: &'a dyn Fn(String),
    parser: ReplyParser,
    review: ReviewStream,
    shown: Option<DesignReview>,
    is_reviewed: bool,
}

impl<'a> ReplyReader<'a> {
    pub fn new(
        request: &'a BrainRequest,
        image: Option<&'a Screenshot>,
        is_crop: bool,
        controls: &'a [&'a UiElement],
        advisor: &'a dyn DesignAdvisor,
        report: &'a dyn Fn(String),
    ) -> Self {
        let (parser, review) = Default::default();
        Self { request, image, is_crop, controls, advisor, report, parser, review, shown: None, is_reviewed: false }
    }

    pub fn push(&mut self, chunk: &str, on: On) -> Outcome<()> {
        let parts = self.parser.push(chunk);
        self.read(parts, on)
    }

    pub fn finish(&mut self, on: On) -> Outcome<()> {
        let parts = self.parser.finish();
        self.read(parts, on)
    }

    fn read(&mut self, parts: Vec<Part>, on: On) -> Outcome<()> {
        for part in parts {
            match part {
                Part::Text(text) => on(BrainEvent::TextDelta(text)),
                Part::Block { name, body } => on(self.read_block(name, &body).map_err(|e| unusable(format!("[{name}] {e}")))?),
                Part::Unfinished { name, is_block: true } => return Err(unusable(format!("The answer ended inside [{name}]."))),
                Part::Unfinished { name, .. } => (self.report)(format!("The answer ended inside [{name}:")),
                // A bad pointer is dropped rather than drawn in the wrong place; the sentence next to it still stands.
                Part::Tag { name, body } => match self.read_tag(name, &body) {
                    Some(event) => on(event),
                    None => (self.report)(format!("Unusable {name} tag of {} characters.", length(&body))),
                },
            }
        }
        if let Some(("REVIEW", piece)) = self.parser.open_block() {
            if self.is_reviewed {
                return Err(unusable(SECOND_REVIEW.into()));
            }
            if let Some(so_far) = self.review.add(piece)
                && let Some(shown) = self.read_so_far(&so_far)
            {
                on(shown);
            }
        }
        Ok(())
    }

    /// A review takes many seconds to write, so each part is shown as soon as it is complete. Every event holds all of it so far.
    /// None when nothing usable was added: the whole block decides later whether the answer is damaged.
    fn read_so_far(&mut self, json: &str) -> Option<BrainEvent> {
        let review = self.advisor.parse_review(json, self.image?).ok()?;
        if let Some(old) = &self.shown
            && old.flaws == review.flaws
            && (old.palettes.len(), old.ideas.len()) == (review.palettes.len(), review.ideas.len())
        {
            return None;
        }
        self.shown = Some(review.clone());
        Some(BrainEvent::Suggestions(review))
    }

    fn read_review(&mut self, body: &str) -> Result<BrainEvent, String> {
        if self.is_reviewed {
            return Err(SECOND_REVIEW.into());
        }
        self.is_reviewed = true;
        let json = review_stream::whole(body)?;
        let review = self.advisor.parse_review(json, self.image.ok_or("A review needs a screenshot.")?)?;
        // The user may already have asked for the flaws on screen to be fixed.
        if self.shown.as_ref().is_some_and(|shown| !keeps_flaws(&shown.flaws, &review.flaws)) {
            return Err("The finished review has other flaws than the ones already shown.".into());
        }
        Ok(BrainEvent::Suggestions(review))
    }

    fn read_tag(&self, name: &str, body: &str) -> Option<BrainEvent> {
        let image = self.image?;
        let mut body = body;
        let mut color = None;
        if let Some((before, last)) = body.rsplit_once('|') {
            let last = lower(last.trim());
            color = COLORS.iter().find(|(name, _)| *name == last).map(|(_, hex)| (*hex).to_owned());
            if color.is_some() {
                body = before;
            }
        }
        let (place, label) = body.split_once(':').unwrap_or((body, ""));
        let (place, label) = (place.trim(), label.trim());

        if name == "POINT" {
            if let Some(id) = place.strip_prefix('#') {
                let id = number(id)?;
                let control = self.controls.iter().find(|control| control.id == id)?;
                let bounds = to_image(image, control.bounds)?;
                let label = if label.is_empty() { &control.name } else { label };
                return self.point(Some(id), bounds, label);
            }
            let [x, y] = numbers(place)?;
            return if x < image.width && y < image.height { self.point(None, PixelRect::new(x, y, 1, 1), label) } else { None };
        }
        let [x, y, w, h] = numbers(place)?;
        // A box may run slightly past the edge; one that starts outside or has no size is wrong.
        if x >= image.width || y >= image.height || w == 0 || h == 0 {
            return None;
        }
        let bounds = PixelRect::new(x, y, w.min(image.width - x), h.min(image.height - y));
        let kind = MARKS.iter().find(|(mark, _)| *mark == name)?.1;
        let text = if label.is_empty() { None } else { Some(label.to_owned()) };
        Some(BrainEvent::Mark(ScreenMark { kind, bounds: self.to_original(bounds)?, text, color_hex: color }))
    }

    fn point(&self, element_id: Option<i32>, bounds: PixelRect, label: &str) -> Option<BrainEvent> {
        Some(BrainEvent::Point(PointTarget { element_id, image_point: self.to_original(bounds)?.center(), label: label.into() }))
    }

    /// Reviews look at a crop, but points and marks are promised in pixels of the request's own screenshot.
    fn to_original(&self, r: PixelRect) -> Option<PixelRect> {
        if !self.is_crop {
            return Some(r);
        }
        let (original, image) = (&self.request.screen.as_ref()?.screenshot, self.image?);
        let s = image.screen_bounds;
        let along = |at: i32, size: i32, own: i32, own_size: i32, pixels: i32| {
            let scale = f64::from(own_size) / f64::from(pixels);
            let first = own + round(f64::from(at) * scale);
            (first, (own + round(f64::from(at + size) * scale) - first).max(1))
        };
        let (x, width) = along(r.x, r.width, s.x, s.width, image.width);
        let (y, height) = along(r.y, r.height, s.y, s.height, image.height);
        to_image(original, PixelRect::new(x, y, width, height))
    }

    fn read_block(&mut self, name: &str, body: &str) -> Result<BrainEvent, String> {
        if name == "REVIEW" {
            return self.read_review(body);
        }
        // A problem names the place only, because the words around it are Claude's.
        let json = json::parse(body)?;
        if name == "PLAN" { self.read_plan(&json, body) } else { read_image(&json) }
    }

    fn read_plan(&self, json: &Json, body: &str) -> Result<BrainEvent, String> {
        let mut steps = vec![];
        for step in json.field("steps")?.list().ok_or("\"steps\" is not a list.")? {
            let mut arguments = BTreeMap::new();
            if let Some(given) = step.get("arguments") {
                for (name, value) in given.fields().ok_or("\"arguments\" is not an object.")? {
                    let value = value.text().unwrap_or_else(|| value.raw(body)).to_owned();
                    if arguments.insert(name.clone(), value).is_some() {
                        return Err("An argument is given twice.".into());
                    }
                }
            }
            steps.push(EditStep { description: required(step, "description")?, action: required(step, "action")?, arguments });
        }
        if steps.is_empty() {
            return Err("The plan has no steps.".into());
        }
        let app = self.request.screen.as_ref().map_or(DesignApp::Unknown, |screen| screen.app.app);
        Ok(BrainEvent::Plan(EditPlan { summary: required(json, "summary")?, app, steps }))
    }
}

fn read_image(json: &Json) -> Result<BrainEvent, String> {
    let flag = |name: &str| json.field(name)?.bool().ok_or_else(|| format!("\"{name}\" is not true or false."));
    Ok(BrainEvent::ImageNeeded { prompt: required(json, "prompt")?, portrait: flag("portrait")?, uses_screen: flag("usesScreen")? })
}

fn required(json: &Json, name: &str) -> Result<String, String> {
    let value = json.field(name)?;
    let text = if value.is_null() { "" } else { value.text().ok_or_else(|| format!("\"{name}\" is not text."))? };
    if text.trim().is_empty() { Err(format!("\"{name}\" is empty.")) } else { Ok(text.into()) }
}

/// The reasons are written after the flaws, so a flaw shown early may gain them. Nothing else about it may change.
fn keeps_flaws(shown: &[DesignFlaw], whole: &[DesignFlaw]) -> bool {
    shown.len() == whole.len()
        && shown.iter().zip(whole).all(|(shown, whole)| {
            shown == whole
                || shown.why.is_empty()
                    && shown.principle.is_empty()
                    && *shown == DesignFlaw { why: String::new(), principle: String::new(), ..whole.clone() }
        })
}

/// Digits only: no sign, space or fraction.
fn number(text: &str) -> Option<i32> {
    if text.bytes().all(|b| b.is_ascii_digit()) { text.parse().ok() } else { None }
}

fn numbers<const COUNT: usize>(text: &str) -> Option<[i32; COUNT]> {
    let numbers: Option<Vec<i32>> = text.split(',').map(|piece| number(piece.trim())).collect();
    numbers?.try_into().ok()
}

fn unusable(detail: String) -> Fail {
    Fail::new("The answer came back damaged, so Fuse can't use it. Ask again.", detail)
}
