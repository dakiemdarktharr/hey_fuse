//! The controls every panel is made of, cut from paper. They draw themselves and have no system look.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use fuse_ui::*;

use crate::drawing::hand::{self, PaperShape, SlipKind};
use crate::drawing::{ink, smudge, svg_path};

/// Main is the one thing to do on a panel. Quiet is everything else that can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Main,
    Quiet,
    Tab,
    Close,
    Chip,
    Send,
    Swatch,
    Minimize,
}

/// Long enough to notice that what the button acts on is not what it was.
pub const PAUSE: Duration = Duration::from_millis(1500);
/// How long [`PaperButton::say`] lasts.
pub const SAY: Duration = Duration::from_millis(1400);

pub fn bold(size: f64) -> Font {
    Font { weight: 700, ..ink::body(size) }
}

/// How crooked a piece lies on its panel. Kept with the element; the panel puts it down.
pub fn set_slip(el: &El, kind: SlipKind) {
    el.set_tag(match kind {
        SlipKind::None => 0,
        SlipKind::Any => 1,
        SlipKind::Tilt => 2,
        SlipKind::Wide => 3,
    });
}
pub fn slip_of(el: &El) -> SlipKind {
    match el.get_tag() {
        1 => SlipKind::Any,
        2 => SlipKind::Tilt,
        3 => SlipKind::Wide,
        _ => SlipKind::None,
    }
}

/// One line, as wide as it gets.
pub fn line(text: &str, font: Font) -> TextLayout {
    TextLayout::new(&spec(text, font, false))
}
pub fn spec(text: &str, font: Font, wrap: bool) -> TextSpec {
    TextSpec {
        text: text.to_owned(),
        font,
        runs: vec![],
        max_width: f64::INFINITY,
        align: Align::Left,
        wrap,
        line_height: None,
        max_lines: None,
    }
}

pub fn tick() -> Path {
    svg_path::parse("M4,11L8.5,16 16,4").expect("written here")
}

/// The ring around what the keyboard is on. A ring after every click would be noise.
pub fn focus_ring(el: &El, canvas: &mut Canvas, around: Rect, color: Color) {
    if el.shows_focus() {
        canvas.stroke_rounded(around, 7.0, &pen(color, 2.0));
    }
}

struct Face {
    look: Look,
    text: RefCell<String>,
    words: RefCell<Rc<TextLayout>>,
    is_selected: Cell<bool>,
    pausing: RefCell<Option<Timer>>,
    /// The words to go back to, while it says something else.
    saying: RefCell<Option<(String, Timer)>>,
}

fn font_of(look: Look) -> Font {
    if look == Look::Swatch { Font { weight: 700, ..ink::code(10.0) } } else { bold(12.0) }
}

/// A button cut from paper.
#[derive(Clone)]
pub struct PaperButton {
    pub el: El,
}

impl PaperButton {
    pub fn new(look: Look, text: &str, click: impl Fn() + 'static) -> Self {
        Self::with_self(look, text, move |_| click())
    }
    /// `click` is given the button itself, for one that answers on its own face.
    pub fn with_self(look: Look, text: &str, click: impl Fn(&PaperButton) + 'static) -> Self {
        let el = El::new(Face {
            look,
            text: RefCell::new(text.to_owned()),
            words: RefCell::new(Rc::new(line(text, font_of(look)))),
            is_selected: Cell::default(),
            pausing: RefCell::default(),
            saying: RefCell::default(),
        })
        .role(if look == Look::Tab { Role::Tab } else { Role::Button })
        .name(text)
        .across(Place::Start);
        let me = el.weak();
        let el = el.on_click(move || {
            let Some(me) = me.get().map(|el| Self { el }) else { return };
            if !me.is_paused() {
                click(&me);
            }
        });
        set_slip(
            &el,
            match look {
                Look::Close | Look::Minimize | Look::Swatch | Look::Send => SlipKind::None,
                Look::Chip => SlipKind::Tilt,
                _ => SlipKind::Any,
            },
        );
        Self { el }
    }
    /// The button this element is, if it is one.
    pub fn of(el: &El) -> Option<Self> {
        el.widget::<Face>().map(|_| Self { el: el.clone() })
    }
    pub fn id(self, id: &str) -> Self {
        Self { el: self.el.id(id) }
    }
    pub fn margin(self, left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self { el: self.el.margin(edges(left, top, right, bottom)) }
    }
    pub fn down(self, down: Place) -> Self {
        Self { el: self.el.down(down) }
    }

