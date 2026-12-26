//! A small black slab hanging from the Ask island, its commands a short list down it, each a little off the straight line as if laid by
//! hand. The one on the pick row is chosen; the wheel and the arrows move the list straight up and down, round and round, and the slab's
//! edge cuts off what has gone past it. The wheel is followed smoothly; an arrow is one wound-up step.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use fuse_contracts::{CommandEntry, ScreenEdge};
use fuse_ui::*;

use super::commands;
use super::controls::{Look, PaperButton, set_slip};
use crate::drawing::hand::SlipKind;
use crate::drawing::ink;
use crate::island::moves::{HIT, IN, REST, between};
use crate::island::notch;

/// The slab's height, its flat top included: about five rows. Its width is what its widest command needs, and never so much that it
/// would reach the round ends of the Ask island it hangs from.
pub const TALL: f64 = 160.0;
const MOST: f64 = 300.0;
const LEAST: f64 = 130.0;
/// The least distance from one command's row to the next; taller chips spread the rows to keep this much between them.
const PITCH: f64 = 32.0;
const BETWEEN: f64 = 5.0;
/// How many rows above and below the pick row show before they have faded out.
const SHOWING: f64 = 2.4;
/// How far a command's own offset takes it off the straight line, either way.
const WOBBLE: f64 = 8.0;
/// The widest a command may be and still lie whole on the slab, its offset, its shadow and the slab's sides included.
const WIDEST: f64 = MOST - 2.0 * (WOBBLE + 6.0);

/// One notch of the wheel is one command, and the fan never travels faster than one command in this time. A flick queues up to so many
/// commands ahead and glides there; a precision wheel's small steps move it a little at a time.
const FASTEST: Duration = Duration::from_millis(120);
const QUEUE: f64 = 6.0;
/// A slightly underdamped spring, so a stop settles with a small overshoot.
const STIFFNESS: f64 = 330.0;
const DAMPING: f64 = 28.0;
/// After the wheel has been quiet this long, a part-way turn finishes to the nearest command.
const QUIET: Duration = Duration::from_millis(140);
const STEP: Duration = Duration::from_millis(380);
const OPENING: Duration = Duration::from_millis(560);

struct Fan {
    commands: Vec<CommandEntry>,
    buttons: Vec<PaperButton>,
    /// How far down from the fan's flat top the island above it ends: its shoulders meet the island there.
    seam: f64,
    /// It stands on the island instead of hanging from it, as when the island is on the bottom edge.
    is_up: bool,
    wide: Cell<f64>,
    has_motion: Cell<bool>,
    /// Which command is on the pick row, counted in commands and still turning between them.
    turn: Cell<f64>,
    /// How far open: 0 folded at the hinge, 1 open.
    spread: Cell<f64>,
    /// Where the fan is going, in commands; part-way while a precision wheel is turning it.
    goal: Cell<f64>,
    speed: Cell<f64>,
    quiet_for: Cell<Duration>,
    is_following: Cell<bool>,
    /// An arrow's step, or the frames of the wheel's follow.
    turning: RefCell<Option<Timer>>,
    opening: RefCell<Option<Timer>>,
    /// Off, tests step the follow by hand.
    is_driven: Cell<bool>,
}

#[derive(Clone)]
pub struct AskFan {
    pub el: El,
}

