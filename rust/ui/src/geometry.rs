//! Sizes and places in units of 1/96 inch, as WPF counts them. Pixels only appear where a window meets the screen.

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

impl Point {
    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn distance(self, to: Self) -> f64 {
        (to - self).length()
    }
    pub fn lerp(self, to: Self, t: f64) -> Self {
        self + (to - self) * t
    }
}

impl Add for Point {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        pt(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Point {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        pt(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f64> for Point {
    type Output = Self;
    fn mul(self, k: f64) -> Self {
        pt(self.x * k, self.y * k)
    }
}
impl Neg for Point {
    type Output = Self;
    fn neg(self) -> Self {
        pt(-self.x, -self.y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

impl Size {
    pub const INFINITE: Self = Self::new(f64::INFINITY, f64::INFINITY);
    pub const fn new(w: f64, h: f64) -> Self {
        Self { w, h }
    }
    pub fn min(self, o: Self) -> Self {
        Self::new(self.w.min(o.w), self.h.min(o.h))
    }
    pub fn max(self, o: Self) -> Self {
        Self::new(self.w.max(o.w), self.h.max(o.h))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub const fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub const fn at(p: Point, s: Size) -> Self {
        rect(p.x, p.y, s.w, s.h)
    }
    /// The smallest one that holds both points.
    pub fn between(a: Point, b: Point) -> Self {
        rect(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
    }
    pub const fn right(self) -> f64 {
        self.x + self.w
    }
    pub const fn bottom(self) -> f64 {
        self.y + self.h
    }
    pub const fn origin(self) -> Point {
        pt(self.x, self.y)
    }
    pub const fn size(self) -> Size {
        Size::new(self.w, self.h)
    }
    pub const fn center(self) -> Point {
        pt(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn is_empty(self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }
    /// Larger by this much on every side, or smaller when negative.
    pub fn grow(self, by: f64) -> Self {
        rect(self.x - by, self.y - by, (self.w + by * 2.0).max(0.0), (self.h + by * 2.0).max(0.0))
    }
    pub fn shift(self, by: Point) -> Self {
        rect(self.x + by.x, self.y + by.y, self.w, self.h)
    }
    pub fn intersect(self, o: Self) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rect(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
    /// The smallest one around both. An empty one adds nothing.
    pub fn union(self, o: Self) -> Self {
        if self.is_empty() {
            return o;
        }
        if o.is_empty() {
            return self;
        }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        rect(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
}

/// Room around something.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

pub const fn edges(left: f64, top: f64, right: f64, bottom: f64) -> Edges {
    Edges { left, top, right, bottom }
}

impl Edges {
    pub const fn all(v: f64) -> Self {
        edges(v, v, v, v)
    }
    pub const fn width(self) -> f64 {
        self.left + self.right
    }
    pub const fn height(self) -> f64 {
        self.top + self.bottom
    }
}

/// Moves, turns, scales and flips. `a.then(b)` does a first, as WPF multiplies its matrices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub m11: f64,
    pub m12: f64,
    pub m21: f64,
    pub m22: f64,
    pub dx: f64,
    pub dy: f64,
}

impl Default for Matrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Matrix {
    pub const IDENTITY: Self = Self::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    pub const fn new(m11: f64, m12: f64, m21: f64, m22: f64, dx: f64, dy: f64) -> Self {
        Self { m11, m12, m21, m22, dx, dy }
    }
    pub const fn shift(x: f64, y: f64) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, x, y)
    }
    pub const fn scale(x: f64, y: f64) -> Self {
        Self::new(x, 0.0, 0.0, y, 0.0, 0.0)
    }
    pub fn scale_at(x: f64, y: f64, at: Point) -> Self {
        Self::shift(-at.x, -at.y).then(Self::scale(x, y)).then(Self::shift(at.x, at.y))
    }
    /// Clockwise, in degrees.
    pub fn turn(degrees: f64) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        Self::new(c, s, -s, c, 0.0, 0.0)
    }
    pub fn turn_at(degrees: f64, at: Point) -> Self {
        Self::shift(-at.x, -at.y).then(Self::turn(degrees)).then(Self::shift(at.x, at.y))
    }
    pub fn then(self, n: Self) -> Self {
        Self::new(
            self.m11 * n.m11 + self.m12 * n.m21,
            self.m11 * n.m12 + self.m12 * n.m22,
            self.m21 * n.m11 + self.m22 * n.m21,
            self.m21 * n.m12 + self.m22 * n.m22,
            self.dx * n.m11 + self.dy * n.m21 + n.dx,
            self.dx * n.m12 + self.dy * n.m22 + n.dy,
        )
    }
    pub fn apply(self, p: Point) -> Point {
        pt(p.x * self.m11 + p.y * self.m21 + self.dx, p.x * self.m12 + p.y * self.m22 + self.dy)
    }
    /// The upright rectangle around the moved one.
    pub fn bounds(self, r: Rect) -> Rect {
        let c = [pt(r.x, r.y), pt(r.right(), r.y), pt(r.x, r.bottom()), pt(r.right(), r.bottom())].map(|p| self.apply(p));
        let (mut a, mut b) = (c[0], c[0]);
        for p in &c[1..] {
            a = pt(a.x.min(p.x), a.y.min(p.y));
            b = pt(b.x.max(p.x), b.y.max(p.y));
        }
        Rect::between(a, b)
    }
    /// None when it flattens everything onto a line or a point.
    pub fn inverse(self) -> Option<Self> {
        let d = self.m11 * self.m22 - self.m12 * self.m21;
        if d.abs() < 1e-12 {
            return None;
        }
        Some(Self::new(
            self.m22 / d,
            -self.m12 / d,
            -self.m21 / d,
            self.m11 / d,
            (self.m21 * self.dy - self.m22 * self.dx) / d,
            (self.m12 * self.dx - self.m11 * self.dy) / d,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matrix_undone_brings_every_point_back() {
        let m = Matrix::scale_at(1.4, 0.7, pt(10.0, 3.0)).then(Matrix::turn_at(33.0, pt(-4.0, 9.0))).then(Matrix::shift(5.0, 6.0));
        let p = m.inverse().unwrap().apply(m.apply(pt(12.0, -7.0)));
        assert!(p.distance(pt(12.0, -7.0)) < 1e-9);
        assert_eq!(Matrix::scale(0.0, 1.0).inverse(), None);
    }

    #[test]
    fn a_quarter_turn_is_clockwise_on_the_screen() {
        assert!(Matrix::turn(90.0).apply(pt(1.0, 0.0)).distance(pt(0.0, 1.0)) < 1e-12);
        let b = Matrix::turn_at(90.0, pt(5.0, 5.0)).bounds(rect(0.0, 0.0, 10.0, 4.0));
        assert!((b.x - 6.0).abs() < 1e-9 && (b.w - 4.0).abs() < 1e-9 && (b.h - 10.0).abs() < 1e-9);
    }
}
