//! What is on the board. Everything here is in image pixels of the frozen screenshot. A lifted piece also remembers where it came from,
//! its home.

use std::rc::Rc;

use fuse_contracts::{PixelPoint, PixelRect};
use fuse_ui::Image;

/// Paint over the place a piece was lifted from. The area is at home, so it travels with its layer.
#[derive(Clone)]
pub struct Patch {
    pub piece: i32,
    pub area: PixelRect,
    pub fill: Image,
}

#[derive(Clone)]
pub struct Piece {
    pub id: i32,
    /// What Windows calls it. None for a piece the user cut out.
    pub name: Option<String>,
    pub home: PixelRect,
    /// The piece it was lifted from, or None for the screenshot itself.
    pub layer: Option<i32>,
    pub picture: Image,
    pub patches: Rc<[Patch]>,
    pub at: PixelPoint,
}

impl Piece {
    pub fn bounds(&self) -> PixelRect {
        PixelRect { x: self.at.x, y: self.at.y, ..self.home }
    }
    pub fn dx(&self) -> i32 {
        self.at.x - self.home.x
    }
    pub fn dy(&self) -> i32 {
        self.at.y - self.home.y
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: i32,
    pub at: PixelPoint,
    pub text: String,
}

#[derive(Clone)]
pub enum Item {
    Piece(Rc<Piece>),
    Pen { id: i32, points: Rc<[PixelPoint]> },
    Arrow { id: i32, from: PixelPoint, to: PixelPoint },
    Note(Note),
}

impl Item {
    pub fn id(&self) -> i32 {
        match self {
            Self::Piece(p) => p.id,
            Self::Pen { id, .. } | Self::Arrow { id, .. } => *id,
            Self::Note(n) => n.id,
        }
    }
    pub fn piece(&self) -> Option<&Rc<Piece>> {
        if let Self::Piece(p) = self { Some(p) } else { None }
    }
    /// The very same: nothing about it has to be drawn again.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Piece(a), Self::Piece(b)) => Rc::ptr_eq(a, b),
            (Self::Pen { id: a, points: p }, Self::Pen { id: b, points: q }) => a == b && Rc::ptr_eq(p, q),
            (Self::Arrow { id: a, from: f, to: t }, Self::Arrow { id: b, from: g, to: u }) => (a, f, t) == (b, g, u),
            (Self::Note(a), Self::Note(b)) => a == b,
            _ => false,
        }
    }
}

/// One moment of the board. Never changed, so undo is just going back to an earlier one.
#[derive(Clone)]
pub struct State {
    pub patches: Rc<[Patch]>,
    /// Back to front.
    pub items: Rc<[Item]>,
    /// Pieces taken away; what was still on them went too.
    pub deleted: Rc<[Rc<Piece>]>,
}

impl State {
    pub fn empty() -> Self {
        Self { patches: Rc::new([]), items: Rc::new([]), deleted: Rc::new([]) }
    }
    pub fn is_empty(&self) -> bool {
        self.patches.is_empty() && self.items.is_empty() && self.deleted.is_empty()
    }
    /// The very same moment, not one that only looks like it.
    pub fn is_same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.patches, &other.patches) && Rc::ptr_eq(&self.items, &other.items) && Rc::ptr_eq(&self.deleted, &other.deleted)
    }

    pub fn find(&self, id: i32) -> Option<&Item> {
        self.items.iter().find(|i| i.id() == id)
    }
    pub fn pieces(&self) -> impl DoubleEndedIterator<Item = &Rc<Piece>> {
        self.items.iter().filter_map(Item::piece)
    }

    /// In the place of the one with its id, or else on top.
    pub fn with(&self, item: Item) -> Self {
        let mut items = self.items.to_vec();
        match items.iter_mut().find(|i| i.id() == item.id()) {
            Some(old) => *old = item,
            None => items.push(item),
        }
        Self { items: items.into(), ..self.clone() }
    }
    /// A lifted piece keeps its depth: right on top of its layer, under whatever was already lifted over it.
    pub fn lift(&self, piece: Piece) -> Self {
        let mut items = self.items.to_vec();
        let at = piece.layer.and_then(|layer| items.iter().position(|i| i.id() == layer)).map_or(0, |i| i + 1);
        items.insert(at, Item::Piece(piece.into()));
        Self { items: items.into(), ..self.clone() }
    }
    pub fn without(&self, id: i32) -> Self {
        let Some(item) = self.find(id) else { return self.clone() };
        let deleted = match item {
            Item::Piece(piece) => self.deleted.iter().chain([piece]).cloned().collect(),
            _ => self.deleted.clone(),
        };
        Self { items: self.items.iter().filter(|i| i.id() != id).cloned().collect(), deleted, ..self.clone() }
    }

    pub fn moved(&self, id: i32, dx: i32, dy: i32) -> Self {
        let Some(item) = self.find(id).filter(|_| (dx, dy) != (0, 0)) else { return self.clone() };
        let off = |p: PixelPoint| PixelPoint::new(p.x + dx, p.y + dy);
        self.with(match item {
            Item::Piece(p) => Item::Piece(Piece { at: off(p.at), ..(**p).clone() }.into()),
            Item::Pen { id, points } => Item::Pen { id: *id, points: points.iter().copied().map(off).collect() },
            Item::Arrow { id, from, to } => Item::Arrow { id: *id, from: off(*from), to: off(*to) },
            Item::Note(n) => Item::Note(Note { at: off(n.at), ..n.clone() }),
        })
    }

    /// Other paint on the layer a piece was lifted from. None when the hole is not there any more.
    pub fn repaint(&self, piece: i32, fill: &Image) -> Option<Self> {
        let change = |patches: &[Patch]| -> Option<Rc<[Patch]>> {
            let one = |p: &Patch| if p.piece == piece { Patch { fill: fill.clone(), ..p.clone() } } else { p.clone() };
            patches.iter().any(|p| p.piece == piece).then(|| patches.iter().map(one).collect())
        };
        if let Some(patches) = change(&self.patches) {
            return Some(Self { patches, ..self.clone() });
        }
        self.pieces().find_map(|layer| {
            let patches = change(&layer.patches)?;
            Some(self.with(Item::Piece(Piece { patches, ..(**layer).clone() }.into())))
        })
    }
}
