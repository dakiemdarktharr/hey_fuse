//! Draws the board in image pixels, the same on the screen and in the finished picture.

use std::rc::Rc;

use fuse_contracts::{PixelPoint, PixelRect};
use fuse_ui::*;
use windows::core::Result;

use super::model::*;
use crate::drawing::ink;
use crate::panels::controls::spec;

pub const NOTE_WIDTH: f64 = 220.0;
pub const NOTE_FONT: f64 = 13.0;
/// How far from a line a press still counts, in units.
const REACH: f64 = 8.0;

pub struct BoardArt {
    picture: Image,
    /// Image pixels per unit, so lines and notes have their normal size on the user's screen.
    pub unit: f64,
}

pub fn to_rect(r: PixelRect) -> Rect {
    rect(r.x as f64, r.y as f64, r.width as f64, r.height as f64)
}
fn point(p: PixelPoint) -> Point {
    pt(p.x as f64, p.y as f64)
}

impl BoardArt {
    pub fn new(picture: Image, unit: f64) -> Self {
        Self { picture, unit }
    }
    pub fn width(&self) -> i32 {
        self.picture.width() as i32
    }
    pub fn height(&self) -> i32 {
        self.picture.height() as i32
    }
    pub fn whole(&self) -> PixelRect {
        PixelRect::new(0, 0, self.width(), self.height())
    }

    /// The screenshot with the places of lifted pieces painted over.
    pub fn draw_base(&self, canvas: &mut Canvas, state: &State) {
        canvas.image(&self.picture, to_rect(self.whole()), None, 1.0);
        for patch in state.patches.iter() {
            canvas.image(&patch.fill, to_rect(patch.area), None, 1.0);
        }
    }
    pub fn draw_item(&self, canvas: &mut Canvas, item: &Item) {
        match item {
            Item::Piece(piece) => {
                let place = Matrix::shift(piece.dx() as f64, piece.dy() as f64);
                canvas.with_transform(place, |canvas| draw_at_home(canvas, piece));
            }
            Item::Pen { points, .. } => self.cased(canvas, &line(points)),
            Item::Arrow { from, to, .. } => self.draw_arrow(canvas, point(*from), point(*to)),
            Item::Note(note) => {
                let (paper, text) = self.note_box(note);
                let u = self.unit;
                draw_note_paper(canvas, paper, u);
                canvas.text(pt(paper.x + 14.0 * u, paper.y + 6.0 * u), &text, ink::IRON);
            }
        }
    }

    /// Part of one layer alone, at home, and stretched to this size if one is given. Transparent where the layer has nothing.
    pub fn crop(
        &self,
        state: &State,
        layer: Option<&Piece>,
        area: PixelRect,
        size: Option<(i32, i32)>,
        over: impl FnOnce(&mut Canvas),
    ) -> Result<Image> {
        let (w, h) = size.unwrap_or((area.width, area.height));
        let (sx, sy) = (w as f64 / area.width as f64, h as f64 / area.height as f64);
        let place = Matrix::new(sx, 0.0, 0.0, sy, -area.x as f64 * sx, -area.y as f64 * sy);
        let drawn = picture(w, h, 1.0, |canvas| {
            canvas.with_transform(place, |canvas| {
                match layer {
                    None => self.draw_base(canvas, state),
                    Some(piece) => draw_at_home(canvas, piece),
                }
                over(canvas);
            });
        })?;
        Ok(drawn.to_image())
    }

    pub fn flatten(&self, state: &State) -> Result<Image> {
        self.flatten_part(state, self.whole())
    }
    pub fn flatten_part(&self, state: &State, area: PixelRect) -> Result<Image> {
        self.crop(state, None, area, None, |canvas| state.items.iter().for_each(|i| self.draw_item(canvas, i)))
    }

    // ---- Shapes

    pub fn bounds(&self, item: &Item) -> Rect {
        match item {
            Item::Piece(piece) => to_rect(piece.bounds()),
            Item::Pen { points, .. } => {
                let first = point(points[0]);
                let (low, high) = points
                    .iter()
                    .map(|p| point(*p))
                    .fold((first, first), |(low, high), p| (pt(low.x.min(p.x), low.y.min(p.y)), pt(high.x.max(p.x), high.y.max(p.y))));
                Rect::between(low, high)
            }
            Item::Arrow { from, to, .. } => Rect::between(point(*from), point(*to)),
            Item::Note(note) => self.note_box(note).0,
        }
    }
    /// Everything it draws, with its lines and its shadow.
    pub fn drawn(&self, item: &Item) -> Rect {
        self.bounds(item).grow(14.0 * self.unit)
    }

