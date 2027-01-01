//! Takes the page on screen apart at once, without any AI: what Windows says is on it, and the cards and panels its pixels show.

use fuse_contracts::{ForegroundApp, Mockup, MockupElement, MockupKind, PixelRect, Screenshot, UiElement};
use fuse_ui::{Color, Font, Image};

use super::art::said;
use super::editor::BACKGROUND_SHARE;
use super::live_tree::holds;
use crate::drawing::ink;
use crate::drawing::pixels::{Look, Pixels, Tally, area, distance, hex};
use crate::panels::controls::line;

const MOST_PARTS: usize = 400;

/// `shot` is the app's window, and `app` was read at the same moment. None when Windows says nothing about what is in the window, so
/// there is nothing to take hold of. The error is for the log: the picture could not be read or written.
pub fn build(shot: &Screenshot, app: &ForegroundApp, elements: &[UiElement]) -> Result<Option<Mockup>, String> {
    let window = Pixels::of(&Image::decode(&shot.png, None).map_err(said)?);
    let page = app.page.as_ref();
    let place = page.and_then(|p| to_image(p.bounds, shot).intersect(window.whole())).unwrap_or(window.whole());
    let mut found = Parts { pixels: window.cut(place), all: vec![] };
    drop(window);
    let whole = found.pixels.whole();
    let on_page = |screen: PixelRect| {
        let image = to_image(screen, shot);
        let at = PixelRect { x: image.x - place.x, y: image.y - place.y, ..image }.intersect(whole)?;
        (at.width >= 6 && at.height >= 6 && area(at) < area(whole) * BACKGROUND_SHARE).then_some(at)
    };
    for element in elements.iter().take(MOST_PARTS) {
        if let Some(at) = on_page(element.bounds) {
            let (kind, control) = what(&element.kind);
            found.add(at, kind, Some(&element.name), control);
        }
    }
    for &(role, bounds) in page.iter().flat_map(|p| p.unnamed_controls.iter().take(MOST_PARTS)) {
        if let Some(at) = on_page(bounds)
            && let (kind, Some(control)) = what(role)
        {
            found.add(at, kind, Some(""), Some(control));
        }
    }
    for picture in page.iter().flat_map(|p| p.pictures.iter().take(MOST_PARTS)) {
        if let Some(at) = on_page(*picture) {
            found.add(at, MockupKind::Image, None, None);
        }
    }
    if found.all.is_empty() {
        return Ok(None);
    }
    for plate in plates(&found.pixels, &found.all.iter().map(|p| p.bounds).collect::<Vec<_>>()) {
        found.add(plate, MockupKind::Box, None, None);
    }

    let Parts { pixels, all: mut parts } = found;
    // Larger first, as they lie on each other; then as they are read.
    parts.sort_by(|a, b| area(b.bounds).total_cmp(&area(a.bounds)).then(reading(a).cmp(&reading(b))));
    parts.iter_mut().enumerate().for_each(|(i, p)| p.id = format!("part-{}", i + 1));
    name_boxes(&mut parts);

    let across = |v: i32| (v as f64 * shot.screen_bounds.width as f64 / shot.width as f64).round_ties_even() as i32;
    let down = |v: i32| (v as f64 * shot.screen_bounds.height as f64 / shot.height as f64).round_ties_even() as i32;
    let corner = shot.screen_bounds;
    let screen = PixelRect::new(corner.x + across(place.x), corner.y + down(place.y), across(place.width), down(place.height));
    let png = pixels.to_image().encode_png().map_err(said)?;
    Ok(Some(Mockup {
        source: Screenshot::new(png, pixels.width, pixels.height, screen),
        background_hex: hex(pixels.look(whole).ground),
        elements: parts,
        brand: vec![],
        is_live: true,
        window_title: Some(app.window_title.clone()),
        arranged: vec![],
        notes: vec![],
    }))
}

fn reading(e: &MockupElement) -> (i32, i32) {
    (e.bounds.y, e.bounds.x)
}

fn has_text(e: &MockupElement) -> bool {
    e.text.as_ref().is_some_and(|t| !t.is_empty())
}

/// A box is known by the first words in it.
fn name_boxes(parts: &mut [MockupElement]) {
    for i in 0..parts.len() {
        if parts[i].kind != MockupKind::Box || has_text(&parts[i]) {
            continue;
        }
        let is_named = |o: &&MockupElement| o.kind != MockupKind::Box && has_text(o) && holds(parts[i].bounds, o.bounds);
        let mut inside: Vec<_> = parts.iter().filter(is_named).collect();
        inside.sort_by_key(|e| reading(e));
        let words: Vec<_> = inside.iter().take(2).filter_map(|e| e.text.as_deref()).collect();
        parts[i].text = Some(words.join(", "));
    }
}

struct Parts {
    pixels: Pixels,
    all: Vec<MockupElement>,
}

