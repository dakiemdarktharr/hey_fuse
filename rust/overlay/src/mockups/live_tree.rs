//! What lies in what on the page as it was, and so what goes along when something is changed.

use std::collections::HashMap;

use fuse_contracts::{Mockup, MockupArrangement, MockupElement, PixelPoint, PixelRect};

use crate::drawing::pixels::area;

/// The elements of a page by their ids.
pub type ById<'a> = HashMap<&'a str, &'a MockupElement>;

pub fn by_id(page: &Mockup) -> ById<'_> {
    page.elements.iter().map(|e| (&*e.id, e)).collect()
}

/// `inner` lies in `outer`, give or take a pixel.
pub fn holds(outer: PixelRect, inner: PixelRect) -> bool {
    area(outer) > area(inner)
        && inner.x >= outer.x - 1
        && inner.y >= outer.y - 1
        && inner.right() <= outer.right() + 1
        && inner.bottom() <= outer.bottom() + 1
}

/// The smallest of these, the first of them when several are as small.
pub fn smallest<'a>(elements: impl Iterator<Item = &'a MockupElement>) -> Option<&'a MockupElement> {
    elements.min_by(|a, b| area(a.bounds).total_cmp(&area(b.bounds)))
}

pub struct LiveTree {
    was: Vec<MockupElement>,
    places: HashMap<String, usize>,
    parents: Vec<Option<usize>>,
}

impl LiveTree {
    pub fn new(original: &Mockup) -> Self {
        let was = original.elements.clone();
        let places: HashMap<_, _> = was.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
        let parent = |e: &MockupElement| smallest(was.iter().filter(|p| p.id != e.id && holds(p.bounds, e.bounds))).map(|p| places[&p.id]);
        let parents = was.iter().map(parent).collect();
        Self { was, places, parents }
    }

    /// Every element of the page as it was.
    pub fn was(&self) -> &[MockupElement] {
        &self.was
    }
    pub fn before(&self, id: &str) -> Option<&MockupElement> {
        self.places.get(id).map(|i| &self.was[*i])
    }
    /// The smallest thing the element lay in.
    pub fn parent(&self, id: &str) -> Option<&MockupElement> {
        self.around(id).next()
    }
    /// Everything the element lay in, nearest first.
    pub fn around(&self, id: &str) -> impl Iterator<Item = &MockupElement> {
        let up = |i: &usize| self.parents[*i];
        std::iter::successors(self.places.get(id).and_then(up), move |i| up(i)).map(|i| &self.was[i])
    }

    /// How far what it lies in has moved, which takes it along.
    pub fn along(&self, id: &str, all: &ById) -> (i32, i32) {
        let went = |parent: &MockupElement| {
            let (was, now) = (parent.bounds, all.get(&*parent.id)?.bounds);
            let (right, down) = moved(was, now);
            // Pulled by its left or top edge it only grew: nothing on it went anywhere.
            Some((if now.right() == was.right() { 0 } else { right }, if now.bottom() == was.bottom() { 0 } else { down }))
        };
        self.parent(id).and_then(went).unwrap_or_default()
    }

    /// Something that lay right on it went the same way, or away with it.
    pub fn took_along(&self, id: &str, all: &ById) -> bool {
        let Some(place) = self.places.get(id).copied() else { return false };
        let way = |was: &MockupElement| all.get(&*was.id).map(|now| moved(was.bounds, now.bounds));
        let went = way(&self.was[place]);
        self.was.iter().zip(&self.parents).any(|(child, parent)| *parent == Some(place) && way(child) == went)
    }

    /// The user moved it itself: it neither went along with what it lies in nor stands where a row or column put it.
    pub fn is_moved(&self, now: &MockupElement, all: &ById, arranged: &[MockupArrangement]) -> bool {
        // What it lies in was pulled to another size, which moves nothing on it.
        let size = |e: &MockupElement| (e.bounds.width, e.bounds.height);
        let is_pulled = |panel: &MockupElement| all.get(&*panel.id).is_some_and(|now| size(now) != size(panel));
        let is_put = arranged.iter().any(|a| a.ids.contains(&now.id));
        if !is_put && self.is_at_its_place(now) && self.parent(&now.id).is_some_and(is_pulled) {
            return false;
        }
        self.home(&now.id, all, arranged).is_some_and(|home| home != PixelPoint::new(now.bounds.x, now.bounds.y))
    }

    /// Where it would be had the user not moved it itself: where a row or column put it, and along with what it lies in.
    pub fn home(&self, id: &str, all: &ById, arranged: &[MockupArrangement]) -> Option<PixelPoint> {
        let was = self.before(id)?.bounds;
        let put = |a: &MockupArrangement| a.put.get(a.ids.iter().position(|other| other == id)?).copied();
        let home = arranged.iter().rev().find_map(put).unwrap_or(PixelPoint::new(was.x, was.y));
        let along = self.along(id, all);
        Some(PixelPoint::new(home.x + along.0, home.y + along.1))
    }

    /// It lies where it did on the page. The user put it back there when what it lies in moved, or its row or column.
    pub fn is_at_its_place(&self, now: &MockupElement) -> bool {
        self.before(&now.id).is_some_and(|was| moved(was.bounds, now.bounds) == (0, 0))
    }

    /// It looks and lies as it did, seen from what it lies in: nothing to say or to draw about it on its own.
    pub fn is_carried(&self, now: &MockupElement, all: &ById) -> bool {
        let Some(was) = self.before(&now.id) else { return false };
        let (a, b) = (was.bounds, now.bounds);
        let looks_the_same = now.text == was.text && now.fill_hex == was.fill_hex && now.text_hex == was.text_hex;
        if now.angle != 0.0 || !looks_the_same || (a.width, a.height) != (b.width, b.height) {
            return false;
        }
        match self.parent(&now.id) {
            None => a == b,
            Some(before) => all.get(&*before.id).is_some_and(|parent| moved(before.bounds, parent.bounds) == moved(a, b)),
        }
    }
}

/// How far something went, right and down.
pub fn moved(from: PixelRect, to: PixelRect) -> (i32, i32) {
    (to.x - from.x, to.y - from.y)
}
