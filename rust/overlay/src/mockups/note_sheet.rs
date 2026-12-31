//! The copied page with everything the user said about it in the picture itself: their circles as they drew them, numbered, and beside
//! the page a column with each note's words and the changes. The page keeps its place and size, so pixel numbers still fit it.

use fuse_contracts::{MockupNote, PixelRect};
use fuse_ui::*;

use super::art::{said, to_rect};
use crate::drawing::ink;
use crate::panels::controls::spec;
use crate::panels::pasting;
use crate::panels::words::{fill, get};

/// More changes than this would make the picture too tall to read; the rest are in the words.
const MOST_CHANGES: usize = 30;

/// The column beside the page, written from the top.
struct Column {
    left: f64,
    room: f64,
    size: f64,
    y: f64,
    words: Vec<(TextLayout, Point)>,
    marks: Vec<(usize, Point)>,
}

fn words_of(text: &str, size: f64, weight: u16, room: f64) -> TextLayout {
    TextLayout::new(&TextSpec { max_width: room, ..spec(text, Font { weight, ..ink::body(size) }, room.is_finite()) })
}

impl Column {
    fn say(&mut self, text: &str, indent: f64, weight: u16) {
        let line = words_of(text, self.size, weight, self.room - indent);
        let high = line.size().h;
        self.words.push((line, pt(self.left + indent, self.y)));
        self.y += high + self.size * 0.55;
    }
    fn heading(&mut self, name: &str) {
        self.say(get(name), 0.0, 700);
    }
    fn note(&mut self, number: usize, text: &str) {
        self.marks.push((number, pt(self.left + self.size * 0.8, self.y + self.size * 0.7)));
        self.say(text, self.size * 2.2, 400);
    }
}

/// The page alone when there is nothing to say about it. `first`: the number of the first note, as on its pin and in the brief.
pub fn draw(page: &Image, notes: &[MockupNote], changes: &[String], first: usize) -> Result<Image, String> {
    if notes.is_empty() && changes.is_empty() {
        return Ok(page.clone());
    }
    let (wide, high) = (page.width() as i32, page.height() as i32);
    let beside = (wide * 3 / 10).clamp(300, 620);
    let width = wide + beside;
    // Chats shrink a large picture, so the letters grow with it.
    let size = (width as f64 / 95.0).max(15.0);
    let mut column =
        Column { left: wide as f64 + size * 1.2, room: beside as f64 - size * 2.4, size, y: size * 1.2, words: vec![], marks: vec![] };
    if !notes.is_empty() {
        column.heading("SheetNotes");
    }
    for (i, note) in notes.iter().enumerate() {
        let names = || note.pictures.iter().map(|p| pasting::name(p)).collect::<Vec<_>>().join(", ");
        column.note(first + i, &if note.text.is_empty() { names() } else { note.text.clone() });
    }
    if !changes.is_empty() {
        if !notes.is_empty() {
            column.y += size;
        }
        column.heading("SheetChanges");
    }
    changes.iter().take(MOST_CHANGES).for_each(|change| column.say(&format!("– {change}"), 0.0, 400));
    if changes.len() > MOST_CHANGES {
        column.say(&fill("SheetMore", &[&(changes.len() - MOST_CHANGES)]), 0.0, 400);
    }

    let height = high.max((column.y + size * 0.6).ceil() as i32);
    let drawn = picture(width, height, 1.0, |canvas| {
        canvas.fill_rect(rect(0.0, 0.0, width as f64, height as f64), ink::IRON);
        canvas.image(page, rect(0.0, 0.0, wide as f64, high as f64), None, 1.0);
        for (i, note) in notes.iter().enumerate() {
            let Some(area) = note.area else { continue };
            circle(canvas, note, area, size);
            let inside = |v: i32, most: i32| (v as f64).clamp(size, (most as f64 - size).max(size));
            number(canvas, first + i, pt(inside(area.x, wide), inside(area.y, high)), size);
        }
        column.words.iter().for_each(|(text, at)| canvas.text(*at, text, ink::PAPER));
        column.marks.iter().for_each(|(n, at)| number(canvas, *n, *at, size));
    });
    Ok(drawn.map_err(said)?.to_image())
}

/// The line the user drew, closed; a box round the spot when there is none.
fn circle(canvas: &mut Canvas, note: &MockupNote, area: PixelRect, size: f64) {
    let line = if note.ring.len() < 3 {
        Path::rect(to_rect(area))
    } else {
        Path::lines(&note.ring.iter().map(|p| pt(p.x as f64, p.y as f64)).collect::<Vec<_>>(), true)
    };
    // A dark line under the orange one, so it shows on an orange page too.
    canvas.stroke(&line, &pen(ink::IRON, size * 0.38));
    canvas.stroke(&line, &pen(ink::ORANGE, size * 0.22));
}

fn number(canvas: &mut Canvas, number: usize, at: Point, size: f64) {
    canvas.fill_ellipse(at, size * 0.85, size * 0.85, ink::ORANGE);
    canvas.stroke_ellipse(at, size * 0.85, size * 0.85, &pen(ink::IRON, size * 0.13));
    let text = words_of(&number.to_string(), size, 700, f64::INFINITY);
    canvas.text(pt(at.x - text.size().w / 2.0, at.y - text.size().h / 2.0), &text, ink::IRON);
}
