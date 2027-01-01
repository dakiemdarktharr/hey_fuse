//! Drawing. Direct2D does it in software straight into a window's bitmap, so Fuse holds no graphics device: that alone would cost more
//! memory than everything else it draws with.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::mem::ManuallyDrop;
use std::rc::Rc;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{Interface, Result};
use windows_numerics::{Matrix3x2, Vector2};

use crate::geometry::*;
use crate::text::TextLayout;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const CLEAR: Self = Self::argb(0, 0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const BLACK: Self = Self::rgb(0, 0, 0);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::argb(255, r, g, b)
    }
    pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a }
    }
    pub const fn alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }
    /// "#1F6FEB", "#FFF" or "#801F6FEB", with or without the number sign.
    pub fn hex(text: &str) -> Option<Self> {
        let h = text.trim().trim_start_matches('#');
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        let [a, r, g, b] = v.to_be_bytes();
        match h.len() {
            3 => Some(Self::rgb((v >> 8 & 15) as u8 * 17, (v >> 4 & 15) as u8 * 17, (v & 15) as u8 * 17)),
            6 => Some(Self::rgb(r, g, b)),
            8 => Some(Self::argb(a, r, g, b)),
            _ => None,
        }
    }
    fn d2d(self) -> D2D1_COLOR_F {
        let f = |v: u8| v as f32 / 255.0;
        D2D1_COLOR_F { r: f(self.r), g: f(self.g), b: f(self.b), a: f(self.a) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(Color),
    Linear { from: Point, to: Point, stops: Vec<(f64, Color)> },
    Radial { center: Point, radius: Point, stops: Vec<(f64, Color)> },
}

impl From<Color> for Brush {
    fn from(c: Color) -> Self {
        Self::Solid(c)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cap {
    #[default]
    Round,
    Flat,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Join {
    #[default]
    Round,
    /// Pointed, up to four line widths.
    Miter,
    Bevel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pen {
    pub brush: Brush,
    pub width: f64,
    pub cap: Cap,
    pub dash_cap: Cap,
    pub join: Join,
    /// Lengths of line and gap, in line widths.
    pub dash: Vec<f64>,
    pub dash_offset: f64,
}

pub fn pen(brush: impl Into<Brush>, width: f64) -> Pen {
    Pen { brush: brush.into(), width, cap: Cap::Round, dash_cap: Cap::Flat, join: Join::Round, dash: vec![], dash_offset: 0.0 }
}

impl Pen {
    pub fn flat(self) -> Self {
        Self { cap: Cap::Flat, ..self }
    }
    pub fn dashed(self, dash: &[f64]) -> Self {
        Self { dash: dash.to_vec(), ..self }
    }
    pub fn offset(self, dash_offset: f64) -> Self {
        Self { dash_offset, ..self }
    }
}

thread_local! {
    static FACTORY: ID2D1Factory = {
        let options = D2D1_FACTORY_OPTIONS::default();
        // SAFETY: a plain factory call; the factory stays on this thread, as single-threaded asks.
        unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&options)) }.expect("Windows 10 and later have Direct2D")
    };
}

pub(crate) fn factory<R>(f: impl FnOnce(&ID2D1Factory) -> R) -> R {
    FACTORY.with(f)
}

const fn v(p: Point) -> Vector2 {
    Vector2 { x: p.x as f32, y: p.y as f32 }
}

const fn rf(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x as f32, top: r.y as f32, right: r.right() as f32, bottom: r.bottom() as f32 }
}

fn from_rf(r: D2D_RECT_F) -> Rect {
    // Direct2D says "nothing" with an upside-down rectangle.
    if r.right < r.left || r.bottom < r.top {
        return Rect::default();
    }
    rect(r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64)
}

pub(crate) fn mx(m: Matrix) -> Matrix3x2 {
    Matrix3x2 { m11: m.m11 as f32, m12: m.m12 as f32, m21: m.m21 as f32, m22: m.m22 as f32, m31: m.dx as f32, m32: m.dy as f32 }
}

/// How finely curves are cut into lines when a shape is measured.
const TOLERANCE: f32 = 0.05;

/// An outline that never changes. Cheap to copy.
#[derive(Clone)]
pub struct Path(ID2D1Geometry);

impl Path {
    pub fn build(draw: impl FnOnce(&mut PathBuilder)) -> Self {
        // SAFETY: the sink is used only between Open and Close, and the builder closes an open figure first.
        unsafe {
            let path = factory(|f| f.CreatePathGeometry()).expect("a path needs only memory");
            let sink = path.Open().expect("a new path opens");
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            let mut builder = PathBuilder { sink: sink.clone(), is_open: false, at: Point::default(), start: Point::default() };
            draw(&mut builder);
            builder.end(D2D1_FIGURE_END_OPEN);
            // A figure with an infinite or missing number is an error only here. It then draws nothing, as in WPF.
            let _ = sink.Close();
            Self(path.into())
        }
    }

    pub fn rect(r: Rect) -> Self {
        // SAFETY: plain calls with values.
        unsafe { Self(factory(|f| f.CreateRectangleGeometry(&rf(r))).expect("a rectangle needs only memory").into()) }
    }
    pub fn rounded(r: Rect, radius: f64) -> Self {
        // SAFETY: as above.
        unsafe { Self(factory(|f| f.CreateRoundedRectangleGeometry(&rounded(r, radius))).expect("a rectangle needs only memory").into()) }
    }
    /// Corners that are rounder one way than the other.
    pub fn rounded_xy(r: Rect, rx: f64, ry: f64) -> Self {
        let shape = D2D1_ROUNDED_RECT { rect: rf(r), radiusX: rx as f32, radiusY: ry as f32 };
        // SAFETY: as above.
        unsafe { Self(factory(|f| f.CreateRoundedRectangleGeometry(&shape)).expect("a rectangle needs only memory").into()) }
    }
    /// Several shapes as one, filled wherever any of them is.
    pub fn group(paths: &[Path]) -> Self {
        let all: Vec<_> = paths.iter().map(|p| Some(p.0.clone())).collect();
        // SAFETY: as above; the group keeps its own references.
        unsafe { Self(factory(|f| f.CreateGeometryGroup(D2D1_FILL_MODE_WINDING, &all)).expect("a group needs only memory").into()) }
    }
    /// Drawn by someone who only knows Direct2D's own sink.
    pub(crate) fn from_sink(draw: impl FnOnce(&ID2D1SimplifiedGeometrySink) -> Result<()>) -> Result<Self> {
        // SAFETY: the sink is used only between Open and Close.
        unsafe {
            let path = factory(|f| f.CreatePathGeometry())?;
            let sink = path.Open()?;
            draw(&sink.cast()?)?;
            sink.Close()?;
            Ok(Self(path.into()))
        }
    }
    pub fn ellipse(center: Point, rx: f64, ry: f64) -> Self {
        // SAFETY: as above.
        unsafe { Self(factory(|f| f.CreateEllipseGeometry(&ellipse(center, rx, ry))).expect("an ellipse needs only memory").into()) }
    }
    /// Straight lines through the points.
    pub fn lines(points: &[Point], close: bool) -> Self {
        Self::build(|b| {
            let Some((first, rest)) = points.split_first() else { return };
            b.move_to(*first);
            rest.iter().for_each(|p| b.line_to(*p));
            if close {
                b.close();
            }
        })
    }

    pub fn transformed(&self, m: Matrix) -> Self {
        // SAFETY: a plain call with values.
        unsafe { Self(factory(|f| f.CreateTransformedGeometry(&self.0, &mx(m))).expect("a moved path needs only memory").into()) }
    }

    /// What it and another shape both cover.
    pub fn shared(&self, other: &Path) -> Self {
        // SAFETY: a plain call; both shapes outlive it.
        let made =
            Self::from_sink(|sink| unsafe { self.0.CombineWithGeometry(&other.0, D2D1_COMBINE_MODE_INTERSECT, None, TOLERANCE, sink) });
        made.unwrap_or_else(|_| Self::lines(&[], false))
    }

    pub fn bounds(&self) -> Rect {
        // SAFETY: a plain call.
        unsafe { self.0.GetBounds(None) }.map_or(Rect::default(), from_rf)
    }
    /// The bounds with a round pen of this width along it.
    pub fn stroke_bounds(&self, width: f64) -> Rect {
        // SAFETY: a plain call.
        unsafe { self.0.GetWidenedBounds(width as f32, None, None, TOLERANCE) }.map_or(Rect::default(), from_rf)
    }
    pub fn contains(&self, p: Point) -> bool {
        // SAFETY: a plain call.
        unsafe { self.0.FillContainsPoint(v(p), None, TOLERANCE) }.is_ok_and(|b| b.as_bool())
    }
    pub(crate) fn raw(&self) -> &ID2D1Geometry {
        &self.0
    }
    pub fn length(&self) -> f64 {
        // SAFETY: a plain call.
        unsafe { self.0.ComputeLength(None, TOLERANCE) }.unwrap_or(0.0) as f64
    }
    /// The place this far along it, and which way it runs there.
    pub fn at_length(&self, length: f64) -> (Point, Point) {
        let (mut p, mut t) = (Vector2::default(), Vector2::default());
        // SAFETY: both results live through the call.
        let _ = unsafe { self.0.ComputePointAtLength(length as f32, None, TOLERANCE, Some(&mut p), Some(&mut t)) };
        (pt(p.x as f64, p.y as f64), pt(t.x as f64, t.y as f64))
    }
}

pub struct PathBuilder {
    sink: ID2D1GeometrySink,
    is_open: bool,
    at: Point,
    start: Point,
}

impl PathBuilder {
    fn end(&mut self, how: D2D1_FIGURE_END) {
        if std::mem::take(&mut self.is_open) {
            // SAFETY: a figure is open.
            unsafe { self.sink.EndFigure(how) }
        }
    }
    fn begin(&mut self) {
        if !self.is_open {
            self.is_open = true;
            self.start = self.at;
            // SAFETY: no figure is open.
            unsafe { self.sink.BeginFigure(v(self.at), D2D1_FIGURE_BEGIN_FILLED) }
        }
    }
    pub fn current(&self) -> Point {
        self.at
    }
    pub fn move_to(&mut self, p: Point) {
        self.end(D2D1_FIGURE_END_OPEN);
        self.at = p;
    }
    pub fn line_to(&mut self, p: Point) {
        self.begin();
        // SAFETY: a figure is open.
        unsafe { self.sink.AddLine(v(p)) }
        self.at = p;
    }
    pub fn quad_to(&mut self, c: Point, p: Point) {
        self.begin();
        // SAFETY: a figure is open.
        unsafe { self.sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(c), point2: v(p) }) }
        self.at = p;
    }
    pub fn cubic_to(&mut self, a: Point, b: Point, p: Point) {
        self.begin();
        // SAFETY: a figure is open.
        unsafe { self.sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(a), point2: v(b), point3: v(p) }) }
        self.at = p;
    }
    pub fn arc_to(&mut self, p: Point, rx: f64, ry: f64, angle: f64, large: bool, clockwise: bool) {
        self.begin();
        let arc = D2D1_ARC_SEGMENT {
            point: v(p),
            size: D2D_SIZE_F { width: rx as f32, height: ry as f32 },
            rotationAngle: angle as f32,
            sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
            arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
        };
        // SAFETY: a figure is open.
        unsafe { self.sink.AddArc(&arc) }
        self.at = p;
    }
    pub fn close(&mut self) {
        if self.is_open {
            self.end(D2D1_FIGURE_END_CLOSED);
            self.at = self.start;
        }
    }
}

