//! Reading a path back as the lines it is made of.

use std::cell::RefCell;

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::core::{Result, implement};
use windows_numerics::Vector2;

use crate::geometry::*;
use crate::paint::Path;

impl Path {
    /// Every figure as the corners of straight lines that stay this close to its curves.
    pub fn corners(&self, tolerance: f64) -> Vec<Vec<Point>> {
        let reader: ID2D1SimplifiedGeometrySink = Reader.into();
        FOUND.with_borrow_mut(Vec::clear);
        // SAFETY: the reader lives through the call and is called on this thread only.
        let read = unsafe { self.raw().Simplify(D2D1_GEOMETRY_SIMPLIFICATION_OPTION_LINES, None, tolerance as f32, &reader) };
        let found = FOUND.take();
        if read.is_ok() { found } else { vec![] }
    }
}

// Not in the reader itself: COM objects must be fit for any thread.
thread_local!(static FOUND: RefCell<Vec<Vec<Point>>> = const { RefCell::new(vec![]) });

#[implement(ID2D1SimplifiedGeometrySink)]
struct Reader;

fn point(p: &Vector2) -> Point {
    pt(p.x as f64, p.y as f64)
}

impl ID2D1SimplifiedGeometrySink_Impl for Reader_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, start: &Vector2, _: D2D1_FIGURE_BEGIN) {
        FOUND.with_borrow_mut(|f| f.push(vec![point(start)]));
    }
    fn AddLines(&self, points: *const Vector2, count: u32) {
        // SAFETY: Direct2D hands over this many points for as long as the call lasts.
        let points = unsafe { std::slice::from_raw_parts(points, count as usize) };
        FOUND.with_borrow_mut(|f| {
            if let Some(figure) = f.last_mut() {
                figure.extend(points.iter().map(point));
            }
        });
    }
    /// Never called: only lines were asked for.
    fn AddBeziers(&self, _: *const D2D1_BEZIER_SEGMENT, _: u32) {}
    fn EndFigure(&self, _: D2D1_FIGURE_END) {}
    fn Close(&self) -> Result<()> {
        Ok(())
    }
}
