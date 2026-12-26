//! Draws a mockup in image pixels of its source picture, the same way on screen, in the copied picture and in what Fuse is sent.

use std::collections::{HashMap, HashSet};
use std::fmt::Display;

use fuse_contracts::{Mockup, MockupElement, MockupKind, MockupMotion, PixelRect};
use fuse_ui::*;

use super::live_sheet::LiveSheet;
use crate::drawing::ink;
use crate::panels::controls::spec;

/// In seconds, as every time here.
pub const MOTION_LENGTH: f64 = 0.45;
pub const MOTION_STAGGER: f64 = 0.07;
const DEFAULT_INK: Color = Color::rgb(0x25, 0x24, 0x21);

/// What is drawn differently from the page at rest.
#[derive(Clone, Copy, Default)]
pub struct Now<'a> {
    /// Time since a motion playback began.
    pub playing: Option<f64>,
    /// The one element playing its motion; the others stay still. None plays the whole page, one after another.
    pub only: Option<&'a str>,
    /// An element drawn without its words, because they are being retyped over it.
    pub hidden: Option<&'a str>,
}

pub struct MockupArt {
    source: Image,
    /// Draws the page itself instead, for a mockup that is one.
    live: Option<LiveSheet>,
}

/// Says which element and which value cannot be drawn, so a broken mockup is never drawn as a guess.
pub fn check(mockup: &Mockup) -> Result<(), String> {
    let size = &mockup.source;
    if size.width <= 0 || size.height <= 0 {
        return Err(format!("The mockup's source picture is {} x {}.", size.width, size.height));
    }
    if parse(Some(&mockup.background_hex)).is_none() {
        return Err(format!("The mockup's background \"{}\" is not a colour such as #F4F0E6.", mockup.background_hex));
    }
    let mut ids = HashSet::new();
    for e in &mockup.elements {
        for (name, hex) in [("fill", &e.fill_hex), ("text colour", &e.text_hex)] {
            if let Some(hex) = hex.as_ref().filter(|hex| parse(Some(hex)).is_none()) {
                return Err(format!("Element {} has the {name} \"{hex}\", which is not a colour such as #1F6FEB.", e.id));
            }
        }
        if e.bounds.width <= 0 || e.bounds.height <= 0 {
            return Err(format!("Element {} is {} x {} pixels.", e.id, e.bounds.width, e.bounds.height));
        }
        if !ids.insert(&e.id) {
            return Err(format!("Two elements have the id {}.", e.id));
        }
    }
    Ok(())
}

/// Six digits, or eight with how solid it is first.
pub fn parse(hex: Option<&str>) -> Option<Color> {
    hex.filter(|h| matches!(h.trim().trim_start_matches('#').len(), 6 | 8)).and_then(Color::hex)
}

/// Dark words on light paper and light words on dark.
pub fn readable(under: Option<Color>) -> Color {
    let light = |c: Color| 0.2126 * c.r as f64 + 0.7152 * c.g as f64 + 0.0722 * c.b as f64;
    if under.is_some_and(|c| light(c) < 140.0) { Color::WHITE } else { DEFAULT_INK }
}

pub fn to_rect(r: PixelRect) -> Rect {
    rect(r.x as f64, r.y as f64, r.width as f64, r.height as f64)
}

/// The turn of an element around its own middle.
pub fn turn(e: &MockupElement) -> Matrix {
    if e.angle == 0.0 { Matrix::IDENTITY } else { Matrix::turn_at(e.angle, to_rect(e.bounds).center()) }
}

/// How far into its entrance an element is, this long after it started: how solid, and where.
pub fn motion(e: &MockupElement, time: f64) -> (f64, Matrix) {
    if e.motion == MockupMotion::None || time >= MOTION_LENGTH {
        return (1.0, Matrix::IDENTITY);
    }
    let p = (time / MOTION_LENGTH).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - p).powi(3);
    let r = to_rect(e.bounds);
    let grown = |scale: f64| Matrix::scale_at(scale, scale, r.center());
    match e.motion {
        MockupMotion::None | MockupMotion::Fade => (ease, Matrix::IDENTITY),
        MockupMotion::SlideUp => (ease, Matrix::shift(0.0, (1.0 - ease) * (r.h * 0.4).max(24.0))),
        MockupMotion::SlideLeft => (ease, Matrix::shift((1.0 - ease) * (r.w * 0.3).max(32.0), 0.0)),
        MockupMotion::Scale => (ease, grown(0.6 + 0.4 * ease)),
        // Past full size and back, like something dropped onto the page.
        MockupMotion::Pop => {
            let size = if p < 0.6 { 0.3 + 0.85 * (p / 0.6) } else { 1.15 - 0.15 * ((p - 0.6) / 0.4) };
            ((p * 3.0).min(1.0), grown(size))
        }
    }
}

