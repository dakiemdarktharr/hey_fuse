//! Draws a live page: the page's own picture, with what was changed lifted off it and the place behind it filled with the colour
//! around it. What lies in something that moved is part of that thing's picture.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use fuse_contracts::{Mockup, MockupElement, MockupKind};
use fuse_ui::*;

use super::art::{self, Stand};
use super::live_tree::{ById, LiveTree, by_id, holds};
use crate::drawing::pixels::{Look, Pixels, area, distance};

/// A few looks are enough to drag with; a long session must not keep them all.
const MOST_PARTS: usize = 200;

pub struct LiveSheet {
    source: Image,
    page: Pixels,
    tree: LiveTree,
    looks: RefCell<HashMap<String, Look>>,
    parts: RefCell<HashMap<String, Image>>,
    ground: RefCell<Option<(String, Image)>>,
}

/// Larger holes are filled first, since smaller ones may lie in them.
fn by_size<'a>(holes: impl IntoIterator<Item = &'a MockupElement>) -> Vec<&'a MockupElement> {
    let mut holes: Vec<_> = holes.into_iter().collect();
    holes.sort_by(|a, b| area(b.bounds).total_cmp(&area(a.bounds)));
    holes
}

fn key_of(holes: &[&MockupElement]) -> String {
    holes.iter().map(|h| &*h.id).collect::<Vec<_>>().join(" ")
}

impl LiveSheet {
    pub fn new(source: &Image, original: &Mockup) -> Self {
        Self {
            source: source.clone(),
            page: Pixels::of(source),
            tree: LiveTree::new(original),
            looks: RefCell::default(),
            parts: RefCell::default(),
            ground: RefCell::default(),
        }
    }

    fn look(&self, was: &MockupElement) -> Look {
        *self.looks.borrow_mut().entry(was.id.clone()).or_insert_with(|| self.page.look(was.bounds))
    }

    /// The new ground of a part: its own, or that of the panel it lies on when the two had the same.
    fn new_ground(&self, now: &MockupElement, was: &MockupElement, all: &ById) -> Option<Color> {
        if now.fill_hex != was.fill_hex {
            return art::parse(now.fill_hex.as_deref());
        }
        if now.kind == MockupKind::Image {
            return None;
        }
        for before in self.tree.around(&now.id) {
            let panel = all.get(&*before.id)?;
            if distance(self.look(before).ground, self.look(was).ground) > 6 {
                return None;
            }
            if panel.fill_hex != before.fill_hex {
                return art::parse(panel.fill_hex.as_deref());
            }
        }
        None
    }

    /// It has to be drawn on its own, because it does not simply go along with what it lies in.
    fn is_lifted(&self, now: &MockupElement, all: &ById) -> bool {
        if !self.tree.is_carried(now, all) {
            return true;
        }
        let Some(was) = self.tree.parent(&now.id) else { return false };
        let Some(panel) = all.get(&*was.id) else { return true };
        // A stretched panel does not stretch its words, and new paint goes around them.
        (panel.bounds.width, panel.bounds.height) != (was.bounds.width, was.bounds.height) || self.new_ground(panel, was, all).is_some()
    }

    /// `hidden`: drawn without its words, because they are being retyped over it.
    pub fn draw(&self, canvas: &mut Canvas, page: &Mockup, in_order: &[&MockupElement], hidden: Option<&str>) {
        let all = by_id(page);
        let is_gone = |was: &&MockupElement| all.get(&*was.id).is_none_or(|now| self.is_lifted(now, &all));
        let gone: Vec<_> = self.tree.was().iter().filter(is_gone).collect();
        let gone_ids: HashSet<_> = gone.iter().map(|e| &*e.id).collect();
        let lies_in_gone = |id: &str| self.tree.around(id).any(|a| gone_ids.contains(&*a.id));
        // Inside something lifted there is nothing left to fill.
        let holes: Vec<_> = gone.iter().copied().filter(|w| !lies_in_gone(&w.id)).collect();
        let whole = rect(0.0, 0.0, page.source.width as f64, page.source.height as f64);
        canvas.image(&self.ground(&holes), whole, None, 1.0);
        for e in in_order {
            let Some(was) = self.tree.before(&e.id) else { continue };
            // Something half under what was lifted lost a piece to the filling, and gets it back.
            let lost_a_piece = |h: &&MockupElement| {
                h.bounds.intersect(was.bounds).is_some() && !holds(was.bounds, h.bounds) && !holds(h.bounds, was.bounds)
            };
            if gone_ids.contains(&*e.id) || holes.iter().any(lost_a_piece) && !lies_in_gone(&e.id) {
                self.draw_part(canvas, e, was, &all, &self.left_out(e, was, &gone_ids), hidden == Some(&e.id));
            }
        }
    }

