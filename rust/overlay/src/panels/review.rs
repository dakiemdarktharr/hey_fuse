//! The notebook with flaws, colours and layouts. It grows part by part for many seconds while the user is already working in it, so an
//! update only adds: every piece that is still true stays the same element in the same place, with its focus, hover and press.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use fuse_contracts::{DesignFlaw, DesignReview, LayoutIdea, ObjectionReply, Palette};
use fuse_ui::*;

use super::controls::{BAR, Look, PaperButton, note, set_text, text};
use super::eyes::EyesButton;
use super::factory::with_footer;
use super::flaw::{FlawRow, Told, bare};
use super::objection::ObjectionBox;
use super::palette::{LayoutCard, paint_strip};
use super::view::{Act, PanelView};
use super::words;
use crate::drawing::fresh_eyes::FreshView;
use crate::drawing::hand::SlipKind;
use crate::drawing::ink;
use crate::sounds::UiMoment;

/// A flaw with the number it has in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownFlaw {
    pub number: usize,
    pub flaw: DesignFlaw,
}

/// What the review asks of whoever shows it.
pub struct Asks {
    /// The flaws the user left ticked.
    pub fix: Box<dyn Fn(Vec<DesignFlaw>)>,
    pub use_layout: Box<dyn Fn(LayoutIdea)>,
    /// Copies a colour's code and gives what its swatch says for a moment.
    pub copy: Rc<dyn Fn(&str) -> String>,
    /// The flaws whose places should be marked on the screen: the one pointed at, else all that will be fixed, and none when another tab
    /// is open.
    pub flaws_shown: Box<dyn Fn(Vec<ShownFlaw>)>,
    /// Shows the reviewed area another way; gives what went wrong.
    pub look: Box<dyn Fn(FreshView) -> Option<String>>,
    /// Opens the reviewed area as an editable rebuild with the flaws pinned on it. None when Fuse cannot rebuild.
    pub rebuild: Option<Act>,
    /// The user sent this from the box under the flaws. None: there is no such box.
    pub objected: Option<Rc<dyn Fn(String)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Flaws,
    Colors,
    Layouts,
}
const TABS: [Tab; 3] = [Tab::Flaws, Tab::Colors, Tab::Layouts];

pub struct ReviewPanel {
    me: Weak<Self>,
    pub panel: Rc<PanelView>,
    pub objections: Rc<ObjectionBox>,
    asks: Asks,
    /// Each tab's button and what it shows, as in [`TABS`].
    tabs: [(PaperButton, El); 3],
    selected: Cell<Option<Tab>>,
    bar: El,
    body: El,
    eyes: EyesButton,
    no_flaws: El,
    flaw_list: El,
    flaw_rows: El,
    fix: PaperButton,
    strips: El,
    cards: El,
    why: El,
    use_layout: PaperButton,
    chosen: RefCell<Option<LayoutCard>>,
    error: El,
    error_text: El,
    review: RefCell<DesignReview>,
}

impl ReviewPanel {
    pub fn new(review: DesignReview, asks: Asks, close: Act) -> Rc<Self> {
        let made = Rc::new_cyclic(|me: &Weak<Self>| Self::build(me, asks, close));
        let has_flaws = !review.flaws.is_empty();
        made.fill(review);
        // Nothing to fix: start with what there is.
        let first = [Tab::Layouts, Tab::Colors].into_iter().find(|t| !has_flaws && made.is_there(*t));
        made.select(first.unwrap_or(Tab::Flaws));
        made
    }