impl Parts {
    fn add(&mut self, at: PixelRect, kind: MockupKind, text: Option<&str>, control: Option<&str>) {
        use MockupKind::{Box, Button, Image, Input, Text, Title};
        // A link around a picture, or a list item that is only its text, is one thing; the one that does something is kept.
        if let Some(twin) = self.all.iter_mut().find(|p| is_alike(p.bounds, at)) {
            twin.control = twin.control.take().or(control.map(str::to_owned));
            return;
        }
        let look = if kind == Image { Look { ground: Color::CLEAR, ink: None } } else { self.pixels.look(at) };
        // A link that stands on a ground of its own looks like a button.
        let stands_out = || around(&self.pixels, at).is_some_and(|c| distance(c, look.ground) > 24);
        let mut kind = if control == Some("link") && kind == Text && stands_out() { Button } else { kind };
        let has_letters = matches!(kind, Text | Button | Input);
        let (size, bold) = if has_letters { letters(&self.pixels, at, text.unwrap_or_default(), look) } else { (0.0, false) };
        if kind == Text && size >= 28.0 {
            kind = Title;
        }
        self.all.push(MockupElement {
            kind,
            bounds: at,
            text: text.map(str::to_owned),
            fill_hex: (!matches!(kind, Image | Text | Title)).then(|| hex(look.ground)),
            text_hex: look.ink.filter(|_| !matches!(kind, Image | Box)).map(hex),
            font_size: size,
            bold,
            uses_source_pixels: true,
            control: control.map(str::to_owned),
            ..Default::default()
        });
    }
}

fn what(kind: &str) -> (MockupKind, Option<&'static str>) {
    match kind {
        "Button" | "SplitButton" => (MockupKind::Button, Some("button")),
        "Link" => (MockupKind::Text, Some("link")),
        "Edit" | "ComboBox" | "Spinner" => (MockupKind::Input, Some("field")),
        "CheckBox" => (MockupKind::Input, Some("check box")),
        "RadioButton" => (MockupKind::Input, Some("option")),
        "Slider" => (MockupKind::Input, Some("slider")),
        "Tab" => (MockupKind::Button, Some("tab")),
        "MenuItem" => (MockupKind::Button, Some("menu item")),
        "Text" => (MockupKind::Text, None),
        "Image" => (MockupKind::Image, None),
        _ => (MockupKind::Box, None),
    }
}

/// How large its letters are, and whether they are bold, from the letters themselves: the tallest line of ink, and which weight comes
/// closest to its width. The page's own font is not known, so this is near, not exact.
fn letters(pixels: &Pixels, r: PixelRect, text: &str, look: Look) -> (f64, bool) {
    let Some(color) = look.ink.filter(|_| !text.is_empty()) else { return (0.0, false) };
    let far = distance(color, look.ground) / 2;
    let (mut tallest, mut lines, mut run, mut left, mut right) = (0, 0, 0, i32::MAX, 0);
    // One row past the last, where a line that reaches the edge ends.
    for y in r.y..=r.bottom() {
        let mut has_ink = false;
        for x in (r.x..r.right()).filter(|x| y < r.bottom() && distance(pixels.at(*x, y), color) < far) {
            has_ink = true;
            (left, right) = (left.min(x), right.max(x + 1));
        }
        if has_ink {
            run += 1;
        } else {
            lines += (run >= 4) as i32;
            tallest = tallest.max(run);
            run = 0;
        }
    }
    if tallest < 4 {
        return (0.0, false);
    }
    let is_tall = |c: char| c.is_uppercase() || c.is_numeric() || "bdfhklt".contains(c);
    let share = if text.contains(['g', 'j', 'p', 'q', 'y']) {
        0.95
    } else if text.contains(is_tall) {
        0.73
    } else {
        0.53
    };
    let size = (tallest as f64 / share).round_ties_even();
    let off = |weight: u16| (line(text, Font { weight, ..ink::body(size) }).size().w - (right - left) as f64).abs();
    (size, lines == 1 && off(700) < off(400))
}

// ---- Cards and panels, which Windows does not list

/// What is already known to be something, so it does not count against the ground it lies on.
struct Known {
    width: i32,
    marks: Vec<bool>,
}

impl Known {
    fn add(&mut self, r: PixelRect) {
        for y in r.y..r.bottom() {
            let row = (y * self.width + r.x) as usize;
            self.marks[row..row + r.width as usize].fill(true);
        }
    }
    fn is_ground(&self, pixels: &Pixels, x: i32, y: i32, ground: Color) -> bool {
        self.marks[(y * self.width + x) as usize] || distance(pixels.at(x, y), ground) <= 3
    }
}

/// The areas of one colour, with an edge all around, that hold the parts found so far.
fn plates(pixels: &Pixels, parts: &[PixelRect]) -> Vec<PixelRect> {
    let mut known = Known { width: pixels.width, marks: vec![false; pixels.width as usize * pixels.height as usize] };
    parts.iter().for_each(|p| known.add(*p));
    let mut found: Vec<PixelRect> = vec![];
    let mut from = parts.to_vec();
    // Once for the cards, once more for the panels they lie on.
    for _ in 0..2 {
        let mut next: Vec<PixelRect> = vec![];
        for part in from {
            let Some(ground) = around(pixels, part) else { continue };
            let plate = grow(pixels, &known, part, ground);
            let is_page = plate.width as f64 >= pixels.width as f64 * 0.95 || plate.height as f64 >= pixels.height as f64 * 0.95;
            let is_small = area(plate) < area(part) * 1.1 || plate.width < 24 || plate.height < 16;
            let is_known = parts.iter().chain(&found).chain(&next).any(|p| is_alike(*p, plate));
            if !is_small && !is_page && !is_known && has_edge(pixels, &known, plate, ground) {
                next.push(plate);
            }
        }
        next.iter().for_each(|p| known.add(*p));
        found.extend(&next);
        from = next;
    }
    found
}