    pub fn touches(&self, item: &Item, at: PixelPoint) -> bool {
        let p = pt(at.x as f64 + 0.5, at.y as f64 + 0.5);
        let is_near = |a: PixelPoint, b: PixelPoint| from_line(p, point(a), point(b)) <= REACH * self.unit;
        match item {
            Item::Pen { points, .. } if points.len() == 1 => is_near(points[0], points[0]),
            Item::Pen { points, .. } => points.windows(2).any(|w| is_near(w[0], w[1])),
            Item::Arrow { from, to, .. } => is_near(*from, *to),
            _ => self.bounds(item).contains(p),
        }
    }

    /// The same orange on iron as the loop the user draws with.
    fn cased(&self, canvas: &mut Canvas, shape: &Path) {
        canvas.stroke(shape, &pen(ink::IRON, 6.0 * self.unit));
        canvas.stroke(shape, &pen(ink::ORANGE, 3.0 * self.unit));
    }
    fn draw_arrow(&self, canvas: &mut Canvas, from: Point, to: Point) {
        let length = from.distance(to);
        if length < 1.0 {
            return;
        }
        let along = (to - from) * (1.0 / length);
        let (across, back) = (pt(-along.y, along.x) * (8.0 * self.unit), along * (12.0 * self.unit));
        self.cased(
            canvas,
            &Path::build(|b| {
                b.move_to(from);
                b.line_to(to);
                b.move_to(to - back + across);
                b.line_to(to);
                b.line_to(to - back - across);
            }),
        );
    }

    fn note_box(&self, note: &Note) -> (Rect, Rc<TextLayout>) {
        let u = self.unit;
        let font = Font { weight: 600, ..ink::body(NOTE_FONT * u) };
        let text = TextLayout::new(&TextSpec { max_width: NOTE_WIDTH * u, ..spec(&note.text, font, true) });
        let size = text.size();
        (rect(note.at.x as f64, note.at.y as f64, (size.w + 24.0 * u).ceil(), (size.h + 12.0 * u).ceil()), text.into())
    }
}

/// The same pinned note as the marks on the screen: paper, an orange edge, a hard shadow.
fn draw_note_paper(canvas: &mut Canvas, paper: Rect, unit: f64) {
    canvas.fill_rect(paper.shift(pt(2.0 * unit, 3.0 * unit)), ink::IRON);
    canvas.fill_rect(paper, ink::PAPER);
    canvas.stroke_rect(paper, &pen(ink::IRON, unit));
    canvas.fill_rect(rect(paper.x, paper.y, 5.0 * unit, paper.h), ink::ORANGE);
}

fn draw_at_home(canvas: &mut Canvas, piece: &Piece) {
    canvas.image(&piece.picture, to_rect(piece.home), None, 1.0);
    for patch in piece.patches.iter() {
        canvas.image(&patch.fill, to_rect(patch.area), None, 1.0);
    }
}

fn line(points: &[PixelPoint]) -> Path {
    let mut points: Vec<_> = points.iter().map(|p| point(*p)).collect();
    if let [only] = points[..] {
        // A dot still needs a length to get its round ends.
        points.push(only + pt(0.01, 0.0));
    }
    Path::lines(&points, false)
}

/// How far a point is from the line between two others.
fn from_line(p: Point, a: Point, b: Point) -> f64 {
    let (along, to) = (b - a, p - a);
    let length = along.x * along.x + along.y * along.y;
    let share = if length > 0.0 { ((to.x * along.x + to.y * along.y) / length).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + along * share)
}

/// Part of a generated picture that shows `frame`, cut to the hole in it.
pub fn cut_filling(generated: &Image, frame: PixelRect, hole: PixelRect) -> Result<Image> {
    let place = PixelRect::new(frame.x - hole.x, frame.y - hole.y, frame.width, frame.height);
    Ok(picture(hole.width, hole.height, 1.0, |canvas| canvas.image(generated, to_rect(place), None, 1.0))?.to_image())
}