    fn build(me: &Weak<Self>, asks: Asks, close: Act) -> Self {
        let on = |act: fn(&Self)| {
            let me = me.clone();
            move || {
                if let Some(me) = me.upgrade() {
                    act(&me);
                }
            }
        };
        // Always the list on the paper, never the one that was there when the button was made.
        let fix = PaperButton::new(Look::Main, "", on(|me| (me.asks.fix)(me.included().map(|r| r.flaw()).collect()))).id("Fix");
        let fix = fix.margin(0.0, 0.0, 14.0, 0.0);
        // Beside Fix, quieter: Fuse fixing it is the first offer, the user fixing it by hand the second. Never more than these two.
        let rebuild = || {
            let rebuild = asks.rebuild.clone()?;
            Some(PaperButton::new(Look::Quiet, words::get("ReviewRebuild"), move || rebuild()).id("Rebuild"))
        };
        let actions = [fix.el.clone()].into_iter().chain(rebuild().map(|b| b.down(Place::Center).el));
        let actions = wrap(Size::default(), actions).margin(edges(0.0, 12.0, 0.0, 0.0));
        let flaw_rows = column(0.0, []);
        let (objected, keeper) = (asks.objected.clone(), me.clone());
        let send = move |text| {
            if let Some(objected) = &objected {
                objected(text);
            }
        };
        let objections = ObjectionBox::new(send, move |number| {
            if let Some(me) = keeper.upgrade() {
                me.keep(number);
            }
        });
        objections.el.show(asks.objected.is_some());
        let flaw_list = column(0.0, [with_footer(flaw_rows.clone(), actions, 0.0), objections.el.clone()]);
        // With nothing to fix, the rebuild is still there to try things by hand.
        let alone = rebuild().map(|b| b.margin(0.0, 12.0, 0.0, 0.0).el);
        let no_flaws = column(0.0, [note(words::get("NoFlaws"))].into_iter().chain(alone));

        let strips = column(0.0, []);
        let hint = note(words::get("CopyHint")).margin(edges(0.0, 0.0, 0.0, 4.0));

        // Three columns from the first card on, or it would shrink under the pointer when the second arrives. Room for the bar is kept from
        // the start too, so the cards stay as wide when it appears.
        let cards = uniform(3, []);
        let use_layout = PaperButton::new(
            Look::Main,
            words::get("UseLayout"),
            on(|me| {
                let chosen = me.chosen.borrow().clone();
                if let Some(card) = chosen {
                    (me.asks.use_layout)(card.idea().clone());
                }
            }),
        )
        .id("UseLayout");
        let why = text("", SlipKind::Wide, 12.5).margin(edges(0.0, 6.0, 0.0, 10.0));
        let first_row = El::new(FirstRow { cards: cards.clone() }).with([scroll(BAR, padded(edges(8.0, 8.0, 14.0, 0.0), cards.clone()))]);
        let layouts = column(0.0, [first_row.margin(edges(-8.0, -8.0, -14.0, 0.0)), why.clone(), use_layout.el.clone()]);

        let contents = [column(0.0, [no_flaws.clone(), flaw_list.clone()]), column(0.0, [hint, strips.clone()]), layouts];
        let mut contents = contents.into_iter();
        let tabs = TABS.map(|tab| {
            let (name, me) = (format!("Tab{tab:?}"), me.clone());
            let button = PaperButton::new(Look::Tab, words::get(&name), move || {
                if let Some(me) = me.upgrade() {
                    me.select(tab);
                }
            });
            (button.id(&name), contents.next().expect("one for each"))
        });
        // Tia sits on the island at the left of this row; the tabs start beside her, the close button is at the right.
        let bar = row(0.0, []).margin(edges(42.0, 0.0, 0.0, 0.0)).place(Place::Start, Place::Center);
        let on_key = me.clone();
        let bar = bar.on_first(move |_, event| match (event, on_key.upgrade()) {
            (Event::KeyDown { key, .. }, Some(me)) => me.move_tab(*key),
            _ => false,
        });
        let eyes = EyesButton::new();
        let eyes = EyesButton { el: eyes.el.across(Place::End).id("FreshEyes") };
        let on_look = me.clone();
        eyes.on_change(move |view| {
            if let Some(me) = on_look.upgrade() {
                me.look(view);
            }
        });
        let error_text = text("", SlipKind::None, 13.5).ink(Some(ink::PAPER)).role(Role::Status);
        let error = card(Some(ink::CAP.into()), None, 10.0, edges(14.0, 10.0, 14.0, 10.0), error_text.clone());
        let error = error.margin(edges(0.0, 14.0, 0.0, 0.0));
        error.show(false);
        let top = layers([bar.clone(), eyes.el.clone()]).height(30.0).margin(edges(0.0, 0.0, 30.0, 10.0));
        let body = column(0.0, []);
        let below = column(0.0, [body.clone(), error.clone()]).margin(edges(10.0, 0.0, 6.0, 0.0));
        let room = edges(12.0, 9.0, 16.0, 16.0);
        let mut panel = PanelView::padded(words::get("Review"), column(0.0, [top, below]), Some(close), true, room).width(450.0);
        panel.opening = UiMoment::ReviewOpened;
        Self {
            me: me.clone(),
            panel: Rc::new(panel),
            objections,
            asks,
            tabs,
            selected: Cell::default(),
            bar,
            body,
            eyes,
            no_flaws,
            flaw_list,
            flaw_rows,
            fix,
            strips,
            cards,
            why,
            use_layout,
            chosen: RefCell::default(),
            error,
            error_text,
            review: RefCell::default(),
        }
    }