impl AskFan {
    pub fn new(commands: Vec<CommandEntry>, seam: f64, is_up: bool, run: impl Fn(&CommandEntry) + 'static) -> Self {
        let run = Rc::new(run);
        let button = |command: &CommandEntry| {
            let (run, chosen) = (run.clone(), command.clone());
            let button = PaperButton::new(Look::Chip, &command.label, move || run(&chosen)).id(&commands::automation_id(&command.id));
            // Upright and straight, so a turning fan does not tilt its words.
            set_slip(&button.el, SlipKind::None);
            PaperButton { el: button.el.max_width(WIDEST) }
        };
        let buttons: Vec<_> = commands.iter().map(button).collect();
        let inside: Vec<_> = buttons.iter().map(|b| b.el.clone()).collect();
        let fan = Fan {
            commands,
            buttons,
            seam,
            is_up,
            wide: Cell::new(MOST),
            has_motion: Cell::new(true),
            turn: Cell::default(),
            spread: Cell::new(1.0),
            goal: Cell::default(),
            speed: Cell::default(),
            quiet_for: Cell::default(),
            is_following: Cell::default(),
            turning: RefCell::default(),
            opening: RefCell::default(),
            is_driven: Cell::new(true),
        };
        fan.mark(0.0);
        Self { el: El::new(fan).with(inside).height(TALL).ink(Some(ink::PAPER)).role(Role::Group).id("AskFan") }
    }
    fn fan(&self) -> &Fan {
        self.el.widget().expect("only made with one")
    }
    pub fn set_motion(&self, is_on: bool) {
        self.fan().has_motion.set(is_on);
    }
    /// The command the fan is turning to, which Enter runs.
    pub fn current(&self) -> Option<CommandEntry> {
        let fan = self.fan();
        (!fan.commands.is_empty()).then(|| fan.commands[fan.wrap(fan.goal.get())].clone())
    }

    fn set_turn(&self, turn: f64) {
        self.fan().turn.set(turn);
        self.el.invalidate_place();
    }
    fn set_spread(&self, spread: f64) {
        self.fan().spread.set(spread);
        self.el.invalidate_place();
        self.el.invalidate_paint();
    }

    /// Notches of the wheel, away from the user: down moves the list up and the next command onto the pick row.
    pub fn wheel(&self, by: f64) {
        let fan = self.fan();
        if by == 0.0 || fan.commands.len() < 2 {
            return;
        }
        let whole = fan.turn.get().round_ties_even();
        fan.goal.set((fan.goal.get() - by).clamp(whole - QUEUE, whole + QUEUE));
        fan.quiet_for.set(Duration::ZERO);
        if !fan.has_motion.get() {
            // Without motion only whole commands are shown: small steps add up until they make one.
            *fan.turning.borrow_mut() = None;
            self.set_turn(fan.goal.get().round_ties_even());
            fan.mark(fan.turn.get());
            return;
        }
        if fan.is_following.replace(true) {
            return;
        }
        // Takes over from an arrow's step where it is.
        fan.speed.set(0.0);
        let (me, before) = (self.el.weak(), Cell::new(Duration::ZERO));
        *fan.turning.borrow_mut() = fan.is_driven.get().then(|| {
            each_frame(move |time| {
                let Some(me) = me.get().map(|el| Self { el }) else { return false };
                me.follow(time - before.replace(time));
                me.fan().is_following.get()
            })
        });
    }

    /// One frame of the wheel's follow: a spring towards where the wheel has sent the fan, no faster than the limit.
    fn follow(&self, elapsed: Duration) {
        let fan = self.fan();
        if !fan.is_following.get() {
            return;
        }
        // A long stall is not let through as one big jump.
        let dt = elapsed.as_secs_f64().min(1.0 / 30.0);
        fan.quiet_for.set(fan.quiet_for.get() + elapsed);
        let is_quiet = fan.quiet_for.get() >= QUIET;
        if is_quiet {
            fan.goal.set(fan.goal.get().round_ties_even());
        }
        let (goal, now, fastest) = (fan.goal.get(), fan.turn.get(), 1.0 / FASTEST.as_secs_f64());
        let speed = fan.speed.get();
        let speed = (speed + (STIFFNESS * (goal - now) - DAMPING * speed) * dt).clamp(-fastest, fastest);
        let turn = now + speed * dt;
        let is_there = is_quiet && (goal - turn).abs() < 0.002 && speed.abs() < 0.02;
        fan.is_following.set(!is_there);
        fan.speed.set(if is_there { 0.0 } else { speed });
        self.set_turn(if is_there { goal } else { turn });
        fan.mark(fan.turn.get());
    }

