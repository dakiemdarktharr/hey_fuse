//! Tia, 64 units wide, with room around her for hops and stretches.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use fuse_contracts::MascotMood;
use fuse_ui::*;

use super::art::{Group, Part};
use super::rig::{self, Pose, RigFrame, TiaMotion};
use super::{ink, smudge, svg};

/// Her shapes for one mood, in a 96 x 96 box. The tail is drawn first; head and tail move separately.
struct TiaArt {
    tail: Group,
    head: Group,
    /// Where the head is joined, so it bends from there.
    head_origin: Point,
}

const BOX: f64 = 96.0;
const TAIL_ORIGIN: Point = pt(48.0, 66.0);
/// The end of her longest flame in the pointing pose, outline included.
const POINTING_TIP: Point = pt(82.2, 3.8);

fn source(mood: MascotMood) -> Option<&'static str> {
    macro_rules! tia {
        ($name:literal) => {
            Some(include_str!(concat!("../../../../design/mascots/tia/", $name, ".svg")))
        };
    }
    match mood {
        MascotMood::Hidden => None,
        MascotMood::Idle => tia!("idle"),
        MascotMood::Listening => tia!("listening"),
        MascotMood::Thinking => tia!("thinking"),
        MascotMood::Talking => tia!("talking"),
        MascotMood::Pointing => tia!("pointing"),
        MascotMood::Happy => tia!("happy"),
        MascotMood::Confused => tia!("confused"),
        MascotMood::Wink => tia!("wink"),
        MascotMood::Surprised => tia!("surprised"),
    }
}

impl TiaArt {
    fn load(mood: MascotMood) -> Option<Self> {
        let (drawing, _) = svg::parse(source(mood)?, Some(recolor)).expect("Tia's own drawings are tested");
        // The cord is three paths on the top level; everything on the head sits in one group.
        let (head, tail): (Vec<_>, Vec<_>) =
            drawing.parts.into_iter().partition(|p| matches!(p, Part::Group(g) if g.groups().next().is_some()));
        let Some(Part::Group(head)) = head.into_iter().next() else { panic!("Tia's own drawings are tested") };
        let head_origin = match mood {
            MascotMood::Thinking => pt(56.0, 72.0),
            MascotMood::Pointing => pt(62.0, 71.0),
            MascotMood::Confused => pt(38.0, 85.0),
            MascotMood::Happy => pt(50.0, 74.0),
            _ => pt(54.0, 72.0),
        };
        Some(Self { tail: Group { parts: tail, ..Default::default() }, head, head_origin })
    }
}

/// Her resting face, this large, with its corner here. For places where she only stands beside words.
pub fn draw_idle(canvas: &mut Canvas, corner: Point, size: f64) {
    thread_local!(static IDLE: TiaArt = TiaArt::load(MascotMood::Idle).expect("she has a resting face"));
    let place = Matrix::scale(size / BOX, size / BOX).then(Matrix::shift(corner.x, corner.y));
    canvas.with_transform(place, |canvas| {
        IDLE.with(|tia| {
            tia.tail.draw(canvas);
            tia.head.draw(canvas);
        })
    });
}

fn recolor(color: Color) -> Color {
    match (color.r, color.g, color.b) {
        (0x43, 0x16, 0x0A) | (0xB4, 0x55, 0x2A) => ink::IRON,
        (0xFF, 0x74, 0x17) => ink::ORANGE,
        (0xFF, 0xC9, 0x3C) => ink::FLAME_CORE,
        (0xF3, 0xE9, 0xDC) => ink::PAPER,
        _ => color,
    }
}

/// Which way Tia points. Her drawing points up and to the right; the others are that drawing turned or mirrored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointDirection {
    #[default]
    UpRight,
    UpLeft,
    DownRight,
    DownLeft,
}

/// The part that counts as Tia for placement and dragging, inside the larger view.
pub const BODY: Size = Size::new(76.0, 74.0);
/// Room for the highest hop and the widest splat.
pub const ROOM: Edges = edges(24.0, 48.0, 24.0, 14.0);
pub const VIEW: Size = Size::new(BODY.w + ROOM.left + ROOM.right, BODY.h + ROOM.top + ROOM.bottom);

const ART_SIZE: f64 = 64.0;
const ART_AT: Point = pt(5.0, 9.0);
const TO_ART: f64 = ART_SIZE / BOX;
const REST_AFTER: Duration = Duration::from_secs(12);