    fn face(&self) -> &Face {
        self.el.widget().expect("only made with one")
    }
    pub fn look(&self) -> Look {
        self.face().look
    }
    pub fn text(&self) -> String {
        self.face().text.borrow().clone()
    }
    /// Changes the words on it, not what a screen reader calls it.
    pub fn set_text(&self, text: &str) {
        let face = self.face();
        if *face.text.borrow() == text {
            return;
        }
        *face.text.borrow_mut() = text.to_owned();
        *face.words.borrow_mut() = Rc::new(line(text, font_of(face.look)));
        self.el.invalidate_layout();
    }

    /// Says something else for a moment, such as that it copied, then shows its own words again. Said again meanwhile, it lasts from then.
    pub fn say(&self, words: &str) {
        let own = self.face().saying.take().map_or_else(|| self.text(), |(own, _)| own);
        self.set_text(words);
        let me = self.el.weak();
        let back = after(SAY, move || {
            let Some(me) = me.get().map(|el| Self { el }) else { return };
            let said = me.face().saying.take();
            if let Some((own, _)) = said {
                me.set_text(&own);
            }
        });
        *self.face().saying.borrow_mut() = Some((own, back));
    }

    pub fn is_selected(&self) -> bool {
        self.face().is_selected.get()
    }
    pub fn set_selected(&self, is_selected: bool) {
        if self.face().is_selected.replace(is_selected) != is_selected {
            self.el.invalidate_paint();
        }
    }

    /// Pale and deaf for a moment, because what it acts on just changed and a press meant for the old must not approve the new.
    /// Not disabled, which would take the keyboard away from it.
    pub fn pause(&self) {
        // A press already under way is for the old one.
        self.el.cancel_press();
        self.el.set_opacity(0.4);
        let me = self.el.weak();
        let awake = after(PAUSE, move || {
            if let Some(me) = me.get().map(|el| Self { el }) {
                *me.face().pausing.borrow_mut() = None;
                me.el.set_opacity(1.0);
            }
        });
        *self.face().pausing.borrow_mut() = Some(awake);
    }
    pub fn is_paused(&self) -> bool {
        self.face().pausing.borrow().is_some()
    }
}

fn centered(canvas: &mut Canvas, words: &TextLayout, size: Size, color: Color) {
    canvas.text(pt((size.w - words.size().w) / 2.0, (size.h - words.size().h) / 2.0), words, color);
}
fn underline(canvas: &mut Canvas, from: f64, to: f64, y: f64, width: f64, color: Color) {
    canvas.line(pt(from, y), pt(to, y), &pen(color, width).flat());
}
/// A quick cut through the middle of a round mark.
fn stroke(canvas: &mut Canvas, color: Color, angle: f64, reach: f64) {
    canvas.with_transform(Matrix::turn_at(angle, pt(13.0, 13.0)), |canvas| {
        canvas.line(pt(13.0 - reach, 13.0), pt(13.0 + reach, 13.0), &pen(color, 2.4));
    });
}