    pub fn update(&self, review: DesignReview) {
        self.panel.keep_slips();
        // A flaw that only gains its why, a moment later, is the same flaw: nothing to read again before Fix.
        let bares = |r: &DesignReview| r.flaws.iter().map(bare).collect::<Vec<_>>();
        let has_new_flaws = bares(&self.review.borrow()) != bares(&review);
        let chosen = self.chosen.borrow().clone();
        self.fill(review);
        // Fix and Use are the user's only word on what they act on.
        if has_new_flaws {
            self.fix.pause();
        }
        if chosen.is_some() && chosen != *self.chosen.borrow() {
            self.use_layout.pause();
        }
        if !self.selected.get().is_some_and(|t| self.is_there(t)) {
            self.select(Tab::Flaws);
        } else if has_new_flaws {
            self.show_boxes();
        }
    }

    /// What went wrong after the review was shown, on the same paper so that the review stays usable.
    pub fn tell(&self, error: &str) {
        self.panel.keep_slips();
        set_text(&self.error_text, error);
        self.error.show(true);
        let shown = self.error.weak();
        later(move || {
            if let Some(shown) = shown.get()
                && let Some(host) = shown.host()
            {
                host.lay_out();
                shown.scroll_into_view();
            }
        });
    }
    /// What was asked for failed: said in the review, and nothing waits for it any more.
    pub fn fail(&self, error: &str) {
        self.objections.give_up();
        self.tell(error);
    }
    /// Fuse started or stopped working while the review is open: the objection box says so only while an answer may still come.
    pub fn working(&self, is_on: bool) {
        self.panel.keep_slips();
        self.objections.working(is_on);
    }
    /// Fuse's answer to an objection: the flaws it agrees may stay are kept, out of Fix from now on.
    pub fn answer(&self, reply: &ObjectionReply) {
        self.panel.keep_slips();
        reply.kept.iter().filter_map(|n| usize::try_from(*n).ok()).for_each(|n| self.keep(n));
        self.objections.answer(reply);
    }
    /// Numbered from 1 in the review's order; a number with no flaw is left alone.
    fn keep(&self, number: usize) {
        if let Some(row) = self.rows().find(|r| r.number() == number) {
            row.keep();
        }
    }

    fn rows(&self) -> impl Iterator<Item = FlawRow> + use<> {
        self.flaw_rows.children().to_vec().into_iter().filter_map(|e| FlawRow::of(&e))
    }
    fn included(&self) -> impl Iterator<Item = FlawRow> + use<> {
        self.rows().filter(FlawRow::is_included)
    }