pub struct Tia {
    art: RefCell<Option<Rc<TiaArt>>>,
    frame: Cell<RigFrame>,
    mood: Cell<MascotMood>,
    motion: Cell<TiaMotion>,
    direction: Cell<PointDirection>,
    is_motion_on: Cell<bool>,
    last_frame: Cell<Duration>,
    frames: RefCell<Option<Timer>>,
}

/// Hidden until a mood is shown.
pub fn tia() -> El {
    El::new(Tia {
        art: RefCell::default(),
        frame: Cell::new(RigFrame::REST),
        mood: Cell::new(MascotMood::Hidden),
        motion: Cell::default(),
        direction: Cell::default(),
        is_motion_on: Cell::new(true),
        last_frame: Cell::default(),
        frames: RefCell::default(),
    })
    .width(VIEW.w)
    .height(VIEW.h)
}

impl Tia {
    pub fn mood(&self) -> MascotMood {
        self.mood.get()
    }
    pub fn motion(&self) -> TiaMotion {
        self.motion.get()
    }
    pub fn direction(&self) -> PointDirection {
        self.direction.get()
    }
    /// True while frames are being drawn. False means Tia costs nothing.
    pub fn is_moving(&self) -> bool {
        self.frames.borrow().is_some()
    }
    pub fn set_motion_on(&self, el: &El, is_on: bool) {
        // Turned off or on in Windows while she is in sight: at once, not at her next mood.
        if self.is_motion_on.replace(is_on) != is_on && self.mood.get() != MascotMood::Hidden {
            self.play(el, rig::motion_for(self.mood.get()));
        }
    }

    pub fn show(&self, el: &El, mood: MascotMood, direction: PointDirection) {
        if mood == MascotMood::Hidden {
            self.stop();
            self.mood.set(mood);
            self.motion.set(TiaMotion::Still);
            return;
        }
        if mood == self.mood.get() && direction == self.direction.get() {
            return;
        }
        if mood != self.mood.get() {
            *self.art.borrow_mut() = TiaArt::load(mood).map(Rc::new);
        }
        self.mood.set(mood);
        self.direction.set(direction);
        self.play(el, rig::motion_for(mood));
    }

    /// Leaning while being dragged.
    pub fn lean(&self, el: &El, units: f64) {
        self.stop();
        self.motion.set(TiaMotion::Still);
        if self.is_motion_on.get() {
            let actor = Pose { angle: (units / 6.0).clamp(-18.0, 18.0), scale_x: 0.9, scale_y: 1.1, ..Pose::REST };
            self.draw(el, RigFrame { actor, tail_angle: (-units / 5.0).clamp(-22.0, 22.0), ..RigFrame::REST });
        }
    }

    pub fn play(&self, el: &El, motion: TiaMotion) {
        if self.art.borrow().is_none() {
            return;
        }
        let motion = if self.is_motion_on.get() { motion } else { TiaMotion::Still };
        self.motion.set(motion);
        self.last_frame.set(Duration::ZERO);
        self.draw(el, rig::frame(motion, Duration::ZERO));
        if motion == TiaMotion::Still {
            return self.stop();
        }
        let weak = el.weak();
        *self.frames.borrow_mut() = Some(each_frame(move |time| {
            if let Some(el) = weak.get()
                && let Some(tia) = el.widget::<Self>()
            {
                tia.step(&el, time);
                return true;
            }
            false
        }));
    }

    /// Draws one moment of a motion without playing it.
    pub fn seek(&self, el: &El, motion: TiaMotion, time: Duration) {
        self.stop();
        self.motion.set(motion);
        self.draw(el, rig::frame(motion, time));
    }

    pub fn stop(&self) {
        *self.frames.borrow_mut() = None;
    }

    fn step(&self, el: &El, now: Duration) {
        let motion = self.motion.get();
        let loops = rig::loops(motion);
        // Slow loops do not need every screen refresh.
        if loops && now.saturating_sub(self.last_frame.get()) < Duration::from_millis(30) {
            return;
        }
        self.last_frame.set(now);
        if !loops && now >= rig::duration(motion) {
            // Pointing then holds still, so the tip stays on its target.
            match self.mood.get() {
                MascotMood::Pointing => self.rest(el),
                MascotMood::Thinking => self.play(el, TiaMotion::Thinking),
                MascotMood::Talking => self.play(el, TiaMotion::Talk),
                _ => self.play(el, TiaMotion::Idle),
            }
        } else if matches!(motion, TiaMotion::Idle | TiaMotion::Talk) && now >= REST_AFTER {
            // After a few breaths she stands still: a screen that never changes should cost nothing.
            self.rest(el);
        } else {
            self.draw(el, rig::frame(motion, now));
        }
    }

