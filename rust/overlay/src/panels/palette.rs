//! What a review offers besides flaws: layouts drawn small, and colours as wet paint.

use std::cell::Cell;
use std::rc::Rc;

use fuse_contracts::{LayoutIdea, Palette};
use fuse_ui::*;

use super::controls::{Look, PaperButton, bold, set_slip, spec, tip, tip_card};
use super::words;
use crate::drawing::art::Group;
use crate::drawing::hand::{self, PaperShape, SlipKind};
use crate::drawing::{ink, smudge, svg};

/// A layout drawn small from the model's SVG. A drawing that cannot be read says so and can still be chosen by name.
struct Preview {
    idea: LayoutIdea,
    preview: Option<(Group, Rect)>,
    is_chosen: Cell<bool>,
}

#[derive(Clone, PartialEq)]
pub struct LayoutCard {
    pub el: El,
}

impl LayoutCard {
    pub fn new(idea: &LayoutIdea, number: usize, chosen: impl Fn(&LayoutCard) + 'static) -> Self {
        let preview = svg::parse(&idea.preview_svg, None).ok();
        let is_readable = preview.is_some();
        let el = El::new(Preview { idea: idea.clone(), preview, is_chosen: Cell::default() }).role(Role::Button);
        if !is_readable {
            el.set_help(words::get("PreviewFailed"));
        }
        // Only crooked: moved or grown, the frame around the chosen one would leave the list.
        set_slip(&el, SlipKind::Tilt);
        let me = el.weak();
        let el = el.name(&idea.title).id(&format!("Layout{number}")).on_click(move || {
            if let Some(el) = me.get() {
                chosen(&Self { el });
            }
        });
        Self { el }
    }
    pub fn of(el: &El) -> Option<Self> {
        el.widget::<Preview>().map(|_| Self { el: el.clone() })
    }
    fn own(&self) -> &Preview {
        self.el.widget().expect("only made with one")
    }
    pub fn idea(&self) -> &LayoutIdea {
        &self.own().idea
    }
    #[cfg(test)]
    pub fn has_preview(&self) -> bool {
        self.own().preview.is_some()
    }
    #[cfg(test)]
    pub fn is_chosen(&self) -> bool {
        self.own().is_chosen.get()
    }
    pub fn set_chosen(&self, is_chosen: bool) {
        self.own().is_chosen.set(is_chosen);
        self.el.set_status(if is_chosen { words::get("BoardSelect") } else { "" });
        self.el.invalidate_paint();
    }
}

fn caption(text: &str, size: f64, width: f64, lines: u32) -> TextLayout {
    TextLayout::new(&TextSpec {
        max_width: width.max(20.0),
        max_lines: Some(lines as _),
        align: Align::Center,
        ..spec(text, bold(size), true)
    })
}

fn picture_height(width: f64) -> f64 {
    (width * 0.72).min(90.0)
}

impl Widget for Preview {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, room: Size) -> Size {
        let w = if room.w.is_finite() { room.w } else { 80.0 };
        // Always room for two lines, so a card with a longer name that arrives later moves nothing below it.
        Size::new(w, picture_height(w) + 8.0 + caption("1\n2", 11.5, w, 2).size().h)
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let w = el.size().w;
        let h = picture_height(w);
        canvas.fill_rect(rect(0.0, 0.0, w, h), if el.is_hovered() { ink::SOFT } else { ink::mix(ink::PAPER, ink::IRON, 0.88) });
        if let Some((group, view)) = &self.preview {
            let scale = ((w - 6.0) / view.w).min((h - 6.0) / view.h);
            let at = pt((w - view.w * scale) / 2.0, (h - view.h * scale) / 2.0);
            let place = Matrix::shift(-view.x, -view.y).then(Matrix::scale(scale, scale)).then(Matrix::shift(at.x, at.y));
            canvas.with_transform(place, |canvas| {
                canvas.fill_rect(*view, Color::WHITE);
                canvas.with_clip(*view, |canvas| group.draw(canvas));
            });
        } else {
            let failed = caption(words::get("PreviewFailed"), 10.0, w - 8.0, 4);
            canvas.text(pt(4.0, (h - failed.size().h) / 2.0), &failed, ink::IRON);
        }
        let is_chosen = self.is_chosen.get();
        if is_chosen || el.is_focused() {
            let ring = hand::cut(PaperShape::Round, w + 10.0, h + 10.0, "chosen").transformed(Matrix::shift(-5.0, -5.0));
            canvas.stroke(&ring, &pen(if is_chosen { ink::PAPER } else { ink::ORANGE }, 2.5));
        }
        // Under its picture, on the island's black.
        canvas.text(pt(0.0, h + 8.0), &caption(&self.idea.title, 11.5, w, 2), ink::PAPER);
    }
}

