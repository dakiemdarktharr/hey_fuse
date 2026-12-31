//! Everything in the ideas window except the browser itself, so it can be tested without one.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

use fuse_contracts::LayoutIdea;
use fuse_ui::*;

use super::look::LookStrip;
use crate::drawing::art::Group;
use crate::drawing::{ink, svg};
use crate::panels::controls::{BAR, Look, PaperButton, bold, set_plain, spec};
use crate::panels::words;
use crate::web::percent_encoded;

/// A site that shows good design, and where it searches.
pub struct DesignSite {
    pub name: &'static str,
    /// What is searched for goes at its end.
    address: &'static str,
}

pub const SITES: [DesignSite; 5] = [
    DesignSite { name: "Dribbble", address: "https://dribbble.com/search/" },
    DesignSite { name: "Behance", address: "https://www.behance.net/search/projects/" },
    DesignSite { name: "Awwwards", address: "https://www.awwwards.com/websites/?text=" },
    DesignSite { name: "Land-book", address: "https://land-book.com/?search=" },
    DesignSite { name: "Pinterest", address: "https://www.pinterest.com/search/pins/?q=" },
];

impl DesignSite {
    pub fn address(&self, query: &str) -> String {
        format!("{}{}", self.address, percent_encoded(query))
    }
}

/// What the view asks of its window.
pub struct Asks {
    pub close: Box<dyn Fn()>,
    /// What is in front was chosen.
    pub used: Rc<dyn Fn()>,
    /// The user wants the colours of a picture of theirs.
    pub picture_wanted: Box<dyn Fn()>,
    /// The tab of this one of [`SITES`] is in front.
    pub site_wanted: Box<dyn Fn(usize)>,
    /// The window is moved by its bar.
    pub drag: Box<dyn Fn()>,
}

pub struct IdeasView {
    me: Weak<Self>,
    pub el: El,
    web: El,
    pub look: LookStrip,
    pub use_it: PaperButton,
    /// The layouts, then the sites in order.
    tabs: OnceCell<Vec<PaperButton>>,
    note: El,
    scroll: El,
    layouts: El,
    cards: RefCell<Vec<IdeaCard>>,
    query: RefCell<String>,
    tab: Cell<usize>,
    has_picked: Cell<bool>,
    is_drawing: Cell<bool>,
    /// Why no layouts came.
    problem: RefCell<Option<String>>,
    used: Rc<dyn Fn()>,
    site_wanted: Box<dyn Fn(usize)>,
}

impl IdeasView {
    /// `web` is shown under the tabs of the sites.
    pub fn new(web: El, asks: Asks) -> Rc<Self> {
        Rc::new_cyclic(|me: &Weak<Self>| {
            let tab = |i: usize, name: &str| {
                let me = me.clone();
                let pick = move || {
                    if let Some(me) = me.upgrade() {
                        me.has_picked.set(true);
                        me.show(i);
                    }
                };
                PaperButton::new(Look::Tab, name, pick).id(&format!("IdeasTab{i}"))
            };
            let names = [words::get("IdeasLayouts")].into_iter().chain(SITES.iter().map(|s| s.name));
            let tabs: Vec<_> = names.enumerate().map(|(i, name)| tab(i, name)).collect();
            let used = asks.used.clone();
            let use_it = PaperButton::new(Look::Main, words::get("IdeasUse"), move || used()).id("IdeasUse");
            let close = PaperButton::new(Look::Close, words::get("IdeasClose"), asks.close).id("IdeasClose");
            let left = row(4.0, tabs.iter().map(|t| t.el.clone()).collect::<Vec<_>>()).down(Place::Center);
            let right = row(10.0, [use_it.el.clone(), close.el]).down(Place::Center).slot((1, 0));
            // Under the buttons, so that only the bar itself moves the window.
            let ground = card(Some(Color::CLEAR.into()), None, 0.0, Edges::default(), layers([])).span((2, 1)).on(move |_, event| {
                let is_press = matches!(event, Event::Down { button: Button::Left, .. });
                if is_press {
                    (asks.drag)();
                }
                is_press
            });
            let bar = grid(&[Track::Share(1.0), Track::Auto], &[Track::Auto], [ground, left, right]).margin(edges(16.0, 12.0, 14.0, 8.0));

            let note = text(spec("", ink::body(13.0), true)).id("IdeasNote").role(Role::Status).ink(Some(ink::SOFT));
            let note = note.margin(edges(24.0, 0.0, 24.0, 10.0)).slot((0, 1));
            let layouts = grid(&[Track::Share(1.0), Track::Share(1.0)], &[Track::Auto], []).margin(edges(20.0, 6.0, 20.0, 20.0));
            let scroll = scroll(BAR, layouts.clone()).slot((0, 2));
            let look = LookStrip::new(asks.picture_wanted);
            let rows = [Track::Auto, Track::Auto, Track::Share(1.0), Track::Auto];
            let all = [bar, note.clone(), scroll.clone(), web.clone().slot((0, 2)), look.el.clone().slot((0, 3))];
            let el = card(Some(ink::IRON.into()), None, 0.0, Edges::default(), grid(&[], &rows, all)).ink(Some(ink::PAPER));
            Self {
                me: me.clone(),
                el,
                web,
                look,
                use_it,
                tabs: tabs.into(),
                note,
                scroll,
                layouts,
                cards: RefCell::default(),
                query: RefCell::default(),
                tab: Cell::default(),
                has_picked: Cell::default(),
                is_drawing: Cell::default(),
                problem: RefCell::default(),
                used: asks.used,
                site_wanted: asks.site_wanted,
            }
        })
        .cleared()
    }
    fn cleared(self: Rc<Self>) -> Rc<Self> {
        self.clear();
        self
    }