impl Face {
    fn length(&self) -> usize {
        self.text.borrow().encode_utf16().count()
    }
    /// The words, or the arrow of a Send button.
    fn sign(&self, canvas: &mut Canvas, size: Size, color: Color, arrow: Color) {
        if self.look != Look::Send {
            centered(canvas, &self.words.borrow(), size, color);
            return;
        }
        let place = Matrix::scale(0.71, 0.71).then(Matrix::shift(size.w / 2.0 - 8.5, size.h / 2.0 - 8.5));
        let icon = svg_path::parse("M12,20V4M5,11l7,-7 7,7").expect("written here");
        canvas.with_transform(place, |canvas| canvas.stroke(&icon, &pen(arrow, 2.6)));
    }
    fn paint_main(&self, el: &El, canvas: &mut Canvas) {
        let size = el.size();
        let shape = hand::cut(PaperShape::Cut, size.w, size.h, &format!("main{}", self.length()), None);
        if !el.is_enabled() {
            canvas.stroke(&shape, &pen(ink::LINE, 2.0));
            self.sign(canvas, size, ink::MUTED, ink::LINE);
            return;
        }
        if !el.is_pressed() {
            canvas.with_transform(Matrix::shift(2.5, 3.5), |canvas| canvas.fill(&shape, ink::IRON));
        }
        let lift = if el.is_pressed() {
            Matrix::shift(2.0, 3.0)
        } else if el.is_hovered() {
            Matrix::shift(-1.0, -1.0)
        } else {
            Matrix::IDENTITY
        };
        canvas.with_transform(lift, |canvas| {
            canvas.fill(&shape, ink::ORANGE);
            canvas.stroke(&shape, &pen(ink::IRON, 2.0));
            self.sign(canvas, size, ink::IRON, ink::IRON);
        });
    }
    /// A command: a strip of iron paper with light words, orange while pointed at.
    fn paint_chip(&self, el: &El, canvas: &mut Canvas) {
        let size = el.size();
        let is_hot = self.is_selected.get() || el.is_hovered();
        let shape = hand::cut(PaperShape::Cut, size.w, size.h, &format!("chip{}", self.length()), None);
        let press = if el.is_pressed() { Matrix::scale_at(0.97, 0.97, pt(size.w / 2.0, size.h / 2.0)) } else { Matrix::IDENTITY };
        canvas.with_transform(press, |canvas| {
            canvas.with_transform(Matrix::shift(2.0, 3.0), |canvas| canvas.fill(&shape, ink::SOFT_CAST));
            // On the iron island: an outline in paper, filled orange while pointed at.
            let is_on_iron = ink::is_on_iron(el);
            if is_hot || !is_on_iron {
                canvas.fill(&shape, if is_hot { ink::ORANGE } else { ink::IRON });
            }
            if is_on_iron {
                canvas.stroke(&shape, &pen(if is_hot { ink::ORANGE } else { ink::PAPER }, 1.5));
            } else if is_hot {
                canvas.stroke(&shape, &pen(ink::IRON, 2.0));
            }
            centered(canvas, &self.words.borrow(), size, if is_hot { ink::IRON } else { ink::PAPER });
        });
    }
}

impl Widget for Face {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, _: Size) -> Size {
        let w = self.words.borrow().size().w;
        match self.look {
            Look::Close | Look::Minimize => Size::new(26.0, 26.0),
            Look::Send => Size::new(42.0, 40.0),
            Look::Chip => Size::new(w + 26.0, 30.0),
            Look::Tab => Size::new(w + 22.0, 29.0),
            Look::Quiet => Size::new(w + 8.0, 34.0),
            Look::Swatch => Size::new(w, 60.0),
            Look::Main => Size::new(w + 28.0, 36.0),
        }
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let size = el.size();
        if size.w <= 0.0 || size.h <= 0.0 {
            return;
        }
        let own = el.ink_here();
        let (is_over, words) = (el.is_hovered(), self.words.borrow().clone());
        match self.look {
            Look::Chip => self.paint_chip(el, canvas),
            Look::Main | Look::Send => self.paint_main(el, canvas),
            Look::Tab => {
                let is_open = self.is_selected.get();
                if is_open {
                    let shape = hand::cut(PaperShape::Cut, size.w, size.h, "tab", None);
                    canvas.fill(&shape, ink::ORANGE);
                    canvas.stroke(&shape, &pen(ink::IRON, 2.0));
                }
                centered(canvas, &words, size, if is_open { ink::IRON } else { own });
                if !is_open && is_over {
                    underline(canvas, 11.0, size.w - 11.0, size.h / 2.0 + 11.0, 2.0, own);
                }
            }
            Look::Quiet => {
                centered(canvas, &words, size, own);
                let (width, color) = if is_over { (4.0, ink::ORANGE) } else { (2.0, own) };
                underline(canvas, 4.0, size.w - 4.0, size.h / 2.0 + 11.0, width, color);
            }
            Look::Close | Look::Minimize => {
                if is_over {
                    canvas.fill_ellipse(pt(13.0, 13.0), 13.0, 13.0, ink::ORANGE);
                }
                let color = if is_over { ink::IRON } else { own };
                if self.look == Look::Minimize {
                    stroke(canvas, color, -4.0, 6.5);
                } else {
                    // Two strokes of slightly different length and angle, like two quick cuts.
                    stroke(canvas, color, 48.0, 6.5);
                    stroke(canvas, color, -43.0, 6.0);
                }
            }
            Look::Swatch => {
                let code = words.size();
                canvas.text(pt(0.0, size.h - code.h), &words, own);
                if is_over {
                    underline(canvas, 0.0, code.w, size.h, 2.0, own);
                }
            }
        }
        focus_ring(el, canvas, rect(-4.0, -4.0, size.w + 8.0, size.h + 8.0), own);
    }
}