/// The smallest a word is shrunk to so that it fits its box, as a share of the size asked for.
pub const SMALLEST_SHARE: f64 = 0.55;
const SMALLEST_SIZE: f64 = 8.0;

/// Words put into a box, and the width they were given, which is more than the box's when a word is too wide for it.
pub struct Fitted {
    pub words: TextLayout,
    pub width: f64,
}

/// The text in its box, never split inside a word: a word wider than the box makes the whole text smaller, down to [`SMALLEST_SHARE`]
/// of its size, and past that it runs over the box rather than breaking.
pub fn fit(e: &MockupElement, text: &str, width: f64, size: f64, align: Align) -> Fitted {
    let is_bold = e.bold || !e.uses_source_pixels && matches!(e.kind, MockupKind::Title | MockupKind::Button);
    let font = |size: f64| Font { weight: if is_bold { 700 } else { 400 }, ..ink::body(size) };
    let asked = if size > 0.0 { size } else { (e.bounds.height as f64 * 0.5).max(10.0) };
    let smallest = (asked * SMALLEST_SHARE).max(SMALLEST_SIZE).min(asked);
    let widest = |size: f64| {
        let wide = |word| TextLayout::new(&spec(word, font(size), false)).size().w;
        text.split_whitespace().map(wide).fold(0.0, f64::max)
    };
    let mut fits = asked;
    while fits > smallest && widest(fits) > width {
        fits = (fits * 0.94).max(smallest);
    }
    let width = width.max(widest(fits).ceil()).max(1.0);
    Fitted { words: TextLayout::new(&TextSpec { max_width: width, align, ..spec(text, font(fits), true) }), width }
}

/// Where words stand in their box.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    /// From the top left. Words that do not fit show it, instead of being cut where nobody notices.
    Top,
    /// Halfway down, cut at the box.
    Middle,
    /// In the very middle, cut at the box.
    Button,
    /// In the very middle, running over.
    Label,
}

pub fn write(canvas: &mut Canvas, e: &MockupElement, r: Rect, text: &str, stand: Stand, size: f64, color: Color) {
    let is_centered = matches!(stand, Stand::Button | Stand::Label);
    let Fitted { words, width } = fit(e, text, r.w, size, if is_centered { Align::Center } else { Align::Left });
    let y = if stand == Stand::Top { r.y } else { r.y + (r.h - words.size().h) / 2.0 };
    // A word still too wide runs over both sides of a centred box, and over the right of the rest.
    let over = width - r.w;
    let x = if is_centered { r.x - over / 2.0 } else { r.x };
    if matches!(stand, Stand::Middle | Stand::Button) {
        let room = rect(x, r.y, r.w + over, r.h).grow(2.0);
        canvas.with_clip(room, |canvas| canvas.text(pt(x, y), &words, color));
    } else {
        canvas.text(pt(x, y), &words, color);
    }
}

fn plate(canvas: &mut Canvas, r: Rect, radius: f64, fill: Option<Color>) {
    if let Some(fill) = fill {
        canvas.fill_rounded(r, radius, fill);
    }
}

impl MockupArt {
    pub fn new(source: Image, live: Option<LiveSheet>) -> Self {
        Self { source, live }
    }

    /// `homes`: where the pixels of each picture element come from in the source.
    pub fn draw(&self, canvas: &mut Canvas, page: &Mockup, in_order: &[&MockupElement], homes: &HashMap<String, PixelRect>, now: Now) {
        if let Some(live) = &self.live {
            return live.draw(canvas, page, in_order, now.hidden);
        }
        let whole = rect(0.0, 0.0, page.source.width as f64, page.source.height as f64);
        canvas.fill_rect(whole, parse(Some(&page.background_hex)).unwrap_or(ink::PAPER));
        for (index, e) in in_order.iter().enumerate() {
            let time = match (now.playing, now.only) {
                (Some(t), None) => t - MOTION_STAGGER * index as f64,
                (Some(t), Some(only)) if only == e.id => t,
                _ => f64::INFINITY,
            };
            let (opacity, place) = motion(e, time);
            canvas.with_opacity(opacity, |canvas| {
                canvas.with_transform(place, |canvas| self.draw_element(canvas, e, homes, now.hidden != Some(&e.id)));
            });
        }
    }