    fn tabs(&self) -> &[PaperButton] {
        self.tabs.get().map_or(&[], Vec::as_slice)
    }
    /// 0 for the layouts, then the sites in order.
    pub fn tab(&self) -> usize {
        self.tab.get()
    }
    pub fn query(&self) -> String {
        self.query.borrow().clone()
    }
    pub fn cards(&self) -> Vec<IdeaCard> {
        self.cards.borrow().clone()
    }
    pub fn chosen(&self) -> Option<LayoutIdea> {
        self.cards.borrow().iter().find(|c| c.is_chosen()).map(|c| c.idea().clone())
    }
    #[cfg(test)]
    pub fn note(&self) -> String {
        crate::panels::controls::said(&self.note).unwrap_or_default()
    }

    pub fn clear(&self) {
        self.cards.borrow_mut().clear();
        self.look.clear();
        self.layouts.set_children([]);
        self.query.borrow_mut().clear();
        self.has_picked.set(false);
        self.is_drawing.set(true);
        self.problem.take();
        self.tabs()[1..].iter().for_each(|t| t.el.show(false));
        self.tabs()[0].set_text(words::get("IdeasLayouts"));
        self.show(0);
    }

    /// The sites are there at once while the layouts are still being drawn, so the first site is shown, unless the user already chose a
    /// tab.
    pub fn search(&self, query: &str) {
        *self.query.borrow_mut() = query.to_owned();
        self.tabs()[1..].iter().for_each(|t| t.el.show(true));
        if !self.has_picked.get() && self.cards.borrow().is_empty() {
            self.show(1);
        }
    }

    pub fn add(&self, idea: LayoutIdea) {
        let count = self.cards.borrow().len();
        let (me, used) = (self.me.clone(), self.used.clone());
        let card = IdeaCard::new(idea, count + 1, move |card| {
            if let Some(me) = me.upgrade() {
                me.choose(card);
            }
        });
        let is_left = count.is_multiple_of(2);
        let place = card.el.clone().slot(((count % 2) as u16, (count / 2) as u16));
        let place = place.margin(edges(if is_left { 0.0 } else { 9.0 }, 0.0, if is_left { 9.0 } else { 0.0 }, 18.0));
        let place = place.on(move |_, event| {
            if matches!(event, Event::Down { button: Button::Left, clicks: 2, .. }) {
                // After the press: the window may be gone then.
                let used = used.clone();
                later(move || used());
            }
            false
        });
        if let Some(rows) = self.layouts.widget::<Grid>() {
            rows.set_rows(&self.layouts, &vec![Track::Auto; count / 2 + 1]);
        }
        self.layouts.add(place);
        self.cards.borrow_mut().push(card);
        self.tabs()[0].set_text(&format!("{} {}", words::get("IdeasLayouts"), count + 1));
        self.update_use();
    }

    pub fn end_layouts(&self, problem: Option<&str>) {
        self.is_drawing.set(false);
        self.problem.replace(problem.map(str::to_owned));
        self.say(problem.unwrap_or(words::get("IdeasHint")));
    }
    pub fn say(&self, words: &str) {
        set_plain(&self.note, words);
    }