    fn rest(&self, el: &El) {
        self.stop();
        self.motion.set(TiaMotion::Still);
        self.draw(el, RigFrame::REST);
    }

    fn draw(&self, el: &El, frame: RigFrame) {
        self.frame.set(frame);
        el.invalidate_paint();
    }

    fn paint_figure(&self, art: &TiaArt, canvas: &mut Canvas) {
        let frame = self.frame.get();
        canvas.with_transform(self.turned(frame), |canvas| {
            canvas.with_transform(Matrix::turn_at(frame.tail_angle, TAIL_ORIGIN), |canvas| {
                let (cord, rest) = art.tail.parts.split_last().expect("Tia's own drawings are tested");
                rest.iter().for_each(|p| paint(p, canvas));
                // The stripes on the cord run while she thinks.
                if let Part::Group(g) = cord
                    && let Some((shape, pen)) = g.shape().and_then(|s| s.pen.clone().map(|p| (s, p)))
                {
                    let offset = frame.cord_offset / pen.width;
                    canvas.stroke(&shape.path, &pen.offset(offset));
                }
            });
            canvas.with_transform(posed(frame.head, art.head_origin), |canvas| {
                let count = art.head.parts.len();
                for (i, part) in art.head.parts.iter().enumerate() {
                    let Part::Group(g) = part else { continue };
                    let is_mouth = self.mood.get() == MascotMood::Talking && i + 1 == count;
                    let mouth = if is_mouth { Matrix::scale_at(1.0, frame.mouth, pt(54.0, 61.5)) } else { Matrix::IDENTITY };
                    if g.shape().is_some_and(|s| s.fill == Some(ink::FLAME_CORE)) {
                        let scale = canvas.scale() * TO_ART;
                        smudge::SMALL.draw(canvas, &format!("tia {:?}", self.mood.get()), g.bounds(), scale, |c| g.draw(c));
                    } else {
                        canvas.with_transform(mouth, |c| g.draw(c));
                    }
                }
            });
        });
    }
    /// From her own box to the view.
    fn turned(&self, frame: RigFrame) -> Matrix {
        let turn = if self.mood.get() == MascotMood::Pointing { turn(self.direction.get()) } else { Matrix::IDENTITY };
        turn.then(Matrix::scale(TO_ART, TO_ART))
            .then(posed(frame.actor, pt(ART_SIZE / 2.0, ART_SIZE * 0.85)))
            .then(Matrix::shift(ROOM.left + ART_AT.x, ROOM.top + ART_AT.y))
    }
}

fn paint(part: &Part, canvas: &mut Canvas) {
    match part {
        Part::Group(g) => g.draw(canvas),
        Part::Shape(s) => s.draw(canvas),
    }
}

fn posed(p: Pose, origin: Point) -> Matrix {
    Matrix::scale_at(p.scale_x, p.scale_y, origin).then(Matrix::turn_at(p.angle, origin)).then(Matrix::shift(p.x, p.y))
}

/// Within the 96-unit box, so her body never leaves its place.
fn turn(direction: PointDirection) -> Matrix {
    let middle = pt(BOX / 2.0, BOX / 2.0);
    let mut m = Matrix::IDENTITY;
    if matches!(direction, PointDirection::DownRight | PointDirection::DownLeft) {
        m = m.then(Matrix::turn_at(90.0, middle));
    }
    if matches!(direction, PointDirection::UpLeft | PointDirection::DownLeft) {
        m = m.then(Matrix::scale_at(-1.0, 1.0, middle));
    }
    m
}

/// Where the pointing tip lands, measured from the body's top left corner.
pub fn tip_offset(direction: PointDirection) -> Point {
    ART_AT + turn(direction).apply(POINTING_TIP) * TO_ART
}

/// The loose end of her cord in this mood, measured from the body's top left corner: where the guide's brush cord comes out.
pub fn cord_end(mood: MascotMood) -> Point {
    let mood = if mood == MascotMood::Hidden { MascotMood::Idle } else { mood };
    let art = TiaArt::load(mood).expect("every mood but hidden has a drawing");
    let Some(Part::Group(cord)) = art.tail.parts.last() else { return ART_AT };
    let end = cord.shape().map_or(Point::default(), |s| s.path.at_length(s.path.length()).0);
    ART_AT + end * TO_ART
}

