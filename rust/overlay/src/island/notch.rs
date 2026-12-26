//! The island's black shape, grown out of the top edge of the screen: a flat top flush with the edge, its two top corners flaring
//! outwards in a small concave curve so it comes out of the bezel, and rounded bottom corners that round more as it grows. Its rim of
//! light runs down the sides and along the bottom, and fades out towards the edge.
//!
//! The four screen edges are handled as one: every shape is worked out as if it hung from the top edge, its width running along the edge
//! and its height away from it, and turned to the edge it is on.

use std::cell::Cell;

use fuse_contracts::ScreenEdge;
use fuse_ui::*;

use crate::drawing::ink;

pub fn is_side(edge: ScreenEdge) -> bool {
    matches!(edge, ScreenEdge::Left | ScreenEdge::Right)
}

/// A size as it is on the screen, given along and away from the edge, or the other way round.
pub fn turn(edge: ScreenEdge, size: Size) -> Size {
    if is_side(edge) { Size::new(size.h, size.w) } else { size }
}

/// From a shape hung from the top edge to the same shape on this edge. The size is as on the screen.
pub fn from_top(edge: ScreenEdge, size: Size) -> Matrix {
    match edge {
        ScreenEdge::Top => Matrix::IDENTITY,
        ScreenEdge::Bottom => Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, size.h),
        ScreenEdge::Left => Matrix::new(0.0, 1.0, 1.0, 0.0, 0.0, 0.0),
        ScreenEdge::Right => Matrix::new(0.0, 1.0, -1.0, 0.0, size.w, 0.0),
    }
}

/// How far each shoulder flares out past the shape's sides, in units.
pub const SHOULDER: f64 = 8.0;
/// The bottom corners' rounding: compact, and on a tall card.
pub const COMPACT_RADIUS: f64 = 12.0;
pub const CARD_RADIUS: f64 = 24.0;
/// How far down the rim takes to fade in from the edge.
const RIM_FADE: f64 = 16.0;

/// The bottom corners' rounding for a shape this size: it grows with the height, from compact to a card's.
pub fn radius(w: f64, h: f64) -> f64 {
    (COMPACT_RADIUS + (h - 34.0) * 0.4).clamp(COMPACT_RADIUS, CARD_RADIUS).min(w / 2.0).min(h - shoulder(h)).max(0.0)
}

/// A shoulder no taller than a third of a shape that is still dropping out of the edge.
pub fn shoulder(h: f64) -> f64 {
    SHOULDER.min(h / 3.0)
}

/// The outline on any edge, from the edge at `-shoulder` round to `width + shoulder`, in the shape's own units: (0, 0) is where the edge
/// meets its first side. The size is as on the screen.
pub fn outline(size: Size, edge: ScreenEdge) -> Path {
    if size.w <= 0.0 || size.h <= 0.0 {
        return Path::lines(&[], false);
    }
    drawn(size, edge, true)
}

/// The rim: the shape's sides and bottom, without its top along the edge.
pub fn rim(size: Size, edge: ScreenEdge) -> Path {
    drawn(size, edge, false)
}

fn drawn(size: Size, edge: ScreenEdge, is_closed: bool) -> Path {
    let Size { w, h } = turn(edge, size);
    let (s, r) = (shoulder(h), radius(w, h));
    let path = Path::build(|b| {
        b.move_to(pt(-s, 0.0));
        // The concave shoulder: a quarter circle centred out beside the shape, so the side meets the edge in a fillet.
        b.arc_to(pt(0.0, s), s, s, 0.0, false, true);
        b.line_to(pt(0.0, h - r));
        b.arc_to(pt(r, h), r, r, 0.0, false, false);
        b.line_to(pt(w - r, h));
        b.arc_to(pt(w, h - r), r, r, 0.0, false, false);
        b.line_to(pt(w, s));
        b.arc_to(pt(w + s, 0.0), s, s, 0.0, false, true);
        if is_closed {
            b.close();
        }
    });
    if edge == ScreenEdge::Top { path } else { path.transformed(from_top(edge, size)) }
}

pub struct Notch {
    /// The edge of the screen it grows out of.
    edge: Cell<ScreenEdge>,
}

pub fn notch(child: El) -> El {
    El::new(Notch { edge: Cell::default() }).with([child])
}

impl Notch {
    pub fn edge(&self) -> ScreenEdge {
        self.edge.get()
    }
    pub fn set_edge(&self, el: &El, edge: ScreenEdge) {
        if self.edge.replace(edge) != edge {
            el.invalidate_paint();
        }
    }
}

impl Widget for Notch {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let size = el.size();
        if size.w < 1.0 || size.h < 1.0 {
            return;
        }
        // Drawn as if on the top edge and turned, so the rim fades towards whichever edge it is on.
        canvas.with_transform(from_top(self.edge.get(), size), |canvas| {
            let turned = turn(self.edge.get(), size);
            canvas.fill(&outline(turned, ScreenEdge::Top), ink::IRON);
            let light = Brush::Linear { from: pt(0.0, 0.0), to: pt(0.0, RIM_FADE), stops: vec![(0.0, ink::RIM.alpha(0)), (1.0, ink::RIM)] };
            canvas.stroke(&rim(Size::new(turned.w - 0.5, turned.h - 0.5), ScreenEdge::Top), &pen(light, 1.0).flat());
        });
    }
    fn hits(&self, el: &El, at: Point) -> bool {
        outline(el.size(), self.edge.get()).contains(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shape_flares_into_whichever_edge_it_hangs_from() {
        for edge in [ScreenEdge::Top, ScreenEdge::Bottom, ScreenEdge::Left, ScreenEdge::Right] {
            let size = turn(edge, Size::new(200.0, 40.0));
            let path = outline(size, edge);
            let (m, b) = (from_top(edge, size), path.bounds());
            assert!((b.w - size.w).max(b.h - size.h) > 15.9, "{edge:?}: {b:?}");
            // In the shoulder, in the middle, and outside the rounded far corner.
            assert!(path.contains(m.apply(pt(-1.0, 0.2))) && path.contains(m.apply(pt(100.0, 20.0))), "{edge:?}");
            assert!(!path.contains(m.apply(pt(-1.0, 5.0))) && !path.contains(m.apply(pt(1.0, 39.0))), "{edge:?}");
        }
        assert!(outline(Size::default(), ScreenEdge::Top).bounds().is_empty());
        assert_eq!((radius(300.0, 34.0), radius(300.0, 400.0)), (COMPACT_RADIUS, CARD_RADIUS));
    }
}