fn rounded(r: Rect, radius: f64) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0) as f32;
    D2D1_ROUNDED_RECT { rect: rf(r), radiusX: radius, radiusY: radius }
}

fn ellipse(center: Point, rx: f64, ry: f64) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE { point: v(center), radiusX: rx as f32, radiusY: ry as f32 }
}

/// A picture in memory: premultiplied BGRA, four bytes a pixel, rows without gaps. Cheap to copy.
#[derive(Clone)]
pub struct Image(Rc<ImageData>);

struct ImageData {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    /// Made for the target that drew it last; most pictures are only ever drawn on one.
    ready: RefCell<Option<(usize, ID2D1Bitmap)>>,
}

impl Image {
    /// Panics when the pixels are not width × height × 4 bytes: that is a mistake in the caller, never in a file.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        assert_eq!(pixels.len(), width as usize * height as usize * 4);
        Self(Rc::new(ImageData { width, height, pixels, ready: RefCell::new(None) }))
    }
    pub fn width(&self) -> u32 {
        self.0.width
    }
    pub fn height(&self) -> u32 {
        self.0.height
    }
    /// Smaller, each new pixel the average of all it stands for, so fine lines fade instead of breaking up.
    pub fn shrunk(&self, width: u32, height: u32) -> Self {
        let (w, h) = (width.clamp(1, self.width().max(1)), height.clamp(1, self.height().max(1)));
        let (from_w, from_h) = (self.width() as usize, self.height() as usize);
        let span = |i: u32, to: u32, from: usize| {
            let at = |i: u32| i as usize * from / to as usize;
            at(i)..at(i + 1).max(at(i) + 1)
        };
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let (rows, columns) = (span(y, h, from_h), span(x, w, from_w));
                let count = (rows.len() * columns.len()) as u32;
                let mut sum = [0u32; 4];
                for row in rows {
                    for p in self.pixels()[(row * from_w + columns.start) * 4..(row * from_w + columns.end) * 4].as_chunks::<4>().0 {
                        sum.iter_mut().zip(p).for_each(|(s, v)| *s += *v as u32);
                    }
                }
                pixels.extend(sum.map(|s| ((s + count / 2) / count) as u8));
            }
        }
        Self::new(w, h, pixels)
    }
    pub fn pixels(&self) -> &[u8] {
        &self.0.pixels
    }
}