    /// Moves by whole commands, one wound-up step: a positive count brings the next ones onto the pick row.
    pub fn rotate(&self, by: i32) {
        let fan = self.fan();
        if by == 0 || fan.commands.len() < 2 {
            return;
        }
        fan.is_following.set(false);
        let (from, to) = (fan.turn.get(), fan.goal.get().round_ties_even() + by as f64);
        fan.goal.set(to);
        fan.mark(to);
        if !fan.has_motion.get() {
            *fan.turning.borrow_mut() = None;
            self.set_turn(to);
            return;
        }
        // The three phases, as everything else on the island moves: back a little, past the mark, settled.
        let way = if to == from { 0.0 } else { (to - from).signum() };
        let me = self.el.weak();
        *fan.turning.borrow_mut() = Some(animate(STEP, move |t| {
            if let Some(me) = me.get().map(|el| Self { el }) {
                me.set_turn(phases(from, from - way * 0.14, to + way * 0.07, to, t));
            }
        }));
    }

    /// Unfolds from the hinge as the island makes its strong move, past open and back.
    pub fn open(&self) {
        let fan = self.fan();
        if !fan.has_motion.get() {
            *fan.opening.borrow_mut() = None;
            self.set_spread(1.0);
            return;
        }
        self.set_spread(0.0);
        let me = self.el.weak();
        *fan.opening.borrow_mut() = Some(animate(OPENING, move |t| {
            if let Some(me) = me.get().map(|el| Self { el }) {
                me.set_spread(phases(0.0, 0.0, 1.06, 1.0, t));
            }
        }));
    }
}

fn phases(from: f64, wind_up: f64, past: f64, to: f64, time: f64) -> f64 {
    between(&[(from, 0.0, None), (wind_up, 0.2, Some(IN)), (past, 0.62, Some(HIT)), (to, 1.0, Some(REST))], time)
}

/// Each command's own small offset from the straight line down the middle, and a hair up or down from its row, the same every time: the
/// list looks laid by hand and keeps its shape as it moves.
fn nudge(index: usize) -> (f64, f64) {
    let i = index as i64;
    (((i * 37 + 5) % 9 - 4) as f64 / 4.0 * WOBBLE, ((i * 53 + 17) % 5 - 2) as f64 * 0.8)
}

struct Laid {
    index: usize,
    place: Rect,
    /// How much of it shows, 0 to 1.
    seen: f64,
}

impl Fan {
    fn wrap(&self, turn: f64) -> usize {
        (turn.round_ties_even() as i64).rem_euclid(self.commands.len() as i64) as usize
    }
    /// How many rows below the pick row a command is, the short way round; negative is above.
    fn slot(&self, index: usize) -> f64 {
        let n = self.commands.len() as f64;
        let d = (index as f64 - self.turn.get()).rem_euclid(n);
        if d >= n / 2.0 { d - n } else { d }
    }
    /// Orange on the command nearest the pick row as the list moves, or on where a step is going.
    fn mark(&self, at: f64) {
        if !self.commands.is_empty() {
            let chosen = self.wrap(at);
            self.buttons.iter().enumerate().for_each(|(i, b)| b.set_selected(i == chosen));
        }
    }

    /// Where each command lies this frame: on its own straight path down the slab, upright, a row apart. Those far from the pick row
    /// fade, and the slab's edge cuts off whatever reaches past it.
    fn laid(&self) -> Vec<Laid> {
        let half = self.commands.len() as f64 / 2.0;
        let tallest = self.buttons.iter().fold(0.0, |most: f64, b| most.max(b.el.desired().h));
        let pitch = PITCH.max(tallest + BETWEEN);
        // In the middle of what shows below the island, two rows above it and two below.
        let pick = self.seam + (TALL - self.seam) / 2.0;
        let open = self.spread.get().clamp(0.0, 1.0);
        let lay = |(index, button): (usize, &PaperButton)| {
            let slot = self.slot(index);
            // Faded as it nears the ends of the list's reach, and where the list wraps round.
            let seen = ((SHOWING - slot.abs()) / 0.6).clamp(0.0, 1.0) * ((half - slot.abs()) * 2.0).clamp(0.0, 1.0) * open;
            let (size, (x, y)) = (button.el.desired(), nudge(index));
            // Opening, the rows come down out of the island.
            let down = self.seam + (pick + if self.is_up { -slot } else { slot } * pitch + y - self.seam) * open;
            let down = if self.is_up { TALL - down } else { down };
            let place = rect(self.wide.get() / 2.0 + x - size.w / 2.0, down - size.h / 2.0, size.w, size.h);
            (seen > 0.0).then_some(Laid { index, place, seen })
        };
        self.buttons.iter().enumerate().filter_map(lay).collect()
    }