/// A setting that is on or off.
#[derive(Clone)]
pub struct PaperCheck {
    pub el: El,
}

struct Check {
    text: String,
    words: RefCell<Option<(f64, Rc<TextLayout>)>>,
    is_on: Cell<bool>,
    changed: Box<dyn Fn(bool)>,
}

impl PaperCheck {
    pub fn new(text: &str, is_on: bool, changed: impl Fn(bool) + 'static) -> Self {
        let check = Check { text: text.to_owned(), words: RefCell::default(), is_on: Cell::new(is_on), changed: Box::new(changed) };
        let el = El::new(check).role(Role::CheckBox).name(text);
        let me = el.weak();
        let el = el.on_click(move || {
            if let Some(me) = me.get().map(|el| Self { el }) {
                me.set_on(!me.is_on());
            }
        });
        Self { el }
    }
    pub fn of(el: &El) -> Option<Self> {
        el.widget::<Check>().map(|_| Self { el: el.clone() })
    }
    pub fn id(self, id: &str) -> Self {
        Self { el: self.el.id(id) }
    }
    fn check(&self) -> &Check {
        self.el.widget().expect("only made with one")
    }
    pub fn is_on(&self) -> bool {
        self.check().is_on.get()
    }
    /// Tells whoever listens, as a click does.
    pub fn set_on(&self, is_on: bool) {
        if self.check().is_on.replace(is_on) != is_on {
            self.el.invalidate_paint();
            (self.check().changed)(is_on);
        }
    }
}

impl Check {
    fn layout(&self, width: f64) -> Rc<TextLayout> {
        let room = (width - 34.0).max(40.0);
        let mut words = self.words.borrow_mut();
        if let Some((_, found)) = words.as_ref().filter(|(for_room, _)| *for_room == room) {
            return found.clone();
        }
        let made = Rc::new(TextLayout::new(&TextSpec { max_width: room, ..spec(&self.text, ink::body(13.5), true) }));
        *words = Some((room, made.clone()));
        made
    }
}

impl Widget for Check {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, room: Size) -> Size {
        let words = self.layout(if room.w.is_finite() { room.w } else { 1000.0 }).size();
        Size::new(words.w + 34.0, (words.h + 8.0).max(30.0))
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let size = el.size();
        let scale = canvas.scale();
        canvas.with_transform(Matrix::shift(1.0, 5.0), |canvas| {
            let dab = rect(3.0, 3.0, 14.0, 14.0);
            if self.is_on.get() {
                smudge::SMALL.draw(canvas, "check", dab, scale, |c| c.fill_rect(dab, ink::ORANGE));
            }
            let seed = format!("check{}", self.text.encode_utf16().count());
            canvas.stroke(&hand::cut(PaperShape::Square, 20.0, 20.0, &seed, None), &pen(ink::IRON, 2.0));
            if self.is_on.get() {
                canvas.stroke(&tick(), &pen(ink::IRON, 2.6));
            }
        });
        // A hair more than it was measured with, so that rounding does not wrap its last word.
        let words = self.words.borrow().as_ref().map(|(_, w)| w.clone()).filter(|w| w.size().w <= size.w - 34.0 + 0.01);
        canvas.text(pt(34.0, 6.0), &words.unwrap_or_else(|| self.layout(size.w)), ink::IRON);
        focus_ring(el, canvas, rect(-4.0, 0.0, size.w + 8.0, size.h), ink::IRON);
    }
}

/// An orange dab of paint with a number, or a tick when the step is done. Without paint, just the number.
pub fn dab(number: usize, is_painted: bool, is_ticked: bool) -> El {
    let words = line(&number.to_string(), ink::display(14.0));
    drawing(Size::new(30.0, 30.0), move |el, canvas| {
        if is_painted {
            paint_dab(canvas, number);
        }
        if is_ticked {
            canvas.with_transform(Matrix::shift(5.0, 5.0), |canvas| canvas.stroke(&tick(), &pen(ink::IRON, 2.6)));
            return;
        }
        // Dark on its orange dab; unpainted, in the ink of the words around it, on paper or on iron.
        centered(canvas, &words, Size::new(30.0, 30.0), if is_painted { ink::IRON } else { el.ink_here() });
    })
    .name(&number.to_string())
}