impl PartialEq for Image {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

/// A bitmap that can be drawn on and handed to Windows as a window's picture.
pub struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Surface {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        let (width, height) = (width.max(1), height.max(1));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: the first row is the top one.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the bitmap is selected into a DC of its own and both live until Drop; `bits` belongs to the bitmap.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) => bitmap,
                Err(error) => {
                    let _ = DeleteDC(dc);
                    return Err(error);
                }
            };
            let before = SelectObject(dc, bitmap.into());
            Ok(Self { dc, bitmap, before, bits: bits.cast(), width, height })
        }
    }
    pub fn width(&self) -> i32 {
        self.width
    }
    pub fn height(&self) -> i32 {
        self.height
    }
    pub(crate) fn dc(&self) -> HDC {
        self.dc
    }
    /// Premultiplied BGRA rows from the top, without gaps.
    pub fn pixels(&self) -> &[u8] {
        // SAFETY: the section holds exactly this many bytes, and GDI has finished with them after the flush.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, self.width as usize * self.height as usize * 4)
        }
    }
    pub fn to_image(&self) -> Image {
        Image::new(self.width as u32, self.height as u32, self.pixels().to_vec())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and nothing else holds them.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Draws on surfaces of any size. One is enough for a thread.
pub struct Painter {
    target: ID2D1DCRenderTarget,
    solid: ID2D1SolidColorBrush,
    strokes: RefCell<Vec<(StrokeKey, ID2D1StrokeStyle)>>,
}

#[derive(Clone, PartialEq, Eq)]
struct StrokeKey(u64);

impl Painter {
    pub fn new() -> Result<Self> {
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        // SAFETY: plain calls with values.
        unsafe {
            let target = factory(|f| f.CreateDCRenderTarget(&properties))?;
            let solid = target.CreateSolidColorBrush(&Color::BLACK.d2d(), None)?;
            // ClearType needs to know what is behind the letters, and behind a see-through window is anything.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Self { target, solid, strokes: RefCell::new(vec![]) })
        }
    }

    /// Clears `dirty` (in pixels) and lets `draw` paint it. Drawing outside it changes nothing. Units are scaled by `scale`.
    pub fn paint(&self, on: &Surface, dirty: RECT, scale: f64, draw: impl FnOnce(&mut Canvas)) -> Result<()> {
        let part =
            RECT { left: dirty.left.max(0), top: dirty.top.max(0), right: dirty.right.min(on.width), bottom: dirty.bottom.min(on.height) };
        if part.right <= part.left || part.bottom <= part.top {
            return Ok(());
        }
        // SAFETY: the DC and its bitmap outlive the drawing, which ends before this returns.
        unsafe {
            // Bound to the whole surface, and clipped: only the clipped part is copied back.
            self.target.BindDC(on.dc, &RECT { left: 0, top: 0, right: on.width, bottom: on.height })?;
            self.target.BeginDraw();
            self.target.SetTransform(&mx(Matrix::IDENTITY));
            let clip = rect(part.left as f64, part.top as f64, (part.right - part.left) as f64, (part.bottom - part.top) as f64);
            self.target.PushAxisAlignedClip(&rf(clip), D2D1_ANTIALIAS_MODE_ALIASED);
            self.target.Clear(Some(&Color::CLEAR.d2d()));
            let base = Matrix::scale(scale, scale);
            let mut canvas = Canvas { painter: self, stack: vec![], now: base, scale, dirty: clip };
            self.target.SetTransform(&mx(base));
            draw(&mut canvas);
            canvas.unwind(0);
            self.target.PopAxisAlignedClip();
            self.target.EndDraw(None, None)
        }
    }

    fn stroke(&self, pen: &Pen) -> Option<ID2D1StrokeStyle> {
        let mut hash = std::hash::DefaultHasher::new();
        (pen.cap, pen.dash_cap, pen.join, pen.dash.iter().map(|d| d.to_bits()).collect::<Vec<_>>(), pen.dash_offset.to_bits())
            .hash(&mut hash);
        let key = StrokeKey(hash.finish());
        let mut strokes = self.strokes.borrow_mut();
        if let Some((_, found)) = strokes.iter().find(|(k, _)| *k == key) {
            return Some(found.clone());
        }
        let cap = |c| match c {
            Cap::Round => D2D1_CAP_STYLE_ROUND,
            Cap::Flat => D2D1_CAP_STYLE_FLAT,
            Cap::Square => D2D1_CAP_STYLE_SQUARE,
        };
        let properties = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: cap(pen.cap),
            endCap: cap(pen.cap),
            dashCap: cap(pen.dash_cap),
            lineJoin: match pen.join {
                Join::Round => D2D1_LINE_JOIN_ROUND,
                Join::Miter => D2D1_LINE_JOIN_MITER_OR_BEVEL,
                Join::Bevel => D2D1_LINE_JOIN_BEVEL,
            },
            miterLimit: 4.0,
            dashStyle: if pen.dash.is_empty() { D2D1_DASH_STYLE_SOLID } else { D2D1_DASH_STYLE_CUSTOM },
            dashOffset: pen.dash_offset as f32,
        };
        let dash: Vec<f32> = pen.dash.iter().map(|d| *d as f32).collect();
        // SAFETY: a plain call with values.
        let made = unsafe { factory(|f| f.CreateStrokeStyle(&properties, (!dash.is_empty()).then_some(&dash[..]))) }.ok()?;
        // A moving dash makes a new one each frame.
        if strokes.len() >= 24 {
            strokes.remove(0);
        }
        strokes.push((key, made.clone()));
        Some(made)
    }
}