    /// How far down the slab reaches this frame: opening, it comes down out of the island, a little past and back.
    fn drawn(&self) -> f64 {
        self.seam + (TALL - self.seam) * self.spread.get().clamp(0.0, 1.1)
    }
    fn slab(&self) -> Size {
        Size::new(self.wide.get(), (self.drawn() - self.seam).max(1.0))
    }
    /// The slab's black below the island's edge, its shoulders included, in the fan's own units.
    fn outline(&self) -> Path {
        let place = if self.is_up { Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, TALL - self.seam) } else { Matrix::shift(0.0, self.seam) };
        notch::outline(self.slab(), ScreenEdge::Top).transformed(place)
    }
    /// What of the list shows: the slab below the island's edge, a hair in from its sides and bottom.
    fn window(&self) -> Path {
        let shows = (self.drawn().min(TALL) - self.seam - 2.0).max(0.0);
        let top = if self.is_up { TALL - self.seam - 1.0 - shows } else { self.seam + 1.0 };
        self.outline().shared(&Path::rect(rect(1.0, top, self.wide.get() - 2.0, shows)))
    }
}

fn is_inside(window: &Path, r: Rect) -> bool {
    [pt(r.x, r.y), pt(r.right(), r.y), pt(r.x, r.bottom()), pt(r.right(), r.bottom())].into_iter().all(|p| window.contains(p))
}

impl Widget for Fan {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn measure(&self, _: &El, _: Size) -> Size {
        let widest = self.buttons.iter().fold(0.0, |most: f64, b| most.max(b.el.measure(Size::new(WIDEST, f64::INFINITY)).w));
        self.wide.set((widest.ceil() + 2.0 * (WOBBLE + 6.0)).clamp(LEAST, MOST));
        Size::new(self.wide.get(), TALL)
    }
    fn arrange(&self, _: &El, _: Size) {
        let (laid, window) = (self.laid(), self.window());
        for (i, PaperButton { el }) in self.buttons.iter().enumerate() {
            let Some(spot) = laid.iter().find(|l| l.index == i) else {
                el.set_visibility(Visibility::Hidden);
                el.arrange(Rect::at(pt(self.wide.get() / 2.0, 0.0), el.desired()));
                continue;
            };
            el.arrange(spot.place);
            el.set_opacity(spot.seen);
            // Clicked only where it is plainly shown: mostly faded or mostly cut off by the outline, it is out of reach.
            let can_hit = spot.seen > 0.5 && window.contains(spot.place.center());
            el.set_hit(if can_hit { HitTest::All } else { HitTest::Nothing });
            let is_whole = is_inside(&window, spot.place);
            el.set_cut((!is_whole).then(|| window.transformed(Matrix::shift(-spot.place.x, -spot.place.y))));
            el.set_visibility(Visibility::Visible);
        }
    }
    fn paint(&self, _: &El, canvas: &mut Canvas) {
        if self.spread.get() <= 0.0 {
            return;
        }
        let way = if self.is_up { Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, TALL) } else { Matrix::IDENTITY };
        canvas.with_transform(way, |canvas| {
            // The flat top lies under the island; below its edge the slab and its shoulders are one outline with it.
            canvas.fill_rect(rect(0.0, 0.0, self.wide.get(), self.seam + 0.5), ink::IRON);
            canvas.with_transform(Matrix::shift(0.0, self.seam), |canvas| {
                canvas.fill(&notch::outline(self.slab(), ScreenEdge::Top), ink::IRON);
                // The rim on the sides and bottom only, as the island's.
                canvas.stroke(&notch::rim(self.slab(), ScreenEdge::Top), &pen(ink::RIM, 1.0));
            });
        });
    }
    fn hits(&self, _: &El, at: Point) -> bool {
        let flat = rect(0.0, if self.is_up { TALL - self.seam } else { 0.0 }, self.wide.get(), self.seam);
        flat.contains(at) || self.outline().contains(at)
    }
}

#[cfg(test)]
mod tests;