    fn tab(&self, tab: Tab) -> &(PaperButton, El) {
        &self.tabs[tab as usize]
    }
    fn is_there(&self, tab: Tab) -> bool {
        self.bar.children().contains(&self.tab(tab).0.el)
    }
    fn select(&self, tab: Tab) {
        if self.selected.replace(Some(tab)) == Some(tab) {
            return;
        }
        for t in TABS {
            let (button, _) = self.tab(t);
            button.set_selected(t == tab);
            button.el.set_tab_stop(t == tab);
        }
        self.panel.new_slips();
        self.body.set_children([self.tab(tab).1.clone()]);
        self.show_boxes();
    }
    fn move_tab(&self, key: Key) -> bool {
        let all = self.bar.children();
        let now = self.selected.get().and_then(|t| all.iter().position(|e| *e == self.tab(t).0.el));
        let Some(now) = now else { return false };
        let to = match key {
            Key::RIGHT => (now + 1) % all.len(),
            Key::LEFT => (now + all.len() - 1) % all.len(),
            Key::HOME => 0,
            Key::END => all.len() - 1,
            _ => return false,
        };
        if let Some(tab) = TABS.into_iter().find(|t| self.tab(*t).0.el == all[to]) {
            self.select(tab);
        }
        all[to].focus();
        true
    }

    fn look(&self, view: FreshView) {
        if let Some(error) = (self.asks.look)(view) {
            self.tell(&error);
            self.eyes.set_view(FreshView::Normal);
            return;
        }
        self.show_boxes();
    }
    /// Boxes would point at the wrong places on a picture that is mirrored or small.
    fn show_boxes(&self) {
        let mut shown = vec![];
        if self.selected.get() == Some(Tab::Flaws) && self.eyes.view() == FreshView::Normal {
            shown = self.rows().find(FlawRow::is_active).map_or_else(|| self.included().collect(), |r| vec![r]);
        }
        (self.asks.flaws_shown)(shown.iter().map(|r| ShownFlaw { number: r.number(), flaw: r.flaw() }).collect());
    }

    /// Counts only the flaws still ticked, and goes away when none is.
    fn count_fix(&self) {
        let count = self.included().count();
        if count == 0 {
            self.leave_if_focused(&self.fix.el);
        }
        self.fix.el.show(count > 0);
        let text = if count == 1 { words::get("FixOne").to_owned() } else { words::fill("FixMany", &[&count]) };
        self.fix.set_text(&text);
        self.fix.el.set_name(&text);
    }

    fn all_cards(&self) -> Vec<LayoutCard> {
        self.cards.children().iter().filter_map(LayoutCard::of).collect()
    }
    fn choose(&self, card: &LayoutCard) {
        *self.chosen.borrow_mut() = Some(card.clone());
        self.all_cards().iter().for_each(|c| c.set_chosen(c == card));
        set_text(&self.why, &card.idea().why);
    }

    fn new_row(&self, number: usize, flaw: &DesignFlaw) -> El {
        let on = |act: fn(&Self)| -> Act {
            let me = self.me.clone();
            Rc::new(move || {
                if let Some(me) = me.upgrade() {
                    act(&me);
                }
            })
        };
        let row = FlawRow::new(number, flaw);
        let (me, own) = (self.me.clone(), row.el.weak());
        row.tells(Told {
            skip_changed: on(|me| {
                me.panel.keep_slips();
                me.count_fix();
                me.show_boxes();
            }),
            active_changed: on(Self::show_boxes),
            pinned: Rc::new(move || {
                if let Some(me) = me.upgrade() {
                    me.rows().filter(|r| Some(&r.el) != own.get().as_ref()).for_each(|r| r.unpin());
                }
            }),
        })
        .el
    }