    fn draw_element(&self, canvas: &mut Canvas, e: &MockupElement, homes: &HashMap<String, PixelRect>, writes: bool) {
        let r = to_rect(e.bounds);
        let fill = parse(e.fill_hex.as_deref());
        let radius = e.corner_radius.min(r.w.min(r.h) / 2.0);
        let whole = PixelRect::new(0, 0, self.source.width() as i32, self.source.height() as i32);
        if e.uses_source_pixels
            && let Some(home) = homes.get(&e.id).unwrap_or(&e.bounds).intersect(whole)
        {
            return canvas.with_shape(&Path::rounded(r, radius), |canvas| canvas.image(&self.source, r, Some(to_rect(home)), 1.0));
        }
        let text = e.text.as_deref().filter(|t| writes && !t.is_empty());
        let thin = r.w.min(r.h);
        match e.kind {
            MockupKind::Line => {
                let pen = pen(fill.or(parse(e.text_hex.as_deref())).unwrap_or(DEFAULT_INK), thin.max(1.0)).flat();
                let c = r.center();
                if r.w >= r.h {
                    canvas.line(pt(r.x, c.y), pt(r.right(), c.y), &pen);
                } else {
                    canvas.line(pt(c.x, r.y), pt(c.x, r.bottom()), &pen);
                }
            }
            MockupKind::Image | MockupKind::Icon => {
                // A picture Fuse describes instead of showing: a grey plate with a cross and what it is.
                plate(canvas, r, radius, fill.or(Some(Color::rgb(0xD9, 0xD6, 0xCE))));
                let cross = pen(DEFAULT_INK.alpha(90), (thin / 60.0).max(1.0)).flat();
                canvas.line(r.origin(), pt(r.right(), r.bottom()), &cross);
                canvas.line(pt(r.right(), r.y), pt(r.x, r.bottom()), &cross);
                if let Some(label) = text {
                    write(canvas, e, r, label, Stand::Label, e.font_size.max(11.0), DEFAULT_INK);
                }
            }
            MockupKind::Input => {
                plate(canvas, r, radius, fill.or(Some(Color::WHITE)));
                canvas.stroke_rounded(r, radius, &pen(DEFAULT_INK.alpha(110), (r.h / 30.0).max(1.0)));
                if let Some(hint) = text {
                    let side = (r.h * 0.3).max(6.0);
                    let color = parse(e.text_hex.as_deref()).unwrap_or(Color::rgb(0x77, 0x75, 0x6E));
                    write(canvas, e, rect(r.x + side, r.y, (r.w - 2.0 * side).max(0.0), r.h), hint, Stand::Middle, e.font_size, color);
                }
            }
            MockupKind::Box | MockupKind::Button | MockupKind::Title | MockupKind::Text => {
                let is_button = e.kind == MockupKind::Button;
                let fill = if is_button { fill.or(Some(DEFAULT_INK)) } else { fill };
                plate(canvas, r, radius, fill);
                if let Some(text) = text.filter(|_| e.kind != MockupKind::Box || e.font_size > 0.0) {
                    let color = parse(e.text_hex.as_deref()).unwrap_or(readable(fill));
                    write(canvas, e, r, text, if is_button { Stand::Button } else { Stand::Top }, e.font_size, color);
                }
            }
        }
    }

    /// The mockup the size of its source picture, as the user sees it at rest.
    pub fn picture(&self, page: &Mockup, in_order: &[&MockupElement], homes: &HashMap<String, PixelRect>) -> Result<Image, String> {
        let drawn = picture(page.source.width, page.source.height, 1.0, |canvas| self.draw(canvas, page, in_order, homes, Now::default()));
        drawn.map(|s| s.to_image()).map_err(said)
    }
}

/// What Windows said went wrong, for the log.
pub fn said(error: impl Display) -> String {
    error.to_string()
}
