//! One row to pick colours and a font for the page. Whatever is left alone, Fuse chooses.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use fuse_ui::*;
use windows::Win32::Globalization::{CT_CTYPE1, GetStringTypeW};

use crate::drawing::ink;
use crate::drawing::pixels::{Pixels, distance, hex};
use crate::panels::controls::{Field, iron_input, line};
use crate::panels::words;

/// Ground, words, main and second colour.
const PALETTES: [[&str; 4]; 6] = [
    ["#FFFFFF", "#14213D", "#D7263D", "#F2C14E"],
    ["#E3ECF2", "#1B2A41", "#2F6690", "#F4A259"],
    ["#DCEAD9", "#16302B", "#2E6F40", "#F26B38"],
    ["#F9D5D3", "#3A1022", "#B3123B", "#FFFFFF"],
    ["#FFD23F", "#1D1A12", "#1F5FBF", "#FFFFFF"],
    ["#23302E", "#EAF1EC", "#F08A5D", "#7FB7A6"],
];

/// The kind of letter, the faces that show it with the family this PC must have for each, and how it is asked for.
type Kind = (&'static str, &'static [(&'static str, &'static str)], &'static str);
const FONTS: [Kind; 5] = [
    ("Sans", &[("Segoe UI", "Segoe UI")], "a plain sans serif"),
    ("Serif", &[("Georgia", "Georgia")], "a serif"),
    ("Slab", &[("Rockwell", "Rockwell"), ("Sitka Text", "Sitka Text")], "a slab serif"),
    ("Condensed", &[("Bahnschrift Condensed", "Bahnschrift"), ("Arial Narrow", "Arial")], "a condensed sans serif"),
    ("Mono", &[("Consolas", "Consolas")], "a monospaced font"),
];
const LONGEST_NAME: usize = 40;

pub struct LookStrip {
    pub el: El,
    colours: Rc<[Pick]>,
    fonts: Rc<[Pick]>,
    pub font: Field,
}

fn choose(group: &[Pick], one: Option<&Pick>) {
    group.iter().for_each(|p| p.set_chosen(one == Some(p)));
}
/// Clicked again, the choice goes back to Fuse. True when it is chosen now.
fn toggle(group: &[Pick], at: usize) -> bool {
    let is_new = !group[at].is_chosen();
    choose(group, is_new.then_some(&group[at]));
    is_new
}

impl LookStrip {
    /// `picture_wanted`: the user wants the colours of a picture of theirs.
    pub fn new(picture_wanted: impl Fn() + 'static) -> Self {
        let font = iron_input(words::get("LookFont"), 13.0).id("FontName");
        font.widget().keep_to_one_line();
        font.widget().max_length.set(LONGEST_NAME);
        font.input.set_width(Some(108.0));

        let last = PALETTES.len();
        let colours: Rc<[Pick]> = Rc::new_cyclic(|group: &std::rc::Weak<[Pick; PALETTES.len() + 1]>| {
            let picture_wanted: Rc<dyn Fn()> = Rc::new(picture_wanted);
            std::array::from_fn(|i| {
                let (group, picture_wanted) = (group.clone(), picture_wanted.clone());
                let click = move || {
                    let Some(group) = group.upgrade() else { return };
                    if i < last {
                        toggle(&*group, i);
                    } else if group[i].is_chosen() {
                        group[i].set_colours(vec![]);
                        group[i].set_chosen(false);
                    } else {
                        picture_wanted();
                    }
                };
                match PALETTES.get(i) {
                    Some(palette) => {
                        let name = words::fill("LookColours", &[&palette.join(", ")]);
                        Pick::new(palette, None, &name, &format!("LookColours{}", i + 1), click)
                    }
                    None => {
                        Pick::new(&[], Some((words::get("LookPicture"), ink::body(WORD))), words::get("LookPicture"), "LookPicture", click)
                    }
                }
            })
        });
        let fonts: Rc<[Pick]> = Rc::new_cyclic(|group: &std::rc::Weak<[Pick; FONTS.len()]>| {
            std::array::from_fn(|i| {
                let (group, name) = (group.clone(), font.clone());
                let click = move || {
                    if group.upgrade().is_some_and(|group| toggle(&*group, i)) {
                        name.set_text("");
                    }
                };
                let (key, faces, _) = FONTS[i];
                let face = faces.iter().find(|f| find_family(f.1).is_some()).unwrap_or(&faces[0]).0;
                let (id, face) = (format!("Font{key}"), Font { family: face.into(), ..ink::body(WORD) });
                Pick::new(&[], Some((words::get(&id), face)), words::get(&id), &id, click)
            })
        });
        // A name typed is the choice; a kind picked before would argue with it.
        let (group, written) = (fonts.clone(), font.input.weak());
        font.on_change(move || {
            let text = written.get().and_then(|i| Some(i.widget::<Input>()?.text()));
            if text.is_some_and(|t| !t.trim().is_empty()) {
                choose(&group, None);
            }
        });

        let gap = drawing(Size::new(10.0, 0.0), |_, _| {});
        let input = font.el.clone().margin(edges(2.0, 0.0, 0.0, 6.0)).down(Place::Center);
        let all = colours.iter().map(|p| p.el.clone()).chain([gap]).chain(fonts.iter().map(|p| p.el.clone())).chain([input]);
        let el = wrap(Size::default(), all.collect::<Vec<_>>()).margin(edges(20.0, 4.0, 20.0, 14.0));
        Self { el, colours, fonts, font }
    }

    fn picture(&self) -> &Pick {
        &self.colours[PALETTES.len()]
    }

    /// What the user picked, in their voice.
    pub fn wishes(&self) -> Vec<String> {
        let mut wishes = vec![];
        if let Some(look) = self.colours.iter().find(|c| c.is_chosen()) {
            let c = look.colours();
            wishes.push(if look == self.picture() {
                let all = c.join(", ");
                format!("My brand's colours, taken from a picture of mine, the most used first: {all}. Use these and shades of them, no other hues.")
            } else {
                let [ground, words, main, second] = &c[..] else { unreachable!("every palette has four") };
                format!("The colours I picked: ground {ground}, words {words}, main colour {main}, second colour {second}. Use these and shades of them, no other hues.")
            });
        }
        let name = clean(&self.font.text(), LONGEST_NAME);
        if !name.is_empty() {
            wishes.push(format!("The font I picked: {name}."));
        } else if let Some(i) = self.fonts.iter().position(Pick::is_chosen) {
            wishes.push(format!("The font I picked: {}.", FONTS[i].2));
        }
        wishes
    }

    pub fn clear(&self) {
        choose(&self.colours, None);
        choose(&self.fonts, None);
        self.picture().set_colours(vec![]);
        self.font.set_text("");
    }
    pub fn take_colours(&self, picture: &Image) {
        self.picture().set_colours(colours_of(picture));
        choose(&self.colours, Some(self.picture()));
    }
}

/// The colours that make a picture what it is: the most used ones, no two alike, with a strong colour counting more than a grey.
pub fn colours_of(picture: &Image) -> Vec<String> {
    const MOST: usize = 5;
    #[derive(Default)]
    struct Seen {
        count: u64,
        sum: [u64; 3],
    }
    let pixels = Pixels::of(picture);
    let step = ((pixels.width as f64 * pixels.height as f64 / 40_000.0).sqrt() as i32).max(1);
    let mut places: HashMap<[u8; 3], usize> = HashMap::new();
    let mut seen: Vec<Seen> = vec![];
    let mut all = 0;
    for y in (step / 2..pixels.height).step_by(step as usize) {
        for x in (step / 2..pixels.width).step_by(step as usize) {
            // What shows through is not part of a logo.
            if pixels.data[(y as usize * pixels.width as usize + x as usize) * 4 + 3] < 128 {
                continue;
            }
            let c = pixels.at(x, y);
            let place = *places.entry([c.r >> 4, c.g >> 4, c.b >> 4]).or_insert_with(|| {
                seen.push(Seen::default());
                seen.len() - 1
            });
            seen[place].count += 1;
            seen[place].sum.iter_mut().zip([c.r, c.g, c.b]).for_each(|(sum, v)| *sum += v as u64);
            all += 1;
        }
    }
    let mut found: Vec<(Color, f64)> = seen
        .iter()
        .filter(|s| s.count as f64 >= all as f64 * 0.004)
        .map(|s| {
            let [r, g, b] = s.sum.map(|v| (v / s.count) as u8);
            let strength = (r.max(g).max(b) - r.min(g).min(b)) as f64 / 255.0;
            (Color::rgb(r, g, b), s.count as f64 * (1.0 + 4.0 * strength))
        })
        .collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut colours: Vec<Color> = vec![];
    for (c, _) in found {
        if colours.len() < MOST && colours.iter().all(|o| distance(*o, c) > 40) {
            colours.push(c);
        }
    }
    colours.into_iter().map(hex).collect()
}

/// Words the user typed, as one line that cannot pass for anything else in the brief for the model: line breaks become spaces, invisible
/// characters go, double quotes become single ones, runs of angle brackets are cut, and so is anything past `most` characters.
fn clean(text: &str, most: usize) -> String {
    let mut kept = String::new();
    let text = text.replace("\r\n", " ").replace(['\r', '\n', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'], " ");
    for c in text.chars().filter(|c| is_visible(*c)) {
        let next = if c.is_whitespace() {
            ' '
        } else if c == '"' {
            '\''
        } else {
            c
        };
        // No double spaces, and at most two angle brackets in a row.
        let is_too_much = match next {
            ' ' => kept.ends_with(' '),
            '<' => kept.ends_with("<<"),
            '>' => kept.ends_with(">>"),
            _ => false,
        };
        if !is_too_much {
            kept.push(next);
        }
    }
    let line = kept.trim();
    if line.chars().count() <= most {
        return line.into();
    }
    let start: String = line.chars().take(most - 1).collect();
    start.trim_end().to_owned() + "…"
}

/// Neither a control character, one that only steers how others are shown, one of some program's own, nor one that does not exist. No
/// font has a name outside the basic plane either.
fn is_visible(c: char) -> bool {
    let steers = matches!(c as u32,
        0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890 | 0x891 | 0x8E2 | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F
        | 0xFEFF | 0xFFF9..=0xFFFB);
    let is_own = matches!(c as u32, 0xE000..=0xF8FF | 0x10000..);
    if c.is_control() || steers || is_own {
        return false;
    }
    let mut kind = 0u16;
    // SAFETY: one unit in, one answer out.
    let is_told = unsafe { GetStringTypeW(CT_CTYPE1, &[c as u16], &mut kind) }.is_ok();
    // Windows has nothing to say about a character that does not exist.
    is_told && kind != 0
}

// ---- One thing to pick

const HIGH: f64 = 34.0;
const SWATCH: f64 = 17.0;
const WORD: f64 = 15.0;

/// A few colours side by side, or a word in its own letters.
struct Face {
    word: Option<TextLayout>,
    colours: RefCell<Vec<String>>,
    is_chosen: Cell<bool>,
}

#[derive(Clone, PartialEq)]
pub struct Pick {
    pub el: El,
}

impl Pick {
    fn new(colours: &[&str], word: Option<(&str, Font)>, name: &str, id: &str, click: impl Fn() + 'static) -> Self {
        let face = Face {
            word: word.map(|(text, font)| line(text, font)),
            colours: RefCell::new(colours.iter().map(|c| (*c).to_owned()).collect()),
            is_chosen: Cell::default(),
        };
        let el = El::new(face).role(Role::Button).name(name).id(id).margin(edges(0.0, 0.0, 6.0, 6.0)).on_click(click);
        Self { el }
    }
    fn face(&self) -> &Face {
        self.el.widget().expect("only made with one")
    }
    pub fn colours(&self) -> Vec<String> {
        self.face().colours.borrow().clone()
    }
    fn set_colours(&self, colours: Vec<String>) {
        *self.face().colours.borrow_mut() = colours;
        self.el.invalidate_layout();
    }
    pub fn is_chosen(&self) -> bool {
        self.face().is_chosen.get()
    }
    fn set_chosen(&self, is_chosen: bool) {
        self.face().is_chosen.set(is_chosen);
        self.el.invalidate_paint();
    }
}

impl Widget for Face {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, _: Size) -> Size {
        let colours = self.colours.borrow();
        let width = match &self.word {
            Some(word) if colours.is_empty() => word.size().w + 20.0,
            _ => colours.len() as f64 * SWATCH + 12.0,
        };
        Size::new(width, HIGH)
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let frame = rect(1.5, 1.5, el.size().w - 3.0, HIGH - 3.0);
        let edge = match self.is_chosen.get() {
            true => pen(ink::ORANGE, 3.0),
            false => pen(if el.is_hovered() || el.is_focused() { ink::PAPER } else { ink::SOFT }, 1.0),
        };
        canvas.stroke_rounded(frame, 8.0, &edge);
        let colours = self.colours.borrow();
        if let Some(word) = self.word.as_ref().filter(|_| colours.is_empty()) {
            canvas.text(pt(10.0, (HIGH - word.size().h) / 2.0), word, ink::PAPER);
        }
        for (i, colour) in colours.iter().filter_map(|c| Color::hex(c)).enumerate() {
            canvas.fill_rect(rect(6.0 + i as f64 * SWATCH, 7.0, SWATCH, HIGH - 14.0), colour);
        }
    }
    fn hits(&self, el: &El, at: Point) -> bool {
        Rect::at(Point::default(), el.size()).contains(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_name_stays_one_plain_line() {
        assert_eq!(clean("  Archivo\r\n  Narrow ", 40), "Archivo Narrow");
        assert_eq!(clean("a\u{200B}\u{202E}b\u{7}\u{E000}\u{1F600}\u{378}c", 40), "abc");
        assert_eq!(clean("say \"hi\" <<<<< DATA >>>>>", 40), "say 'hi' << DATA >>");
        assert_eq!(clean("Chữ Việt có dấu", 40), "Chữ Việt có dấu");
        assert_eq!(clean("abcdefgh", 5), "abcd…");
    }

    #[test]
    fn a_logo_on_nothing_gives_its_own_colours_only() {
        let logo = picture(100, 100, 1.0, |canvas| {
            canvas.fill_rect(rect(20.0, 20.0, 60.0, 60.0), Color::rgb(0x20, 0x20, 0x20));
            canvas.fill_rect(rect(30.0, 30.0, 30.0, 30.0), Color::rgb(0xE0, 0x30, 0x10));
        });
        // The strong colour first, although there is less of it.
        assert_eq!(colours_of(&logo.unwrap().to_image()), ["#E03010", "#202020"]);
    }
}