/// The colour right around a part, if it is mostly one.
fn around(pixels: &Pixels, r: PixelRect) -> Option<Color> {
    let mut seen = Tally::default();
    let across = (r.x..r.right()).step_by(2).flat_map(|x| [(x, r.y - 3), (x, r.bottom() + 2)]);
    let down = (r.y..r.bottom()).step_by(2).flat_map(|y| [(r.x - 3, y), (r.right() + 2, y)]);
    across.chain(down).filter(|(x, y)| pixels.has(*x, *y)).for_each(|(x, y)| seen.see(pixels.at(x, y), 1));
    let most = seen.most()?;
    let alike: usize = seen.counts.iter().filter(|c| distance(c.0, most) <= 3).map(|c| c.1).sum();
    (alike as f64 >= seen.total as f64 * 0.7).then_some(most)
}

/// Outward from the part on each side for as long as the ground, or another known part, goes on.
fn grow(pixels: &Pixels, known: &Known, part: PixelRect, ground: Color) -> PixelRect {
    let (mut left, mut top, mut right, mut bottom) = (part.x, part.y, part.right() - 1, part.bottom() - 1);
    let goes = |xs: (i32, i32), ys: (i32, i32)| {
        let some = |(from, to): (i32, i32)| (from..=to).step_by(((to - from) / 24).max(1) as usize);
        let (mut same, mut all) = (0, 0);
        for (x, y) in some(ys).flat_map(|y| some(xs).map(move |x| (x, y))) {
            all += 1;
            same += known.is_ground(pixels, x, y, ground) as i32;
        }
        same as f64 >= all as f64 * 0.9
    };
    let across = (part.x, part.right() - 1);
    while left > 0 && goes((left - 1, left - 1), (part.y, bottom)) {
        left -= 1;
    }
    while right < pixels.width - 1 && goes((right + 1, right + 1), (part.y, bottom)) {
        right += 1;
    }
    while top > 0 && goes(across, (top - 1, top - 1)) {
        top -= 1;
    }
    while bottom < pixels.height - 1 && goes(across, (bottom + 1, bottom + 1)) {
        bottom += 1;
    }
    PixelRect::new(left, top, right - left + 1, bottom - top + 1)
}

/// The ground runs along the inside of all four sides and stops at them; corners may be round.
fn has_edge(pixels: &Pixels, known: &Known, r: PixelRect, ground: Color) -> bool {
    let (inset_x, inset_y) = ((r.width / 4).min(28), (r.height / 4).min(28));
    // `out` is the step from a point on the side to the one just outside.
    let is_edge = |line: &mut dyn Iterator<Item = (i32, i32)>, out: (i32, i32)| {
        let (mut inside, mut stops, mut all) = (0, 0, 0);
        for (x, y) in line {
            let (ox, oy) = (x + out.0, y + out.1);
            all += 1;
            inside += known.is_ground(pixels, x, y, ground) as i32;
            stops += (!pixels.has(ox, oy) || distance(pixels.at(ox, oy), ground) > 3) as i32;
        }
        all > 0 && inside as f64 >= all as f64 * 0.85 && stops as f64 >= all as f64 * 0.8
    };
    let xs = || r.x + inset_x..r.x + inset_x + (r.width - 2 * inset_x).max(1);
    let ys = || r.y + inset_y..r.y + inset_y + (r.height - 2 * inset_y).max(1);
    let (right, bottom) = (r.right() - 1, r.bottom() - 1);
    is_edge(&mut xs().map(|x| (x, r.y)), (0, -1))
        && is_edge(&mut xs().map(|x| (x, bottom)), (0, 1))
        && is_edge(&mut ys().map(|y| (r.x, y)), (-1, 0))
        && is_edge(&mut ys().map(|y| (right, y)), (1, 0))
}

// ---- Boxes

fn is_alike(a: PixelRect, b: PixelRect) -> bool {
    a.intersect(b).is_some_and(|m| area(m) >= 0.88 * (area(a) + area(b) - area(m)))
}

fn to_image(screen: PixelRect, shot: &Screenshot) -> PixelRect {
    let from = shot.screen_bounds;
    let x = |v: i32| ((v - from.x) as f64 * shot.width as f64 / from.width as f64).round_ties_even() as i32;
    let y = |v: i32| ((v - from.y) as f64 * shot.height as f64 / from.height as f64).round_ties_even() as i32;
    let (left, top) = (x(screen.x), y(screen.y));
    PixelRect::new(left, top, x(screen.right()) - left, y(screen.bottom()) - top)
}