/// Dabs of wet paint that run into each other, with a code under each to copy.
struct Paint {
    colors: Vec<Color>,
}

const MOST_PER_ROW: usize = 5;

/// `copy` copies the code and gives what its swatch says for a moment.
pub fn paint_strip(palette: &Palette, copy: &Rc<dyn Fn(&str) -> String>) -> El {
    // The brain lets only readable codes through.
    let colors: Vec<_> = palette.colors.iter().filter_map(|c| Some((Color::hex(&c.hex)?, c.hex.to_uppercase(), c.role.trim()))).collect();
    let swatch = |(i, (color, hex, role)): (usize, &(Color, String, &str))| {
        let (color, code, copy) = (*color, hex.clone(), copy.clone());
        let button = PaperButton::with_self(Look::Swatch, hex, move |button| button.say(&copy(&code))).id(&format!("Color{}", i + 1));
        button.el.set_name(&words::fill("CopyColor", &[hex]));
        let on = |name, text| words::fill(name, &[&ink::contrast(color, text)]);
        let about = [(*role).to_owned(), on("ContrastWhite", Color::WHITE), on("ContrastBlack", Color::BLACK)];
        button.el.set_help(&about.iter().filter(|t| !t.is_empty()).map(String::as_str).collect::<Vec<_>>().join(". "));
        let role = (*role).to_owned();
        button.el.across(Place::Stretch).tip(move || swatch_tip(&role, color))
    };
    let buttons = uniform(colors.len().clamp(1, MOST_PER_ROW), colors.iter().enumerate().map(swatch).collect::<Vec<_>>());
    let strip = El::new(Paint { colors: colors.iter().map(|c| c.0).collect() }).with([buttons]).role(Role::Group).name(&palette.name);
    set_slip(&strip, SlipKind::Wide);
    let why = palette.why.clone();
    if why.trim().is_empty() { strip } else { strip.tip(move || tip(&why)) }
}

/// What the colour is for, and white and black text on it with their contrast. Too little for body text is struck through.
fn swatch_tip(role: &str, color: Color) -> El {
    let sample = |on: Color| {
        let ratio = ink::contrast(color, on);
        let said = format!("Aa {ratio:.1}:1");
        let end = said.len() as u32;
        let big = Run { range: 0..3, weight: Some(700), size: Some(15.0), ..Default::default() };
        let small = Run { range: 3..end, strike: ratio < ink::FOR_TEXT, ..Default::default() };
        let words = fuse_ui::text(TextSpec { runs: vec![big, small], ..spec(&said, ink::body(13.0), false) }).ink(Some(on));
        card(Some(color.into()), Some(pen(ink::IRON, 1.2)), 6.0, edges(10.0, 5.0, 10.0, 6.0), words)
    };
    let samples = row(6.0, [sample(Color::WHITE), sample(Color::BLACK)]);
    let name = (!role.is_empty()).then(|| fuse_ui::text(spec(role, Font { weight: 600, ..ink::body(13.0) }, true)).max_width(240.0));
    tip_card(column(6.0, name.into_iter().chain([samples])))
}

impl Widget for Paint {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let columns = self.colors.len().clamp(1, MOST_PER_ROW);
        let (width, scale) = (el.size().w / columns as f64, canvas.scale());
        for (i, color) in self.colors.iter().enumerate() {
            // Each dab overlaps its neighbour a little, like strokes laid side by side.
            let (across, down) = (i % columns, i / columns);
            let left = across as f64 * width - if across == 0 { 0.0 } else { 2.0 };
            let dab = rect(left, down as f64 * 60.0 + (i % 2 * 2) as f64, width + 2.0, 42.0);
            smudge::LARGE.draw(canvas, &format!("paint {color:?} {i} {width:.1}"), dab, scale, |c| c.fill_rect(dab, *color));
        }
    }
}