    fn fill(&self, review: DesignReview) {
        let old = self.review.replace(review.clone());
        // A row is its number and its flaw.
        let numbered = |r: &DesignReview| r.flaws.iter().map(bare).enumerate().collect::<Vec<_>>();
        self.sync(&self.flaw_rows, &numbered(&old), &numbered(&review), |i, _| self.new_row(i + 1, &review.flaws[i]));
        for (row, flaw) in self.rows().zip(&review.flaws) {
            row.explain(flaw);
        }
        let has_flaws = !review.flaws.is_empty();
        self.no_flaws.show(!has_flaws);
        self.flaw_list.show(has_flaws);
        self.count_fix();

        let painted = |r: &DesignReview| r.palettes.iter().filter(|p| !p.colors.is_empty()).cloned().collect::<Vec<Palette>>();
        self.sync(&self.strips, &painted(&old), &painted(&review), |i, palette| {
            paint_strip(palette, &self.asks.copy).margin(edges(0.0, 10.0, 0.0, 0.0)).id(&format!("Palette{}", i + 1))
        });

        let place = self.chosen.borrow().as_ref().and_then(|c| self.all_cards().iter().position(|e| e == c)).unwrap_or(0);
        self.sync(&self.cards, &old.ideas, &review.ideas, |i, idea| {
            let me = self.me.clone();
            let card = LayoutCard::new(idea, i + 1, move |card| {
                if let Some(me) = me.upgrade() {
                    me.choose(card);
                }
            });
            card.el.margin(edges(5.0, 5.0, 5.0, 8.0))
        });
        let cards = self.all_cards();
        let is_still_there = self.chosen.borrow().as_ref().is_some_and(|c| cards.contains(c));
        match cards.get(place.min(cards.len().saturating_sub(1))) {
            Some(card) if !is_still_there => self.choose(card),
            None => *self.chosen.borrow_mut() = None,
            _ => {}
        }

        self.offer(Tab::Flaws, true);
        self.offer(Tab::Colors, !self.strips.children().is_empty());
        self.offer(Tab::Layouts, !cards.is_empty());
    }

    /// A new tab goes after the ones already there, so none of them slides from under the pointer.
    fn offer(&self, tab: Tab, is_offered: bool) {
        let button = &self.tab(tab).0.el;
        match (is_offered, self.is_there(tab)) {
            (true, false) => {
                button.set_margin(edges(if self.bar.children().is_empty() { 0.0 } else { 2.0 }, 0.0, 0.0, 0.0));
                self.bar.add(button.clone());
            }
            (false, true) => {
                self.leave_if_focused(button);
                self.bar.remove(button);
            }
            _ => {}
        }
    }

    /// Makes the elements show the new items, touching only those whose item is gone or new.
    fn sync<T: PartialEq>(&self, holder: &El, old: &[T], now: &[T], make: impl Fn(usize, &T) -> El) {
        let mut shown: Vec<&T> = old.iter().collect();
        let remove = |shown: &mut Vec<&T>, at: usize| {
            let gone = holder.children()[at].clone();
            self.leave_if_focused(&gone);
            holder.remove(&gone);
            shown.remove(at);
        };
        for (i, item) in now.iter().enumerate() {
            while shown.get(i).is_some_and(|s| !now[i..].contains(s)) {
                remove(&mut shown, i);
            }
            if shown.get(i) != Some(&item) {
                shown.insert(i, item);
                holder.insert(i, make(i, item));
            }
        }
        while shown.len() > now.len() {
            remove(&mut shown, now.len());
        }
    }

    /// An element that disappears with the keyboard would leave it nowhere.
    fn leave_if_focused(&self, el: &El) {
        if el.has_focus_inside() {
            self.panel.el.focus();
        }
    }
}

/// As tall as one row of cards. A fourth layout is reached by scrolling: a second row would push the button from under the pointer.
struct FirstRow {
    cards: El,
}

impl Widget for FirstRow {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, el: &El, room: Size) -> Size {
        let scroll = &el.children()[0];
        let rows = self.cards.children().len().div_ceil(3).max(1) as f64;
        let all = scroll.measure(Size::new(room.w, f64::INFINITY));
        scroll.measure(Size::new(room.w, (all.h - 8.0) / rows + 8.0))
    }
}

#[cfg(test)]
mod tests;