enum Pushed {
    Transform(Matrix),
    Clip,
    Layer,
}

/// What a picture is drawn with, in units. Whatever is pushed ends with the closure it was pushed for.
pub struct Canvas<'a> {
    painter: &'a Painter,
    stack: Vec<Pushed>,
    now: Matrix,
    scale: f64,
    /// In pixels.
    dirty: Rect,
}

impl Canvas<'_> {
    /// Whether anything drawn in there now can be seen.
    pub fn is_dirty(&self, part: Rect) -> bool {
        !self.now.bounds(part).intersect(self.dirty).is_empty()
    }

    /// Draws `area` on its own and puts it here out of focus. The radius is WPF's: three times the spread.
    pub fn blurred(&mut self, area: Rect, radius: f64, draw: impl FnOnce(&mut Canvas)) {
        let k = self.scale;
        let (w, h) = ((area.w * k).ceil() as i32, (area.h * k).ceil() as i32);
        let drawn = picture(w, h, k, |c| c.with_transform(Matrix::shift(-area.x, -area.y), draw));
        let Ok(surface) = drawn else { return };
        let mut pixels = surface.pixels().to_vec();
        blur(&mut pixels, w.max(1) as usize, h.max(1) as usize, radius / 3.0 * k);
        let image = Image::new(surface.width() as u32, surface.height() as u32, pixels);
        self.image(&image, rect(area.x, area.y, w as f64 / k, h as f64 / k), None, 1.0);
    }

    /// Pixels in a unit, before any transform.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    fn target(&self) -> &ID2D1DCRenderTarget {
        &self.painter.target
    }

    fn unwind(&mut self, to: usize) {
        while self.stack.len() > to {
            // SAFETY: each undoes what was pushed last.
            unsafe {
                match self.stack.pop() {
                    Some(Pushed::Transform(m)) => {
                        self.now = m;
                        self.target().SetTransform(&mx(m));
                    }
                    Some(Pushed::Clip) => self.target().PopAxisAlignedClip(),
                    Some(Pushed::Layer) => self.target().PopLayer(),
                    None => {}
                }
            }
        }
    }

    pub fn with_transform(&mut self, m: Matrix, draw: impl FnOnce(&mut Self)) {
        let depth = self.stack.len();
        self.stack.push(Pushed::Transform(self.now));
        self.now = m.then(self.now);
        // SAFETY: a plain call with values.
        unsafe { self.target().SetTransform(&mx(self.now)) };
        draw(self);
        self.unwind(depth);
    }

    pub fn with_clip(&mut self, r: Rect, draw: impl FnOnce(&mut Self)) {
        let depth = self.stack.len();
        self.stack.push(Pushed::Clip);
        // SAFETY: popped by unwind.
        unsafe { self.target().PushAxisAlignedClip(&rf(r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        draw(self);
        self.unwind(depth);
    }

    pub fn with_opacity(&mut self, opacity: f64, draw: impl FnOnce(&mut Self)) {
        if opacity >= 1.0 {
            draw(self);
        } else if opacity > 0.0 {
            self.with_layer(None, opacity, draw);
        }
    }

    pub fn with_shape(&mut self, shape: &Path, draw: impl FnOnce(&mut Self)) {
        self.with_layer(Some(shape), 1.0, draw);
    }

    fn with_layer(&mut self, shape: Option<&Path>, opacity: f64, draw: impl FnOnce(&mut Self)) {
        const FAR: f32 = 1e7;
        let mut layer = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F { left: -FAR, top: -FAR, right: FAR, bottom: FAR },
            geometricMask: ManuallyDrop::new(shape.map(|s| s.0.clone())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: mx(Matrix::IDENTITY),
            opacity: opacity as f32,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        let depth = self.stack.len();
        self.stack.push(Pushed::Layer);
        // SAFETY: popped by unwind; Direct2D keeps its own reference to the mask, so ours is released once.
        unsafe {
            self.target().PushLayer(&layer, None::<&ID2D1Layer>);
            ManuallyDrop::drop(&mut layer.geometricMask);
        }
        draw(self);
        self.unwind(depth);
    }

    fn with_brush(&self, brush: &Brush, f: impl FnOnce(&ID2D1RenderTarget, &ID2D1Brush)) {
        let target = self.target();
        // SAFETY: plain calls with values that live through them.
        unsafe {
            match brush {
                Brush::Solid(c) => {
                    self.painter.solid.SetColor(&c.d2d());
                    f(target, &self.painter.solid);
                }
                Brush::Linear { from, to, stops } => {
                    let Ok(stops) = gradient(target, stops) else { return };
                    let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(*from), endPoint: v(*to) };
                    if let Ok(b) = target.CreateLinearGradientBrush(&line, None, &stops) {
                        f(target, &b);
                    }
                }
                Brush::Radial { center, radius, stops } => {
                    let Ok(stops) = gradient(target, stops) else { return };
                    let round = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        center: v(*center),
                        gradientOriginOffset: Vector2::default(),
                        radiusX: radius.x as f32,
                        radiusY: radius.y as f32,
                    };
                    if let Ok(b) = target.CreateRadialGradientBrush(&round, None, &stops) {
                        f(target, &b);
                    }
                }
            }
        }
    }

    pub fn fill(&mut self, path: &Path, brush: impl Into<Brush>) {
        // SAFETY: drawing calls between BeginDraw and EndDraw; the same holds for every one below.
        self.with_brush(&brush.into(), |t, b| unsafe { t.FillGeometry(&path.0, b, None::<&ID2D1Brush>) });
    }
    pub fn stroke(&mut self, path: &Path, pen: &Pen) {
        let style = self.painter.stroke(pen);
        self.with_brush(&pen.brush, |t, b| unsafe { t.DrawGeometry(&path.0, b, pen.width as f32, style.as_ref()) });
    }
    pub fn fill_rect(&mut self, r: Rect, brush: impl Into<Brush>) {
        self.with_brush(&brush.into(), |t, b| unsafe { t.FillRectangle(&rf(r), b) });
    }
    pub fn stroke_rect(&mut self, r: Rect, pen: &Pen) {
        let style = self.painter.stroke(pen);
        self.with_brush(&pen.brush, |t, b| unsafe { t.DrawRectangle(&rf(r), b, pen.width as f32, style.as_ref()) });
    }
    pub fn fill_rounded(&mut self, r: Rect, radius: f64, brush: impl Into<Brush>) {
        self.with_brush(&brush.into(), |t, b| unsafe { t.FillRoundedRectangle(&rounded(r, radius), b) });
    }
    pub fn stroke_rounded(&mut self, r: Rect, radius: f64, pen: &Pen) {
        let style = self.painter.stroke(pen);
        self.with_brush(&pen.brush, |t, b| unsafe { t.DrawRoundedRectangle(&rounded(r, radius), b, pen.width as f32, style.as_ref()) });
    }
    pub fn fill_ellipse(&mut self, center: Point, rx: f64, ry: f64, brush: impl Into<Brush>) {
        self.with_brush(&brush.into(), |t, b| unsafe { t.FillEllipse(&ellipse(center, rx, ry), b) });
    }
    pub fn stroke_ellipse(&mut self, center: Point, rx: f64, ry: f64, pen: &Pen) {
        let style = self.painter.stroke(pen);
        self.with_brush(&pen.brush, |t, b| unsafe { t.DrawEllipse(&ellipse(center, rx, ry), b, pen.width as f32, style.as_ref()) });
    }
    pub fn line(&mut self, from: Point, to: Point, pen: &Pen) {
        let style = self.painter.stroke(pen);
        self.with_brush(&pen.brush, |t, b| unsafe { t.DrawLine(v(from), v(to), b, pen.width as f32, style.as_ref()) });
    }

    /// Letters that have a colour of their own keep it.
    pub fn text(&mut self, at: Point, text: &TextLayout, color: Color) {
        text.color_runs(self.target().as_raw() as usize, |color| {
            // SAFETY: a plain call; the brush belongs to this target, which is the one drawing.
            unsafe { self.target().CreateSolidColorBrush(&color.d2d(), None) }.ok().and_then(|b| b.cast().ok())
        });
        self.with_brush(&color.into(), |t, b| unsafe { t.DrawTextLayout(v(at), text.raw(), b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) });
    }

    /// The part `from` of the picture (in its pixels; all of it when None) stretched over `to`.
    pub fn image(&mut self, image: &Image, to: Rect, from: Option<Rect>, opacity: f64) {
        let target = self.target();
        let id = target.as_raw() as usize;
        let mut ready = image.0.ready.borrow_mut();
        if ready.as_ref().is_none_or(|(on, _)| *on != id) {
            let properties = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U { width: image.width(), height: image.height() };
            // SAFETY: the pixels are width × height × 4 bytes, checked when the image was made, and are copied.
            *ready = unsafe { target.CreateBitmap(size, Some(image.pixels().as_ptr().cast()), image.width() * 4, &properties) }
                .ok()
                .map(|b| (id, b));
        }
        let Some((_, bitmap)) = ready.as_ref() else { return };
        let from = from.map(rf);
        // SAFETY: both rectangles live through the call.
        unsafe {
            target.DrawBitmap(
                bitmap,
                Some(&rf(to)),
                opacity as f32,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                from.as_ref().map(|r| r as *const _),
            )
        };
    }
}

fn gradient(target: &ID2D1RenderTarget, stops: &[(f64, Color)]) -> Result<ID2D1GradientStopCollection> {
    let stops: Vec<_> = stops.iter().map(|(at, c)| D2D1_GRADIENT_STOP { position: *at as f32, color: c.d2d() }).collect();
    // SAFETY: a plain call with values.
    unsafe { target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
}

/// Draws once into a picture of its own, such as one for the clipboard. May be used while something else is being drawn.
pub fn picture(width: i32, height: i32, scale: f64, draw: impl FnOnce(&mut Canvas)) -> Result<Surface> {
    // A painter is busy until it is done, so a picture within a picture takes another one.
    thread_local!(static IDLE: RefCell<Vec<Painter>> = const { RefCell::new(vec![]) });
    let surface = Surface::new(width, height)?;
    let whole = RECT { left: 0, top: 0, right: surface.width, bottom: surface.height };
    let painter = match IDLE.with(|i| i.borrow_mut().pop()) {
        Some(painter) => painter,
        None => Painter::new()?,
    };
    painter.paint(&surface, whole, scale, draw)?;
    IDLE.with(|i| i.borrow_mut().push(painter));
    Ok(surface)
}

/// Spreads premultiplied BGRA by about this many pixels: three plain averages in a row come close to a Gaussian, at a cost that does
/// not grow with the spread.
fn blur(pixels: &mut [u8], width: usize, height: usize, sigma: f64) {
    let reach = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0 - 0.5).round() as usize;
    if reach == 0 {
        return;
    }
    let mut other = vec![0; pixels.len()];
    for _ in 0..3 {
        average(pixels, &mut other, width, height, 4, width * 4, reach);
        average(&other, pixels, height, width, width * 4, 4, reach);
    }
}

/// Along each of `lines` rows of `length` pixels; `step` bytes lead to the next pixel and `line` to the next row.
fn average(from: &[u8], to: &mut [u8], length: usize, lines: usize, step: usize, line: usize, reach: usize) {
    let size = (reach * 2 + 1) as u32;
    for row in 0..lines {
        let start = row * line;
        for channel in 0..4 {
            let at = |i: usize| from[start + i * step + channel] as u32;
            let mut sum: u32 = (0..=reach.min(length - 1)).map(at).sum();
            for i in 0..length {
                to[start + i * step + channel] = ((sum + size / 2) / size) as u8;
                if i + reach + 1 < length {
                    sum += at(i + reach + 1);
                }
                if i >= reach {
                    sum -= at(i - reach);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(s: &Surface, x: usize, y: usize) -> [u8; 4] {
        let at = (y * s.width() as usize + x) * 4;
        s.pixels()[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn colours_are_read_from_hex_and_nonsense_is_refused() {
        assert_eq!(Color::hex("#1F6FEB"), Some(Color::rgb(0x1F, 0x6F, 0xEB)));
        assert_eq!(Color::hex("fa0"), Some(Color::rgb(0xFF, 0xAA, 0)));
        assert_eq!(Color::hex("#801F6FEB"), Some(Color::argb(0x80, 0x1F, 0x6F, 0xEB)));
        for bad in ["", "#12", "red", "#12345", "é1", "+12345"] {
            assert_eq!(Color::hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn what_is_drawn_is_there_and_the_rest_stays_clear() {
        let s = picture(40, 40, 2.0, |c| {
            c.fill_rect(rect(0.0, 0.0, 10.0, 10.0), Color::rgb(0xFF, 0x5C, 0));
            c.with_opacity(0.5, |c| c.fill_rect(rect(10.0, 0.0, 10.0, 10.0), Color::WHITE));
        })
        .unwrap();
        assert_eq!(pixel(&s, 5, 5), [0, 0x5C, 0xFF, 255]);
        let half = pixel(&s, 30, 5);
        assert!(half.iter().all(|v| (127..=128).contains(v)), "{half:?}");
        assert_eq!(pixel(&s, 5, 30), [0; 4]);
    }

    #[test]
    fn only_the_dirty_part_is_drawn_again() {
        let painter = Painter::new().unwrap();
        let s = Surface::new(20, 20).unwrap();
        let all = RECT { left: 0, top: 0, right: 20, bottom: 20 };
        painter.paint(&s, all, 1.0, |c| c.fill_rect(rect(0.0, 0.0, 20.0, 20.0), Color::WHITE)).unwrap();
        painter
            .paint(&s, RECT { left: 0, top: 0, right: 5, bottom: 5 }, 1.0, |c| c.fill_rect(rect(0.0, 0.0, 20.0, 20.0), Color::BLACK))
            .unwrap();
        assert_eq!((pixel(&s, 2, 2), pixel(&s, 10, 10)), ([0, 0, 0, 255], [255; 4]));
    }

    #[test]
    fn a_path_knows_its_length_and_what_it_holds() {
        let path = Path::lines(&[pt(0.0, 0.0), pt(10.0, 0.0), pt(10.0, 10.0)], false);
        assert!((path.length() - 20.0).abs() < 1e-3);
        let (p, t) = path.at_length(15.0);
        assert!(p.distance(pt(10.0, 5.0)) < 1e-3 && t.distance(pt(0.0, 1.0)) < 1e-3);
        let round = Path::ellipse(pt(5.0, 5.0), 5.0, 5.0);
        assert!(round.contains(pt(5.0, 5.0)) && !round.contains(pt(0.5, 0.5)));
        assert!(Path::build(|_| {}).bounds().is_empty());
        // Closed before anything was drawn, it goes on from where it was moved to.
        let after = Path::build(|b| {
            b.move_to(pt(10.0, 10.0));
            b.close();
            b.line_to(pt(15.0, 15.0));
        });
        assert!(after.at_length(0.0).0.distance(pt(10.0, 10.0)) < 1e-3);
    }
}
