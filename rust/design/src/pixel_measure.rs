//! Estimates from pixels alone, without OCR. A text line is a short, wide patch with many sharp strokes in two consistent colors;
//! photographs and fine patterns can fool it, and the report says so.

use std::collections::HashSet;
use std::fmt::Write;

use fuse_contracts::{Cancel, Outcome, PixelRect};
use image::{DynamicImage, RgbaImage};

use crate::advisor::unreadable;
use crate::net::fixed;

const EDGE_STEP: u8 = 18;
const MAX_LINES: usize = 80;
const MAX_REPORTED: usize = 8;
const CELL_SIZE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// WCAG 2 relative luminance.
    fn luminance(self) -> f64 {
        fn linear(channel: u8) -> f64 {
            let c = f64::from(channel) / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        }
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    pub fn contrast(a: Self, b: Self) -> f64 {
        let (x, y) = (a.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Largest difference of one channel.
    #[inline]
    pub fn distance(self, other: Self) -> u8 {
        self.r.abs_diff(other.r).max(self.g.abs_diff(other.g)).max(self.b.abs_diff(other.b))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TextLine {
    pub bounds: PixelRect,
    pub text: Rgb,
    pub background: Rgb,
    /// Height of the band most letters fill: the x-height, or the capital height of an all-capitals line.
    pub letters: i32,
    /// Row where that band ends.
    pub baseline: i32,
}

impl TextLine {
    pub fn contrast(&self) -> f64 {
        Rgb::contrast(self.text, self.background)
    }
}

/// Two stacked blocks whose left edges differ by only a few pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NearMiss {
    pub first: PixelRect,
    pub second: PixelRect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Series {
    Gaps,
    LinePitch,
    LetterHeight,
}

/// A series whose values are nearly, but not quite, alike.
#[derive(Debug)]
pub(crate) struct Uneven {
    pub kind: Series,
    /// Pixels, in reading order.
    pub values: Vec<i32>,
    pub usual: i32,
    /// Around the whole series.
    pub area: PixelRect,
    /// The block or line that differs most from `usual`.
    pub odd: PixelRect,
}

#[derive(Debug)]
pub(crate) struct Measurement {
    pub width: i32,
    pub height: i32,
    pub colors: Vec<(Rgb, f64)>,
    pub text: Vec<TextLine>,
    pub alignment: Vec<NearMiss>,
    pub spacing: Vec<Uneven>,
    /// Left, top, right and bottom. None when the image is one flat color.
    pub margins: Option<[i32; 4]>,
    pub text_share: f64,
    pub empty_share: f64,
}

/// A picture as plain pixels, or a mask over one, row by row.
struct Image<T> {
    data: Vec<T>,
    width: usize,
    height: usize,
}

impl<T> Image<T> {
    /// The part of one row inside the box.
    #[inline]
    fn row(&self, area: PixelRect, y: i32) -> &[T] {
        let start = y as usize * self.width + area.x as usize;
        &self.data[start..start + area.width as usize]
    }

    fn rows(&self, area: PixelRect) -> impl Iterator<Item = &[T]> {
        (area.y..area.bottom()).map(move |y| self.row(area, y))
    }
}

pub(crate) fn analyze(png: &[u8], cancel: &Cancel) -> Outcome<Measurement> {
    let pixels = decode(png)?;
    let (width, height) = (pixels.width, pixels.height);
    let colors = dominant(&pixels.data);
    cancel.check()?;
    let edges = edges_of(&pixels);
    let lines = text_lines(&pixels, &edges, cancel)?;
    let shapes = rectangles(&edges, cancel)?;
    let text_boxes: HashSet<PixelRect> = lines.iter().map(|l| l.bounds).collect();
    let blocks: Vec<PixelRect> = lines.iter().map(|l| l.bounds).chain(shapes.iter().copied()).collect();
    let text_area: f64 = lines.iter().map(|l| l.bounds.area() as f64).sum();
    Ok(Measurement {
        width: width as i32,
        height: height as i32,
        colors,
        alignment: alignment(&blocks, &text_boxes, width as i32),
        spacing: consistency(&shapes, &lines),
        margins: margins(&edges),
        text_share: text_area / (width as f64 * height as f64),
        empty_share: empty(&edges),
        text: lines,
    })
}

pub(crate) fn describe(m: &Measurement) -> String {
    fn place(r: PixelRect) -> String {
        format!("{},{},{},{}", r.x, r.y, r.width, r.height)
    }
    // Rounded down, so a line just under a limit is never shown as meeting it.
    fn ratio(r: f64) -> String {
        format!("{}:1", fixed((r * 10.0).floor() / 10.0, 1, 1))
    }
    fn percent(share: f64) -> String {
        fixed(share * 100.0, 0, 0)
    }

    let mut text = format!(
        "Image {}x{}. Boxes are x,y,w,h in its pixels. Estimates from pixels, without OCR: text can be missed, and photo detail can look like text.",
        m.width, m.height
    );
    let colors: Vec<String> = m.colors.iter().map(|(color, share)| format!("{} {}%", color.hex(), percent(*share))).collect();
    let _ = write!(text, "\nDominant colors: {}.", colors.join(", "));

    let heights = m.text.iter().map(|l| l.bounds.height);
    match (heights.clone().min(), heights.max()) {
        (Some(least), Some(most)) => {
            let _ = write!(
                text,
                "\nText-like lines: {}, covering {}% of the area, heights {least} to {most} px.",
                m.text.len(),
                percent(m.text_share)
            );
            let mut low: Vec<(&TextLine, f64)> = m.text.iter().map(|l| (l, l.contrast())).filter(|(_, c)| *c < 4.5).collect();
            low.sort_by(|a, b| a.1.total_cmp(&b.1));
            for (line, contrast) in low.iter().take(MAX_REPORTED) {
                let _ = write!(
                    text,
                    "\nLow contrast at {}: {} on {} is {}{}.",
                    place(line.bounds),
                    line.text.hex(),
                    line.background.hex(),
                    ratio(*contrast),
                    if *contrast < 3.0 { ", too low at any size" } else { ", enough only for large text" }
                );
            }
            if low.len() > MAX_REPORTED {
                let _ = write!(text, "\n{} more lines are below 4.5:1.", low.len() - MAX_REPORTED);
            }
            if low.is_empty() {
                let lowest = m.text.iter().map(TextLine::contrast).fold(f64::INFINITY, f64::min);
                let _ = write!(text, "\nAll measured lines reach 4.5:1; the lowest is {}.", ratio(lowest));
            }
        }
        _ => text.push_str("\nNo text-like lines found."),
    }

    for miss in m.alignment.iter().take(MAX_REPORTED) {
        let _ = write!(
            text,
            "\nLeft edges almost aligned, {} px apart: {} and {}.",
            (miss.second.x - miss.first.x).abs(),
            place(miss.first),
            place(miss.second)
        );
    }

    for u in m.spacing.iter().take(MAX_REPORTED) {
        let values = u.values.iter().map(i32::to_string).collect::<Vec<_>>().join(", ");
        let (area, usual) = (place(u.area), u.usual);
        let _ = match u.kind {
            Series::Gaps => {
                write!(text, "\nSpacing almost even: gaps {values} px between like blocks in {area}; {usual} px would even them.")
            }
            Series::LinePitch => {
                write!(text, "\nLine spacing almost even: baselines {values} px apart in {area}; {usual} px would even them.")
            }
            Series::LetterHeight => write!(
                text,
                "\nText sizes almost equal: letter heights {values} px in {area}; the line at {} differs from the usual {usual} px.",
                place(u.odd)
            ),
        };
    }

    if let Some([left, top, right, bottom]) = m.margins {
        let _ = write!(text, "\nSpace around the content: left {left}, top {top}, right {right}, bottom {bottom} px.");
    }
    let _ = write!(text, "\nEmpty area: {}%.", percent(m.empty_share));
    text
}

fn decode(png: &[u8]) -> Outcome<Image<Rgb>> {
    let picture = image::load_from_memory(png).map_err(unreadable)?;
    // Windows' codec keeps the high byte of a 16-bit colour, where `image` would round.
    let rgba = match picture {
        DynamicImage::ImageRgb16(_) | DynamicImage::ImageRgba16(_) => {
            let wide = picture.into_rgba16();
            let narrow = wide.as_raw().iter().map(|v| (v >> 8) as u8).collect();
            RgbaImage::from_raw(wide.width(), wide.height(), narrow).ok_or_else(|| unreadable("a 16-bit picture of a wrong size"))?
        }
        _ => picture.into_rgba8(),
    };
    let (width, height) = (rgba.width() as usize, rgba.height() as usize);
    if width == 0 || height == 0 {
        return Err(unreadable("the picture has no pixels"));
    }
    let data = rgba
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = u32::from(p[3]);
            if a == 255 {
                return Rgb::new(p[0], p[1], p[2]);
            }
            // Transparent parts are read as they would look on white.
            let flat = |c: u8| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8;
            Rgb::new(flat(p[0]), flat(p[1]), flat(p[2]))
        })
        .collect();
    Ok(Image { data, width, height })
}

/// Colors grouped by the top four bits of each channel; a group is reported as its average.
struct Bins {
    sums: Vec<(u64, u64, u64, u32)>,
    used: Vec<u16>,
}

impl Bins {
    fn new() -> Self {
        Self { sums: vec![(0, 0, 0, 0); 4096], used: Vec::new() }
    }

    fn clear(&mut self) {
        for key in self.used.drain(..) {
            self.sums[usize::from(key)] = (0, 0, 0, 0);
        }
    }

    #[inline]
    fn add(&mut self, c: Rgb) {
        let key = u16::from(c.r >> 4) << 8 | u16::from(c.g >> 4) << 4 | u16::from(c.b >> 4);
        let bin = &mut self.sums[usize::from(key)];
        if bin.3 == 0 {
            self.used.push(key);
        }
        *bin = (bin.0 + u64::from(c.r), bin.1 + u64::from(c.g), bin.2 + u64::from(c.b), bin.3 + 1);
    }

    fn color(&self, key: u16) -> (Rgb, u32) {
        let (r, g, b, count) = self.sums[usize::from(key)];
        let n = u64::from(count.max(1));
        (Rgb::new((r / n) as u8, (g / n) as u8, (b / n) as u8), count)
    }

    /// The fullest groups first; of two equally full ones, the lower key.
    fn largest(&mut self, count: usize) -> Vec<(Rgb, u32)> {
        let sums = &self.sums;
        self.used.sort_unstable_by_key(|k| (std::cmp::Reverse(sums[usize::from(*k)].3), *k));
        self.used.iter().take(count).map(|k| self.color(*k)).collect()
    }

    /// The first of `largest`, found without sorting.
    fn fullest(&self) -> Option<(Rgb, u32)> {
        let key = self.used.iter().copied().min_by_key(|k| (std::cmp::Reverse(self.sums[usize::from(*k)].3), *k))?;
        Some(self.color(key))
    }
}

fn dominant(pixels: &[Rgb]) -> Vec<(Rgb, f64)> {
    let mut bins = Bins::new();
    for p in pixels {
        bins.add(*p);
    }
    let mut merged: Vec<(Rgb, u32)> = Vec::new();
    for (color, count) in bins.largest(64) {
        match merged.iter_mut().find(|m| m.0.distance(color) <= 24) {
            Some(near) => near.1 += count,
            None => merged.push((color, count)),
        }
    }
    merged.sort_by_key(|m| std::cmp::Reverse(m.1));
    merged
        .into_iter()
        .take(5)
        .map(|(color, count)| (color, f64::from(count) / pixels.len() as f64))
        .filter(|(_, share)| *share >= 0.01)
        .collect()
}

/// Where a pixel differs sharply from the one on its left or above it.
fn edges_of(pixels: &Image<Rgb>) -> Image<bool> {
    let (width, height) = (pixels.width, pixels.height);
    let mut data = vec![false; width * height];
    for y in 0..height {
        let row = &pixels.data[y * width..(y + 1) * width];
        let out = &mut data[y * width..(y + 1) * width];
        for (edge, pair) in out[1..].iter_mut().zip(row.windows(2)) {
            *edge = pair[1].distance(pair[0]) > EDGE_STEP;
        }
        if y > 0 {
            let above = &pixels.data[(y - 1) * width..y * width];
            for ((edge, p), up) in out.iter_mut().zip(row).zip(above) {
                *edge |= p.distance(*up) > EDGE_STEP;
            }
        }
    }
    Image { data, width, height }
}

fn text_lines(pixels: &Image<Rgb>, edges: &Image<bool>, cancel: &Cancel) -> Outcome<Vec<TextLine>> {
    // Join the strokes of one line: letters and word gaps sideways, accents up and down.
    let joined = spread(edges, 6, 1);
    let height = edges.height as i32;
    let mut bins = Bins::new();
    let mut lines = Vec::new();
    for component in components(&joined) {
        cancel.check()?;
        // Cheap rejection first: trimming only ever makes a patch smaller.
        if component.height < 7 || component.width < 14 {
            continue;
        }
        let area = tight(edges, component);
        if area.height < 7 || area.height > 40.max(height / 5) || f64::from(area.width) < f64::from(area.height) * 1.3 || area.width < 14 {
            continue;
        }
        // The outline of a button would otherwise borrow the strokes of the label inside it.
        if area.height >= 24 && has_four_sides(edges, area) {
            continue;
        }
        if strokes_per_row(edges, area) < 4.0 {
            continue;
        }
        let Some((text, background)) = two_tones(pixels, area, &mut bins) else { continue };
        let (top, bottom) = letter_band(edges, area);
        lines.push(TextLine { bounds: area, text, background, letters: bottom - top, baseline: bottom });
    }
    let mut lines = join_words(lines);
    lines.sort_by_key(|l| std::cmp::Reverse(l.bounds.area()));
    lines.truncate(MAX_LINES);
    lines.sort_by_key(|l| (l.bounds.y, l.bounds.x));
    Ok(lines)
}

/// Large lettering leaves word gaps too wide to join by pixels; puts such words back into one line.
fn join_words(mut words: Vec<TextLine>) -> Vec<TextLine> {
    words.sort_by_key(|w| w.bounds.x);
    let mut lines: Vec<TextLine> = Vec::new();
    for word in words {
        let Some(line) = lines.iter_mut().find(|l| same_line(l, &word)) else {
            lines.push(word);
            continue;
        };
        let (a, b) = (line.bounds, word.bounds);
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        let both = PixelRect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y);
        // The wider word says more about the size of the lettering.
        if a.width < b.width {
            *line = word;
        }
        line.bounds = both;
    }
    lines
}

fn same_line(left: &TextLine, right: &TextLine) -> bool {
    let (a, b) = (left.bounds, right.bounds);
    let smaller = f64::from(a.height.min(b.height));
    let shared = a.bottom().min(b.bottom()) - a.y.max(b.y);
    f64::from(shared) >= smaller * 0.6
        && f64::from(b.x - a.right()) <= smaller * 0.6
        && left.text.distance(right.text) <= 40
        && left.background.distance(right.background) <= 24
}

/// Runs of set pixels in one row.
fn strokes(row: &[bool]) -> i32 {
    let mut on = false;
    let mut runs = 0;
    for &edge in row {
        runs += i32::from(edge && !on);
        on = edge;
    }
    runs
}

fn strokes_per_row(edges: &Image<bool>, area: PixelRect) -> f64 {
    let (mut runs, mut rows) = (0, 0);
    for in_row in edges.rows(area).map(strokes).filter(|n| *n > 0) {
        runs += in_row;
        rows += 1;
    }
    if rows == 0 { 0.0 } else { f64::from(runs) / f64::from(rows) }
}

/// Rows most letters cross. Ascenders, descenders and Vietnamese accents cross far fewer, so they do not change it.
fn letter_band(edges: &Image<bool>, area: PixelRect) -> (i32, i32) {
    let rows: Vec<i32> = edges.rows(area).map(strokes).collect();
    let most = rows.iter().copied().max().unwrap_or(0);
    let busy = |n: &i32| f64::from(*n) >= f64::from(most) * 0.45;
    let top = rows.iter().position(busy).unwrap_or(0);
    let bottom = rows.iter().rposition(busy).unwrap_or(0);
    (area.y + top as i32, area.y + bottom as i32)
}

/// Only series that look meant to be alike are compared: three or more like shapes in one column or row, or lines of one size and
/// color under each other. Differences under 3 px are rounding; over a quarter, a choice.
fn consistency(shapes: &[PixelRect], lines: &[TextLine]) -> Vec<Uneven> {
    fn alike(a: PixelRect, b: PixelRect) -> bool {
        (a.width - b.width).abs() <= 4 && (a.height - b.height).abs() <= 4
    }
    let mut found = Vec::new();

    let mut down = shapes.to_vec();
    down.sort_by_key(|s| s.y);
    for column in chains(&down, |a, b| alike(*a, *b) && (a.x - b.x).abs() <= 4 && b.y >= a.bottom()) {
        // A box's last edge row belongs to it, so the gap is one more than between the boxes found.
        let gaps = column.windows(2).map(|p| p[1].y - p[0].bottom() + 1).collect();
        compare(&mut found, Series::Gaps, &column, gaps, |s| *s, 1, |_| true);
    }
    let mut across = shapes.to_vec();
    across.sort_by_key(|s| s.x);
    for row in chains(&across, |a, b| alike(*a, *b) && (a.y - b.y).abs() <= 4 && b.x >= a.right()) {
        let gaps = row.windows(2).map(|p| p[1].x - p[0].right() + 1).collect();
        compare(&mut found, Series::Gaps, &row, gaps, |s| *s, 1, |_| true);
    }

    let mut ordered: Vec<&TextLine> = lines.iter().collect();
    ordered.sort_by_key(|l| l.bounds.y);
    let series = chains(&ordered, |a, b| {
        (a.bounds.x - b.bounds.x).abs() <= 4
            && b.baseline > a.baseline
            && b.baseline - a.baseline <= 5 * a.letters
            && (a.letters - b.letters).abs() <= 2.max(a.letters / 4)
            && a.text.distance(b.text) <= 40
            && a.background.distance(b.background) <= 24
    });
    for chain in series.iter().filter(|c| c.len() >= 3) {
        let letters: Vec<i32> = chain.iter().map(|l| l.letters).collect();
        let usual = median(&letters);
        // Capitals and digits also raise the band most letters fill. A line of another size stands higher or lower as a whole.
        let rises: Vec<i32> = chain.iter().map(|l| l.baseline - l.bounds.y).collect();
        let usual_rise = median(&rises);
        let other_sizes: Vec<bool> = letters
            .iter()
            .zip(&rises)
            .map(|(h, rise)| (h - usual).abs() >= 2 && (rise - usual_rise).abs() >= 2 && (*h > usual) == (*rise > usual_rise))
            .collect();
        if letters.iter().filter(|h| (*h - usual).abs() <= 1).count() >= 2 && other_sizes.contains(&true) {
            let odd = |i: usize| other_sizes[i];
            compare(&mut found, Series::LetterHeight, chain, letters, |l| l.bounds, 0, odd);
        } else {
            let pitches = chain.windows(2).map(|p| p[1].baseline - p[0].baseline).collect();
            compare(&mut found, Series::LinePitch, chain, pitches, |l| l.bounds, 1, |_| true);
        }
    }
    let mut seen = HashSet::new();
    found.retain(|u| seen.insert((u.kind, u.values.clone())));
    found
}

/// `values[i]` belongs to `blocks[i + after]`: a gap or pitch to the block that follows it.
fn compare<T>(
    found: &mut Vec<Uneven>,
    kind: Series,
    blocks: &[T],
    values: Vec<i32>,
    area: impl Fn(&T) -> PixelRect,
    after: usize,
    can_be_odd: impl Fn(usize) -> bool,
) {
    if values.len() < 2 {
        return;
    }
    let usual = median(&values);
    let near: Vec<i32> = if kind == Series::LetterHeight {
        values.clone()
    } else {
        values.iter().copied().filter(|v| f64::from((v - usual).abs()) <= f64::from(usual) / 4.0).collect()
    };
    let (least, most) = (near.iter().min(), near.iter().max());
    if kind != Series::LetterHeight && (near.len() < 2 || most.zip(least).is_none_or(|(m, l)| m - l < 3)) {
        return;
    }
    // The first of the values that differ most.
    let mut odd = None;
    for (i, value) in values.iter().enumerate().filter(|(i, v)| near.contains(v) && can_be_odd(*i)) {
        let off = (value - usual).abs();
        if odd.is_none_or(|(_, most)| off > most) {
            odd = Some((i, off));
        }
    }
    let Some((odd, _)) = odd else { return };
    let odd = area(&blocks[odd + after]);
    found.push(Uneven { kind, usual, area: around(blocks.iter().map(area)), odd, values });
}

fn median(values: &[i32]) -> i32 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[(sorted.len() - 1) / 2]
}

