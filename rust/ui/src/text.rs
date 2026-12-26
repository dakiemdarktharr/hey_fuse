//! Words, laid out by DirectWrite.

use std::cell::Cell;
use std::ops::Range;

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, HSTRING, IUnknown, w};

use crate::geometry::*;
use crate::paint::Color;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub family: &'static str,
    pub size: f64,
    /// 100 to 950; 400 is regular.
    pub weight: u16,
    pub italic: bool,
}

/// How a stretch of the text differs from the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    /// In UTF-16 units, as DirectWrite counts.
    pub range: Range<u32>,
    pub weight: Option<u16>,
    pub size: Option<f64>,
    pub family: Option<&'static str>,
    pub color: Option<Color>,
    pub italic: bool,
    pub underline: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextSpec {
    pub text: String,
    pub font: Font,
    pub runs: Vec<Run>,
    /// Infinite for one line that is as wide as it gets.
    pub max_width: f64,
    pub align: Align,
    pub wrap: bool,
    /// None: as the font asks.
    pub line_height: Option<f64>,
    /// Cut off with an ellipsis after this many lines.
    pub max_lines: Option<u32>,
}

thread_local! {
    static WRITE: IDWriteFactory = {
        // SAFETY: a plain factory call.
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.expect("Windows 10 and later have DirectWrite")
    };
}

/// Text put on lines. It keeps its place in the string, so a caret and a selection can be drawn.
pub struct TextLayout {
    raw: IDWriteTextLayout,
    size: Size,
    lines: u32,
    colors: Vec<(Range<u32>, Color)>,
    brushes_of: Cell<usize>,
}

fn range(r: &Range<u32>) -> DWRITE_TEXT_RANGE {
    DWRITE_TEXT_RANGE { startPosition: r.start, length: r.end.saturating_sub(r.start) }
}