impl Widget for Tia {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn paint(&self, _: &El, canvas: &mut Canvas) {
        canvas.fill_ellipse(pt(ROOM.left + 37.5, ROOM.top + BODY.h - 6.0), 17.5, 3.0, ink::GROUND);
        let art = self.art.borrow().clone();
        if let Some(art) = art {
            self.paint_figure(&art, canvas);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOODS: [MascotMood; 9] = [
        MascotMood::Idle,
        MascotMood::Listening,
        MascotMood::Thinking,
        MascotMood::Talking,
        MascotMood::Pointing,
        MascotMood::Happy,
        MascotMood::Confused,
        MascotMood::Wink,
        MascotMood::Surprised,
    ];

    fn shown(mood: MascotMood, moves: bool) -> (Rc<Host>, El) {
        stop_the_clock();
        let el = tia();
        let t = el.widget::<Tia>().unwrap();
        t.set_motion_on(&el, moves);
        t.show(&el, mood, PointDirection::UpRight);
        // Room on every side, to see whether anything leaves the view.
        let host =
            Host::off_screen(layers([el.clone().margin(edges(10.0, 10.0, 10.0, 10.0))]), Size::new(VIEW.w + 20.0, VIEW.h + 20.0), 1.0);
        (host, el)
    }
    fn drawn(host: &Host) -> Rect {
        let s = host.snapshot().unwrap();
        let w = s.width() as usize;
        let spots = s
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, p)| p[3] > 3)
            .map(|(i, _)| rect((i % w) as f64, (i / w) as f64, 1.0, 1.0));
        spots.reduce(Rect::union).unwrap_or_default().shift(pt(-10.0, -10.0))
    }

    #[test]
    fn every_mood_is_drawn_and_every_motion_returns_to_rest() {
        use TiaMotion::*;
        for mood in MOODS {
            let (host, el) = shown(mood, false);
            assert!(!el.widget::<Tia>().unwrap().is_moving());
            let bounds = drawn(&host);
            assert!(bounds.w > 40.0 && bounds.h > 40.0, "{mood:?}: {bounds:?}");
        }
        for motion in [Still, Idle, Hop, Splat, Stretch, Thinking, Point, Confused, Talk, Wink, Startle] {
            assert_eq!(rig::frame(motion, Duration::ZERO), RigFrame::REST);
            if !rig::loops(motion) {
                assert_eq!(rig::frame(motion, Duration::from_secs(9)), RigFrame::REST);
            }
        }
        assert!((rig::frame(Hop, Duration::from_millis(460)).actor.y + 38.0).abs() < 0.001);
    }

    #[test]
    fn no_motion_leaves_the_room_around_tia() {
        for (mood, motion) in [
            (MascotMood::Happy, TiaMotion::Hop),
            (MascotMood::Idle, TiaMotion::Splat),
            (MascotMood::Listening, TiaMotion::Stretch),
            (MascotMood::Confused, TiaMotion::Confused),
            (MascotMood::Pointing, TiaMotion::Point),
        ] {
            let (host, el) = shown(mood, false);
            for ms in (0..=1200).step_by(40) {
                el.widget::<Tia>().unwrap().seek(&el, motion, Duration::from_millis(ms));
                let b = drawn(&host);
                assert!(b.x >= 0.0 && b.y >= 0.0 && b.right() <= VIEW.w && b.bottom() <= VIEW.h, "{motion:?} at {ms} ms: {b:?}");
            }
        }
    }

    #[test]
    fn resting_tia_stops_drawing_frames() {
        let (_host, el) = shown(MascotMood::Happy, true);
        let t = el.widget::<Tia>().unwrap();
        assert!(t.is_moving());
        advance(Duration::from_secs(1));
        assert_eq!(t.motion(), TiaMotion::Idle);
        advance(Duration::from_secs(13));
        assert!(!t.is_moving());
    }

    #[test]
    fn the_cord_ends_inside_her_body() {
        for mood in MOODS {
            let end = cord_end(mood);
            assert!(Rect::at(Point::default(), BODY).contains(end), "{mood:?}: {end:?}");
        }
    }

    /// Writes a sheet of every mood, to be looked at, as raw BGRA.
    #[test]
    #[ignore = "makes a picture for a person"]
    fn sheet() {
        let moods = MOODS.map(|mood| {
            let el = tia();
            let t = el.widget::<Tia>().unwrap();
            t.set_motion_on(&el, false);
            t.show(&el, mood, PointDirection::UpRight);
            el
        });
        let host = Host::off_screen(row(0.0, moods), Size::new(VIEW.w * 9.0, VIEW.h), 2.0);
        std::fs::write(std::env::var("FUSE_SHEET").unwrap(), host.snapshot().unwrap().pixels()).unwrap();
    }
}