    /// What is on its place of the page but is not drawn as a part of it.
    fn left_out(&self, e: &MockupElement, was: &MockupElement, gone: &HashSet<&str>) -> Vec<&MockupElement> {
        let is_gone = |p: &MockupElement| gone.contains(&*p.id);
        let is_on = |g: &MockupElement| self.tree.around(&g.id).any(|a| a.id == e.id);
        let is_across = |p: &MockupElement| p.bounds.intersect(was.bounds).is_some() && !holds(p.bounds, was.bounds);
        // What lay over its edge, as a badge does, is not part of it. When it goes away that is drawn again on its own, and so is left out.
        let is_away = is_gone(e) && (e.bounds != was.bounds || e.angle != 0.0) && !self.tree.around(&e.id).any(is_gone);
        let hangs_over = |g: &MockupElement| {
            (is_away || is_gone(g))
                && area(g.bounds) < area(was.bounds)
                && g.bounds.intersect(was.bounds).is_some()
                && !is_on(g)
                && !holds(was.bounds, g.bounds)
                && !self.tree.around(&g.id).any(|p| is_gone(p) || is_across(p))
        };
        self.tree.was().iter().filter(|g| is_gone(g) && is_on(g) || hangs_over(g)).collect()
    }

    fn ground(&self, holes: &[&MockupElement]) -> Image {
        if holes.is_empty() {
            return self.source.clone();
        }
        let key = key_of(holes);
        if let Some((_, picture)) = self.ground.borrow().as_ref().filter(|g| g.0 == key) {
            return picture.clone();
        }
        let mut page = self.page.clone();
        by_size(holes.iter().copied()).iter().for_each(|h| page.fill(h.bounds));
        let picture = page.to_image();
        *self.ground.borrow_mut() = Some((key, picture.clone()));
        picture
    }

    fn draw_part(
        &self,
        canvas: &mut Canvas,
        e: &MockupElement,
        was: &MockupElement,
        all: &ById,
        left_out: &[&MockupElement],
        is_wordless: bool,
    ) {
        let r = art::to_rect(e.bounds);
        let is_retyped = is_wordless || e.text != was.text && e.kind != MockupKind::Image;
        let ground = self.new_ground(e, was, all);
        // What lies on something turned is turned with it, also when it has to be drawn on its own.
        let around = self.tree.around(&e.id).filter_map(|p| all.get(&*p.id).copied());
        let turned = std::iter::once(e).chain(around.filter(|p| holds(p.bounds, e.bounds))).find(|p| p.angle != 0.0);
        canvas.with_transform(turned.map_or(Matrix::IDENTITY, art::turn), |canvas| {
            canvas.image(&self.part(e, was, left_out, ground, is_retyped), r, None, 1.0);
            if let Some(text) = e.text.as_deref().filter(|t| is_retyped && !is_wordless && !t.is_empty()) {
                let ink = art::parse(e.text_hex.as_deref()).unwrap_or_else(|| art::readable(ground.or(Some(self.look(was).ground))));
                let stand = match e.kind {
                    MockupKind::Button => Stand::Button,
                    MockupKind::Input => Stand::Middle,
                    _ => Stand::Top,
                };
                art::write(canvas, e, r, text, stand, e.font_size, ink);
            }
        });
    }

    fn part(&self, e: &MockupElement, was: &MockupElement, holes: &[&MockupElement], ground: Option<Color>, is_wordless: bool) -> Image {
        let key = format!("{} {ground:?} {:?} {is_wordless} {}", e.id, e.text_hex, key_of(holes));
        if let Some(kept) = self.parts.borrow().get(&key) {
            return kept.clone();
        }
        let mut part = self.page.cut(was.bounds);
        for hole in by_size(holes.iter().copied()) {
            part.fill(fuse_contracts::PixelRect { x: hole.bounds.x - was.bounds.x, y: hole.bounds.y - was.bounds.y, ..hole.bounds });
        }
        let look = self.look(was);
        let look = Look { ink: look.ink.filter(|_| e.kind != MockupKind::Box), ..look };
        let ink = if e.text_hex == was.text_hex { look.ink } else { art::parse(e.text_hex.as_deref()) };
        let new_ground = ground.unwrap_or(look.ground);
        if is_wordless && look.ink.is_some() {
            part.tint(look, new_ground, Some(new_ground));
        } else if ground.is_some() || ink != look.ink {
            part.tint(look, new_ground, ink);
        }
        let image = part.to_image();
        let mut parts = self.parts.borrow_mut();
        if parts.len() > MOST_PARTS {
            parts.clear();
        }
        parts.insert(key, image.clone());
        image
    }
}