    fn choose(&self, card: &IdeaCard) {
        self.cards.borrow().iter().for_each(|c| c.set_chosen(c == card));
        self.update_use();
    }
    fn show(&self, tab: usize) {
        self.tab.set(tab);
        self.tabs().iter().enumerate().for_each(|(i, t)| t.set_selected(i == tab));
        self.scroll.show(tab == 0);
        // Hidden, not collapsed: the browser keeps its size and does not lay the page out again.
        self.web.set_visibility(if tab == 0 { Visibility::Hidden } else { Visibility::Visible });
        let problem = self.problem.borrow().clone().filter(|_| tab == 0);
        let is_drawing = tab == 0 && self.is_drawing.get();
        self.say(problem.as_deref().unwrap_or(words::get(if is_drawing { "IdeasDrawing" } else { "IdeasHint" })));
        self.update_use();
        if tab > 0 {
            (self.site_wanted)(tab - 1);
        }
    }
    fn update_use(&self) {
        self.use_it.el.set_enabled(self.tab.get() > 0 || self.cards.borrow().iter().any(IdeaCard::is_chosen));
    }
}

/// One layout Fuse drew: the picture, its name and why.
struct Drawn {
    idea: LayoutIdea,
    picture: Option<(Group, Rect)>,
    /// Its height for a width of one.
    shape: f64,
    is_chosen: Cell<bool>,
}

#[derive(Clone, PartialEq)]
pub struct IdeaCard {
    pub el: El,
}

impl IdeaCard {
    fn new(idea: LayoutIdea, number: usize, chosen: impl Fn(&IdeaCard) + 'static) -> Self {
        let picture = svg::parse(&idea.preview_svg, None).ok();
        let help = if picture.is_some() { &idea.why } else { words::get("PreviewFailed") };
        let (title, help) = (idea.title.clone(), help.to_owned());
        let shape = picture.as_ref().map_or(450.0 / 720.0, |(_, seen)| (seen.h / seen.w).clamp(0.4, 1.4));
        let el = El::new(Drawn { idea, picture, shape, is_chosen: Cell::default() }).role(Role::Button);
        let el = el.name(&title).id(&format!("Idea{number}"));
        el.set_help(&help);
        let me = el.weak();
        let el = el.on_click(move || {
            if let Some(el) = me.get() {
                chosen(&Self { el });
            }
        });
        Self { el }
    }
    fn own(&self) -> &Drawn {
        self.el.widget().expect("only made with one")
    }
    pub fn idea(&self) -> &LayoutIdea {
        &self.own().idea
    }
    pub fn is_chosen(&self) -> bool {
        self.own().is_chosen.get()
    }
    fn set_chosen(&self, is_chosen: bool) {
        self.own().is_chosen.set(is_chosen);
        self.el.invalidate_paint();
    }
}

impl Drawn {
    fn words(&self, width: f64) -> (TextLayout, TextLayout) {
        let of = |text: &str, font: Font| {
            TextLayout::new(&TextSpec { max_width: width.max(20.0), max_lines: Some(2), ..spec(text, font, true) })
        };
        (of(&self.idea.title, bold(14.5)), of(&self.idea.why, ink::body(12.5)))
    }
}

impl Widget for Drawn {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, room: Size) -> Size {
        let width = if room.w.is_finite() { room.w } else { 360.0 };
        let (title, why) = self.words(width);
        Size::new(width, width * self.shape + 12.0 + title.size().h + 2.0 + why.size().h)
    }
    fn paint(&self, el: &El, canvas: &mut Canvas) {
        let w = el.size().w;
        let frame = rect(0.0, 0.0, w, w * self.shape);
        canvas.with_shape(&Path::rounded(frame, 10.0), |canvas| {
            canvas.fill_rect(frame, ink::FIELD);
            if let Some((drawing, seen)) = &self.picture {
                let place = Matrix::shift(-seen.x, -seen.y).then(Matrix::scale(w / seen.w, frame.h / seen.h));
                canvas.with_transform(place, |canvas| {
                    canvas.fill_rect(*seen, Color::WHITE);
                    canvas.with_clip(*seen, |canvas| drawing.draw(canvas));
                });
            }
        });
        let is_chosen = self.is_chosen.get();
        if is_chosen || el.is_hovered() || el.is_focused() {
            let edge = if is_chosen { pen(ink::ORANGE, 4.0) } else { pen(ink::SOFT, 2.0) };
            canvas.stroke_rounded(frame.grow(-1.0), 10.0, &edge);
        }
        let (title, why) = self.words(w);
        canvas.text(pt(0.0, frame.h + 10.0), &title, ink::PAPER);
        canvas.text(pt(0.0, frame.h + 12.0 + title.size().h), &why, ink::SOFT);
    }
    fn hits(&self, el: &El, at: Point) -> bool {
        Rect::at(Point::default(), el.size()).contains(at)
    }
}
