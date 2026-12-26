//! Words, laid out by DirectWrite.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ops::Range;

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, HSTRING, IUnknown, Ref, Result, implement, w};

use crate::geometry::*;
use crate::paint::{Color, Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub family: Cow<'static, str>,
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
    pub strike: bool,
    /// Painted behind it.
    pub back: Option<Color>,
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
                let (family, stretch) = narrow(&spec.font.family);
                let format = f
                    .CreateTextFormat(
                        &HSTRING::from(family),
                        None::<&IDWriteFontCollection>,
                        DWRITE_FONT_WEIGHT(spec.font.weight as i32),
                        slant,
                        stretch,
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
                if run.strike {
                    let _ = raw.SetStrikethrough(true, r);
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

    /// From the top to where the letters of the first line stand.
    pub fn baseline(&self) -> f64 {
        let mut each = vec![DWRITE_LINE_METRICS::default(); self.lines.max(1) as usize];
        let mut count = 0;
        // SAFETY: the results live through the call.
        let _ = unsafe { self.raw.GetLineMetrics(Some(&mut each), &mut count) };
        each[0].baseline as f64
    }

    /// The letters as shapes, with the top left of the text at zero. None when there is nothing to see.
    pub fn outline(&self) -> Option<Path> {
        let tracer: IDWriteTextRenderer = Tracer.into();
        // SAFETY: the renderer lives through the call and is called on this thread only.
        let _ = unsafe { self.raw.Draw(None, &tracer, 0.0, 0.0) };
        let letters = TRACED.take();
        (!letters.is_empty()).then(|| Path::group(&letters))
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

/// The words Windows adds to the name of a family for each weight, which DirectWrite leaves out of it.
const WEIGHTS: [(&str, u16); 9] = [
    (" Thin", 100),
    (" ExtraLight", 200),
    (" Light", 300),
    (" Semilight", 350),
    (" Medium", 500),
    (" SemiBold", 600),
    (" ExtraBold", 800),
    (" Black", 900),
    (" Heavy", 900),
];

/// How DirectWrite calls this font, and the weight that was in its name. None when this PC does not have it.
pub fn find_family(name: &str) -> Option<(String, Option<u16>)> {
    let has = |name: &str| {
        WRITE
            .with(|f| {
                let (mut fonts, mut index, mut exists) = (None, 0, BOOL::default());
                // SAFETY: the results live through the calls.
                unsafe {
                    f.GetSystemFontCollection(&mut fonts, false).ok()?;
                    fonts?.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists).ok()?;
                }
                exists.as_bool().then_some(())
            })
            .is_some()
    };
    if has(name) {
        return Some((name.into(), None));
    }
    WEIGHTS.iter().find_map(|(word, weight)| {
        let at = name.len().checked_sub(word.len())?;
        let family = name.get(..at).filter(|_| name.get(at..).is_some_and(|end| end.eq_ignore_ascii_case(word)))?;
        has(family).then(|| (family.to_string(), Some(*weight)))
    })
}

/// DirectWrite keeps the narrow faces in their family, and leaves the word out of its name.
fn narrow(name: &str) -> (&str, DWRITE_FONT_STRETCH) {
    let family = name.strip_suffix(" Condensed").or_else(|| name.strip_suffix(" Narrow"));
    match family.filter(|family| find_family(name).is_none() && find_family(family).is_some()) {
        Some(family) => (family, DWRITE_FONT_STRETCH_CONDENSED),
        None => (name, DWRITE_FONT_STRETCH_NORMAL),
    }
}

// Not in the tracer itself: COM objects must be fit for any thread, and shapes belong to this one.
thread_local!(static TRACED: RefCell<Vec<Path>> = const { RefCell::new(vec![]) });

/// Collects the outlines of letters instead of drawing them.
#[implement(IDWriteTextRenderer)]
struct Tracer;

impl IDWriteTextRenderer_Impl for Tracer_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        _: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: DirectWrite hands over a run whose arrays live through this call; missing ones are null.
        unsafe {
            let run = &*run;
            let Some(face) = &*run.fontFace else { return Ok(()) };
            let given = |p: *const f32| (!p.is_null()).then_some(p);
            let offsets = (!run.glyphOffsets.is_null()).then_some(run.glyphOffsets);
            let letters = Path::from_sink(|sink| {
                let is_right_to_left = run.bidiLevel % 2 == 1;
                face.GetGlyphRunOutline(
                    run.fontEmSize,
                    run.glyphIndices,
                    given(run.glyphAdvances),
                    offsets,
                    run.glyphCount,
                    run.isSideways.as_bool(),
                    is_right_to_left,
                    sink,
                )
            })?;
            TRACED.with_borrow_mut(|t| t.push(letters.transformed(Matrix::shift(x as f64, y as f64))));
        }
        Ok(())
    }
    fn DrawUnderline(&self, _: *const c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(&self, _: *const c_void, _: f32, _: f32, _: *const DWRITE_STRIKETHROUGH, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
}

impl IDWritePixelSnapping_Impl for Tracer_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(true.into())
    }
    fn GetCurrentTransform(&self, _: *const c_void, transform: *mut DWRITE_MATRIX) -> Result<()> {
        // SAFETY: DirectWrite's own place for the answer.
        unsafe { *transform = DWRITE_MATRIX { m11: 1.0, m22: 1.0, ..Default::default() } };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(text: &str) -> TextSpec {
        TextSpec {
            text: text.into(),
            font: Font { family: "Segoe UI".into(), size: 14.0, weight: 400, italic: false },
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
    fn letters_have_shapes_that_stand_on_the_baseline() {
        let t = TextLayout::new(&TextSpec { font: Font { size: 100.0, ..spec("").font }, ..spec("HH") });
        let shape = t.outline().unwrap().bounds();
        assert!((shape.bottom() - t.baseline()).abs() < 1.0 && shape.w < t.size().w && shape.h > 60.0, "{shape:?}");
        assert!(TextLayout::new(&spec("")).outline().is_none());
    }

    #[test]
    fn fonts_are_found_by_the_name_windows_shows() {
        assert_eq!(find_family("Segoe UI"), Some(("Segoe UI".into(), None)));
        assert_eq!(find_family("Segoe UI Black"), Some(("Segoe UI".into(), Some(900))));
        assert_eq!(find_family("No Such Face"), None);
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