impl TextLayout {
    pub fn new(spec: &TextSpec) -> Self {
        let text: Vec<u16> = spec.text.encode_utf16().collect();
        let width = if spec.max_width.is_finite() { spec.max_width.max(0.0) as f32 } else { 1e6 };
        // SAFETY: plain calls with values. They fail only for lack of memory: an unknown font falls back to one Windows has.
        unsafe {
            let raw = WRITE.with(|f| {
                let slant = if spec.font.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
                let format = f
                    .CreateTextFormat(
                        &HSTRING::from(spec.font.family),
                        None::<&IDWriteFontCollection>,
                        DWRITE_FONT_WEIGHT(spec.font.weight as i32),
                        slant,
                        DWRITE_FONT_STRETCH_NORMAL,
                        spec.font.size.max(0.1) as f32,
                        w!("en-US"),
                    )
                    .expect("a text format needs only memory");
                f.CreateTextLayout(&text, &format, width, 1e6).expect("a text layout needs only memory")
            });
            let align = match spec.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };
            let _ = raw.SetWordWrapping(if spec.wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if let Some(height) = spec.line_height {
                // Where WPF puts the letters in a line of a given height.
                let _ = raw.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, height as f32, (height * 0.8) as f32);
            }
            for run in &spec.runs {
                let r = range(&run.range);
                if let Some(weight) = run.weight {
                    let _ = raw.SetFontWeight(DWRITE_FONT_WEIGHT(weight as i32), r);
                }
                if let Some(size) = run.size {
                    let _ = raw.SetFontSize(size.max(0.1) as f32, r);
                }
                if let Some(family) = run.family {
                    let _ = raw.SetFontFamilyName(&HSTRING::from(family), r);
                }
                if run.italic {
                    let _ = raw.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, r);
                }
                if run.underline {
                    let _ = raw.SetUnderline(true, r);
                }
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = raw.GetMetrics(&mut m);
            let mut lines = m.lineCount;
            let mut height = m.height as f64;
            if let Some(most) = spec.max_lines.filter(|n| lines > *n) {
                let mut each = vec![DWRITE_LINE_METRICS::default(); lines as usize];
                let mut count = 0;
                let _ = raw.GetLineMetrics(Some(&mut each), &mut count);
                height = each.iter().take(most as usize).map(|l| l.height as f64).sum();
                let _ = raw.SetMaxHeight(height as f32 + 0.5);
                let sign = WRITE.with(|f| f.CreateEllipsisTrimmingSign(&raw)).ok();
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let _ = raw.SetTrimming(&trim, sign.as_ref());
                lines = most;
            }
            let natural = m.widthIncludingTrailingWhitespace.min(m.layoutWidth).max(m.width) as f64;
            // Aligned only once it is known how wide the words are, when nothing limits them.
            if !spec.max_width.is_finite() {
                let _ = raw.SetMaxWidth(natural.ceil() as f32);
            }
            let _ = raw.SetTextAlignment(align);
            let colors = spec.runs.iter().filter_map(|r| r.color.map(|c| (r.range.clone(), c))).collect();
            Self { raw, size: Size::new(natural, height), lines, colors, brushes_of: Cell::new(0) }
        }
    }

    pub(crate) fn raw(&self) -> &IDWriteTextLayout {
        &self.raw
    }

    /// Gives the coloured stretches brushes of the painter that is about to draw them.
    pub(crate) fn color_runs(&self, painter: usize, mut brush: impl FnMut(Color) -> Option<IUnknown>) {
        if self.colors.is_empty() || self.brushes_of.replace(painter) == painter {
            return;
        }
        for (r, color) in &self.colors {
            if let Some(b) = brush(*color) {
                // SAFETY: a plain call; the layout keeps its own reference.
                let _ = unsafe { self.raw.SetDrawingEffect(&b, range(r)) };
            }
        }
    }

    pub fn size(&self) -> Size {
        self.size
    }
    pub fn line_count(&self) -> u32 {
        self.lines
    }

    /// The place in the string nearest to this point, in UTF-16 units.
    pub fn index_at(&self, p: Point) -> u32 {
        let (mut trailing, mut inside) = (BOOL::default(), BOOL::default());
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: the results live through the call.
        let _ = unsafe { self.raw.HitTestPoint(p.x as f32, p.y as f32, &mut trailing, &mut inside, &mut m) };
        m.textPosition + if trailing.as_bool() { m.length } else { 0 }
    }

    /// Where a caret before this place in the string stands: its top, and the height of its line.
    pub fn caret(&self, index: u32) -> (Point, f64) {
        let (mut x, mut y) = (0f32, 0f32);
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: the results live through the call.
        let _ = unsafe { self.raw.HitTestTextPosition(index, false, &mut x, &mut y, &mut m) };
        (pt(x as f64, y as f64), m.height as f64)
    }

    /// The boxes behind a stretch of the text, one for each line it is on.
    pub fn boxes(&self, r: Range<u32>) -> Vec<Rect> {
        if r.is_empty() {
            return vec![];
        }
        let mut count = 0;
        let mut found = vec![DWRITE_HIT_TEST_METRICS::default(); self.lines as usize + 4];
        // SAFETY: the results live through the calls. The first says how many there are when there is no room for all.
        unsafe {
            if self.raw.HitTestTextRange(r.start, r.end - r.start, 0.0, 0.0, Some(&mut found), &mut count).is_err() {
                found.resize(count as usize, Default::default());
                let _ = self.raw.HitTestTextRange(r.start, r.end - r.start, 0.0, 0.0, Some(&mut found), &mut count);
            }
        }
        found.iter().take(count as usize).map(|m| rect(m.left as f64, m.top as f64, m.width as f64, m.height as f64)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(text: &str) -> TextSpec {
        TextSpec {
            text: text.into(),
            font: Font { family: "Segoe UI", size: 14.0, weight: 400, italic: false },
            runs: vec![],
            max_width: f64::INFINITY,
            align: Align::Left,
            wrap: true,
            line_height: None,
            max_lines: None,
        }
    }

    #[test]
    fn words_wrap_and_stop_after_the_last_allowed_line() {
        let one = TextLayout::new(&spec("Nâng tương phản của tiêu đề này lên một chút"));
        assert_eq!(one.line_count(), 1);
        let three = TextLayout::new(&TextSpec { max_width: 90.0, ..spec("Nâng tương phản của tiêu đề này lên một chút") });
        assert!(three.line_count() >= 3 && three.size().w <= 90.0, "{} {:?}", three.line_count(), three.size());
        let cut =
            TextLayout::new(&TextSpec {
                max_width: 90.0, max_lines: Some(2), ..spec("Nâng tương phản của tiêu đề này lên một chút")
            });
        assert_eq!(cut.line_count(), 2);
        assert!((cut.size().h - one.size().h * 2.0).abs() < 0.5);
    }

    #[test]
    fn a_caret_and_a_click_agree_on_the_place() {
        let t = TextLayout::new(&spec("Tiếng Việt có dấu"));
        for i in 0..=17 {
            let (at, h) = t.caret(i);
            assert_eq!(t.index_at(at + pt(0.1, h / 2.0)), i);
        }
        assert_eq!(t.boxes(0..5).len(), 1);
        assert!(t.boxes(3..3).is_empty());
    }
}