fn around(boxes: impl Iterator<Item = PixelRect>) -> PixelRect {
    let (mut x, mut y, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for b in boxes {
        (x, y, right, bottom) = (x.min(b.x), y.min(b.y), right.max(b.right()), bottom.max(b.bottom()));
    }
    PixelRect::new(x, y, right - x, bottom - y)
}

/// Links each item, taken in reading order, to the end of the nearest chain it continues.
fn chains<T: Clone>(ordered: &[T], follows: impl Fn(&T, &T) -> bool) -> Vec<Vec<T>> {
    let mut chains: Vec<Vec<T>> = Vec::new();
    for item in ordered {
        match chains.iter_mut().rev().find(|c| c.last().is_some_and(|last| follows(last, item))) {
            Some(chain) => chain.push(item.clone()),
            None => chains.push(vec![item.clone()]),
        }
    }
    chains
}

/// The ink and background of a line, or None when the patch is not two consistent colors.
fn two_tones(pixels: &Image<Rgb>, area: PixelRect, bins: &mut Bins) -> Option<(Rgb, Rgb)> {
    bins.clear();
    pixels.rows(area).flatten().for_each(|p| bins.add(*p));
    let (background, background_count) = bins.fullest()?;
    if f64::from(background_count) < area.area() as f64 * 0.3 {
        return None;
    }
    let farthest = pixels.rows(area).flatten().map(|p| p.distance(background)).max().unwrap_or(0);
    if farthest <= EDGE_STEP {
        return None;
    }
    // Softened edges sit between the two colors; the ink is what lies well away from the background.
    bins.clear();
    let mut inked = 0u32;
    for p in pixels.rows(area).flatten() {
        if f64::from(p.distance(background)) < f64::from(farthest) * 0.6 {
            continue;
        }
        bins.add(*p);
        inked += 1;
    }
    let (color, count) = bins.fullest()?;
    (f64::from(count) >= f64::from(inked) * 0.2).then_some((color, background))
}

/// Buttons, fields, cards and pictures: anything with four straight sides, filled or only outlined.
fn rectangles(edges: &Image<bool>, cancel: &Cancel) -> Outcome<Vec<PixelRect>> {
    cancel.check()?;
    let half = edges.width as i64 * edges.height as i64 / 2;
    Ok(components(edges)
        .filter(|b| b.width >= 24 && b.height >= 24 && b.area() < half && has_four_sides(edges, *b))
        .take(MAX_LINES)
        .collect())
}

fn has_four_sides(edges: &Image<bool>, b: PixelRect) -> bool {
    let set = |row: &[bool]| row.iter().filter(|e| **e).count();
    let across = set(edges.row(b, b.y)) + set(edges.row(b, b.bottom() - 1));
    let down: usize = edges.rows(b).map(|row| usize::from(row[0]) + usize::from(row[row.len() - 1])).sum();
    // Rounded corners leave a little of each side empty.
    across as f64 >= f64::from(b.width) * 1.7 && down as f64 >= f64::from(b.height) * 1.7
}

fn alignment(blocks: &[PixelRect], text: &HashSet<PixelRect>, width: i32) -> Vec<NearMiss> {
    let tolerance = 14.max(width / 80);
    let mut misses = Vec::new();
    let mut ordered = blocks.to_vec();
    ordered.sort_by_key(|b| (b.y, b.x));
    for (j, b) in ordered.iter().enumerate().skip(1) {
        // Only the closest block above in the same column can tell whether this one was meant to line up.
        let above = ordered[..j].iter().rev().find(|a| a.bottom() <= b.y && (b.x - a.x).abs() <= tolerance);
        let Some(a) = above else { continue };
        let centered = (b.center().x - a.center().x).abs() <= 3;
        let right_aligned = (b.right() - a.right()).abs() <= 3;
        // Glyph shapes alone move a text line's left edge by up to about 3 px, and more in large lettering.
        let slack = if text.contains(a) || text.contains(b) { 3.max(a.height.min(b.height) / 12) } else { 3 };
        if (b.x - a.x).abs() > slack && !centered && !right_aligned {
            misses.push(NearMiss { first: *a, second: *b });
        }
    }
    misses
}

fn margins(edges: &Image<bool>) -> Option<[i32; 4]> {
    if !edges.data.contains(&true) {
        return None;
    }
    let (width, height) = (edges.width as i32, edges.height as i32);
    let b = tight(edges, PixelRect::new(0, 0, width, height));
    Some([b.x, b.y, width - b.right(), height - b.bottom()])
}

/// The share of 16 px cells with no edge in them.
fn empty(edges: &Image<bool>) -> f64 {
    let columns = edges.width.div_ceil(CELL_SIZE);
    let mut busy = vec![false; columns];
    let (mut empty, mut cells) = (0, 0);
    for band in edges.data.chunks(edges.width * CELL_SIZE) {
        busy.fill(false);
        for row in band.chunks_exact(edges.width) {
            for (cell, part) in busy.iter_mut().zip(row.chunks(CELL_SIZE)) {
                *cell = *cell || part.contains(&true);
            }
        }
        cells += columns;
        empty += busy.iter().filter(|b| !**b).count();
    }
    empty as f64 / cells as f64
}

/// Every set pixel widened by `sideways` left and right, and then by `updown` above and below.
fn spread(mask: &Image<bool>, sideways: usize, updown: usize) -> Image<bool> {
    let (width, height) = (mask.width, mask.height);
    let mut across = vec![false; width * height];
    for (row, out) in mask.data.chunks_exact(width).zip(across.chunks_exact_mut(width)) {
        // Only what has not been set yet is written, so a dense row costs no more than its width.
        let mut done = 0;
        for x in row.iter().enumerate().filter_map(|(x, set)| set.then_some(x)) {
            let from = done.max(x.saturating_sub(sideways));
            done = width.min(x + sideways + 1);
            out[from..done].fill(true);
        }
    }
    let mut both = vec![false; width * height];
    for (y, out) in both.chunks_exact_mut(width).enumerate() {
        for near in y.saturating_sub(updown)..=(y + updown).min(height - 1) {
            for (o, a) in out.iter_mut().zip(&across[near * width..(near + 1) * width]) {
                *o |= *a;
            }
        }
    }
    Image { data: both, width, height }
}

/// The boxes of the connected groups of set pixels, in the order of their first pixel.
fn components(mask: &Image<bool>) -> impl Iterator<Item = PixelRect> + '_ {
    let (width, height) = (mask.width, mask.height);
    let mut seen = vec![false; mask.data.len()];
    let mut open: Vec<usize> = Vec::new();
    let mut start = 0;
    std::iter::from_fn(move || {
        while start < mask.data.len() && (!mask.data[start] || seen[start]) {
            start += 1;
        }
        if start == mask.data.len() {
            return None;
        }
        seen[start] = true;
        open.push(start);
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        while let Some(i) = open.pop() {
            let (x, y) = (i % width, i / width);
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
            let mut visit = |next: usize| {
                if mask.data[next] && !seen[next] {
                    seen[next] = true;
                    open.push(next);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x < width - 1 {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - width);
            }
            if y < height - 1 {
                visit(i + width);
            }
        }
        Some(PixelRect::new(left as i32, top as i32, (right - left + 1) as i32, (bottom - top + 1) as i32))
    })
}

/// The smallest box around the set pixels inside `within`; empty when there are none.
fn tight(mask: &Image<bool>, within: PixelRect) -> PixelRect {
    let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, -1, -1);
    for (y, row) in (within.y..).zip(mask.rows(within)) {
        let Some(first) = row.iter().position(|e| *e) else { continue };
        let last = row.iter().rposition(|e| *e).unwrap_or(first);
        left = left.min(within.x + first as i32);
        right = right.max(within.x + last as i32);
        top = top.min(y);
        bottom = y;
    }
    if right < 0 { PixelRect::default() } else { PixelRect::new(left, top, right - left + 1, bottom - top + 1) }
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