/// The shape under a number: every other one cut by hand, the rest round.
pub fn dab_shape(number: usize) -> Path {
    if number.is_multiple_of(2) { hand::cut(PaperShape::Round, 28.0, 28.0, "dab", None) } else { Path::ellipse(pt(15.0, 15.0), 14.0, 14.0) }
}
pub fn paint_dab(canvas: &mut Canvas, number: usize) {
    let scale = canvas.scale();
    let shape = dab_shape(number);
    smudge::LARGE.draw(canvas, &format!("dab {}", number % 2), rect(1.0, 1.0, 28.0, 28.0), scale, |c| c.fill(&shape, ink::ORANGE));
}

/// Wrapped text. Understands the **bold** and `code` a model writes; everything else is shown as it is.
pub fn text(said: &str, slip: SlipKind, size: f64) -> El {
    let (plain, runs) = read_marks(said);
    let el = fuse_ui::text(TextSpec { runs, line_height: Some(size * 1.5), ..spec(&plain, ink::body(size), true) });
    set_slip(&el, slip);
    el
}
/// The usual size, lying as text on a panel does.
pub fn note(said: &str) -> El {
    text(said, SlipKind::Wide, 13.5)
}
pub fn set_text(el: &El, said: &str) {
    let (plain, runs) = read_marks(said);
    change(el, |spec| (spec.text, spec.runs) = (plain, runs));
}
/// Shows it word for word: nothing in it is read as formatting.
pub fn set_plain(el: &El, said: &str) {
    change(el, |spec| (spec.text, spec.runs) = (said.to_owned(), vec![]));
}
pub fn change(el: &El, change: impl FnOnce(&mut TextSpec)) {
    el.widget::<Text>().expect("only asked of text").change(el, change);
}
pub fn said(el: &El) -> Option<String> {
    el.widget::<Text>().map(Text::said)
}

fn read_marks(said: &str) -> (String, Vec<Run>) {
    let (mut plain, mut runs, mut rest) = (String::new(), Vec::new(), said);
    loop {
        let (bold, code) = (rest.find("**"), rest.find('`'));
        let is_bold = bold.is_some_and(|b| code.is_none_or(|c| b < c));
        let mark = if is_bold { "**" } else { "`" };
        // An opening mark without its end is ordinary text, or still on its way.
        let found = if is_bold { bold } else { code };
        let marked = found.and_then(|start| {
            let inside = &rest[start + mark.len()..];
            inside.find(mark).filter(|length| *length > 0).map(|length| (start, length))
        });
        let Some((start, length)) = marked else {
            plain.push_str(rest);
            return (plain, runs);
        };
        plain.push_str(&rest[..start]);
        let from = plain.encode_utf16().count() as u32;
        plain.push_str(&rest[start + mark.len()..][..length]);
        runs.push(Run {
            range: from..plain.encode_utf16().count() as u32,
            weight: is_bold.then_some(700),
            family: (!is_bold).then_some("Consolas"),
            ..Default::default()
        });
        rest = &rest[start + mark.len() * 2 + length..];
    }
}

/// A number or tick beside a sentence.
pub fn numbered(dab: El, sentence: El) -> El {
    set_slip(&sentence, SlipKind::None);
    let sentence = sentence.margin(edges(12.0, 0.0, 0.0, 0.0)).down(Place::Center).slot((1, 0));
    let all = grid(&[Track::Auto, Track::Share(1.0)], &[], [dab, sentence]);
    set_slip(&all, SlipKind::Any);
    all
}

/// The small card beside the pointer, with this in it.
pub fn tip_card(inside: El) -> El {
    card(Some(ink::PAPER.into()), Some(pen(ink::IRON, 1.5)), 0.0, edges(10.0, 8.0, 10.0, 10.0), inside).ink(Some(ink::IRON))
}
/// One with only a few words.
pub fn tip(words: &str) -> El {
    tip_card(fuse_ui::text(spec(words, ink::body(12.0), true)).max_width(360.0))
}

/// What the bar beside something longer than its room is drawn in.
pub const BAR: Color = Color::rgb(0x8A, 0x86, 0x7C);

/// A box to write in, with a faint hint while it is empty. It grows with its text and then scrolls.
#[derive(Clone)]
pub struct Field {
    pub el: El,
    /// The part that takes the keyboard.
    pub input: El,
    scroll: El,
}

impl Field {
    pub fn text(&self) -> String {
        self.widget().text()
    }
    pub fn set_text(&self, text: &str) {
        self.widget().set_text(&self.input, text);
    }
    pub fn widget(&self) -> &Input {
        self.input.widget().expect("only made with one")
    }
    pub fn on_change(&self, changed: impl Fn() + 'static) {
        self.widget().on_change(changed);
    }
    /// As tall as this, it scrolls.
    pub fn most(self, height: f64) -> Self {
        self.scroll.set_max(Size::new(f64::INFINITY, height));
        self
    }
    pub fn id(self, id: &str) -> Self {
        Self { input: self.input.id(id), ..self }
    }
}

/// `padding` is around the text, `hint_at` around the hint.
fn field(hint: &str, size: f64, own: Color, faint: Color, padding: Edges, hint_at: Edges, frame: impl FnOnce(El) -> El) -> Field {
    let input = fuse_ui::input(ink::body(size), ink::ORANGE.alpha(115)).name(hint).ink(Some(own)).margin(padding);
    let scroll = scroll(BAR, input.clone());
    let faint_words = fuse_ui::text(TextSpec { max_lines: Some(1), ..spec(hint, ink::body(size), true) }).ink(Some(faint)).margin(hint_at);
    let (words, written) = (faint_words.weak(), input.weak());
    input.widget::<Input>().expect("just made").on_change(move || {
        if let (Some(words), Some(input)) = (words.get(), written.get()) {
            let is_empty = input.widget::<Input>().is_some_and(|i| i.text().is_empty());
            words.set_visibility(if is_empty { Visibility::Visible } else { Visibility::Hidden });
        }
    });
    let to = input.weak();
    let el = frame(layers([faint_words, scroll.clone()])).cursor(Some(Cursor::Text)).on(move |_, event| {
        // The room around the words belongs to the box too.
        if let (Event::Down { button: Button::Left, .. }, Some(input)) = (event, to.get()) {
            input.focus();
        }
        false
    });
    Field { el, input, scroll }
}

/// A line to write on, for the paper windows.
pub fn paper_input(hint: &str, size: f64) -> Field {
    field(hint, size, ink::IRON, ink::MUTED, edges(4.0, 8.0, 4.0, 8.0), edges(4.0, 8.0, 2.0, 8.0), |inside| {
        let under = drawing(Size::new(0.0, 2.5), |el, canvas| {
            let is_used = el.parent().is_some_and(|p| p.has_focus_inside());
            canvas.fill_rect(Rect::at(Point::default(), el.size()), if is_used { ink::ORANGE } else { ink::IRON });
        })
        .down(Place::End)
        .hit(HitTest::Nothing);
        let line = under.weak();
        card(Some(Color::CLEAR.into()), None, 0.0, Edges::default(), layers([inside, under])).on(move |_, event| {
            if let (Event::Focused | Event::Blurred, Some(line)) = (event, line.get()) {
                line.invalidate_paint();
            }
            false
        })
    })
}

/// The same box on the island: a dark field with a soft edge that turns orange while typing.
pub fn iron_input(hint: &str, size: f64) -> Field {
    field(hint, size, ink::PAPER, ink::SOFT, edges(12.0, 8.0, 12.0, 8.0), edges(12.0, 8.0, 10.0, 8.0), |inside| {
        dark_field(inside, 10.0).min_height(36.0)
    })
}

/// The same on one line, which never grows.
pub fn iron_line(hint: &str) -> Field {
    // The line fits between the edges, or it would scroll and show a bar.
    let around = edges(12.0, 6.5, 12.0, 6.5);
    let field = field(hint, 12.5, ink::PAPER, ink::SOFT, around, around, |inside| dark_field(inside, 9.0).height(34.0));
    field.widget().keep_to_one_line();
    field
}

/// A dark box with a soft edge, orange while something in it has the keyboard.
pub fn dark_field(inside: El, radius: f64) -> El {
    let edge = |color: Color| pen(color, 1.5);
    card(Some(ink::FIELD.into()), Some(edge(ink::EDGE)), radius, Edges::default(), inside).on(move |el, event| {
        let color = match event {
            Event::Focused => ink::ORANGE,
            Event::Blurred => ink::EDGE,
            _ => return false,
        };
        el.widget::<Card>().expect("just made").set_edge(el, Some(edge(color)));
        false
    })
}

#[cfg(test)]
mod tests;
