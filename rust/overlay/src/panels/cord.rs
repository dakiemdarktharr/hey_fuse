//! Fuse's wait: a short cord burning towards a small bomb, or a fuse along the island's bottom edge. With no measure of the work it burns
//! ever slower and never reaches the bomb; with one it never passes what is done. Only the work being done sets it off. With animations
//! off in Windows it stands still.

use std::cell::Cell;
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Duration;

use fuse_ui::*;

use super::words;
use crate::drawing::ink;

/// How a burning cord ends: the spark reaches the bomb, or it goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CordEnd {
    Pop,
    Fizzle,
}

pub const SIZE: Size = Size::new(132.0, 36.0);
/// Unmeasured work never shows more burnt than this.
pub const MOST_UNMEASURED: f64 = 0.92;
/// The share of the current step the spark may creep into before that step is reported done.
pub const INTO_STEP: f64 = 0.85;
/// How long unmeasured work takes to burn about two thirds of the way, and one measured step.
const PACE: f64 = 14.0;
const STEP_PACE: f64 = 6.0;
/// About 30 frames a second is plenty for a spark.
const FRAME: Duration = Duration::from_millis(33);
/// Where the bomb's middle is.
pub const BOMB: Point = pt(SIZE.w - 13.0, SIZE.h / 2.0 + 4.0);
/// How long the ending plays, and how long the last of the cord takes.
pub const ENDING: Duration = Duration::from_millis(400);
const RUN: Duration = Duration::from_millis(90);
/// Room around the cord for the pop.
const AROUND: f64 = 20.0;
pub const ENDING_SIZE: Size = Size::new(SIZE.w + 2.0 * AROUND, SIZE.h + 2.0 * AROUND);
pub const ENDING_BOMB: Point = pt(BOMB.x + AROUND, BOMB.y + AROUND);

const ROPE: Color = Color::rgb(0xC9, 0xA2, 0x6B);
const EMBER: Color = Color::rgb(0xFF, 0xC2, 0x3D);
const RUST: Color = Color::rgb(0xB4, 0x55, 0x2A);
const GOLD: Color = Color::rgb(0xFF, 0xC9, 0x3C);

pub struct Cord {
    moves: bool,
    since: Cell<Duration>,
    from: Cell<f64>,
    ceiling: Cell<f64>,
    is_measured: Cell<bool>,
}

impl Cord {
    /// `after`: the cord this one takes over from when its panel is rebuilt, so the spark carries on where it was.
    pub fn new(moves: bool, after: Option<&Cord>) -> Rc<Self> {
        Rc::new(Self {
            moves,
            since: Cell::new(now()),
            from: Cell::new(after.map_or(0.0, Cord::burnt)),
            ceiling: Cell::new(after.map_or(MOST_UNMEASURED, |a| a.ceiling.get())),
            is_measured: Cell::new(after.is_some_and(Cord::is_measured)),
        })
    }
    pub fn is_measured(&self) -> bool {
        self.is_measured.get()
    }

    /// Work that can be measured: `done` of it is finished, and the part under way is `step` long.
    pub fn measure(&self, done: f64, step: f64) {
        let done = done.clamp(0.0, 1.0);
        // Never back: a step reported done can only move the spark on.
        let from = if self.is_measured() || self.moves { self.burnt().max(done) } else { done };
        self.from.set(from);
        self.ceiling.set(from.max((done + step.max(0.0) * INTO_STEP).min(0.97)));
        self.since.set(now());
        self.is_measured.set(true);
    }

    /// The share of the cord burnt at this moment, 0 to 1.
    pub fn burnt(&self) -> f64 {
        if !self.moves {
            return if self.is_measured() { self.from.get() } else { MOST_UNMEASURED / 3.0 };
        }
        let pace = if self.is_measured() { STEP_PACE } else { PACE };
        let t = now().saturating_sub(self.since.get()).as_secs_f64();
        self.ceiling.get() - (self.ceiling.get() - self.from.get()) * (-t / pace).exp()
    }

    /// The cord with its bomb.
    pub fn picture(self: &Rc<Self>) -> El {
        let me = self.clone();
        self.burning(SIZE, move |_, canvas, _| {
            let path = line();
            let at = path.length() * me.burnt();
            // What has burnt is a faint line of ash; what is left is rope.
            draw_rope(canvas, &path, 0.0, at, true);
            draw_rope(canvas, &path, at, path.length(), false);
            draw_bomb(canvas, BOMB, 1.0);
            let spark = path.at(at);
            let seconds = if me.moves { now().as_secs_f64() } else { 0.0 };
            if me.moves {
                draw_smoke(canvas, spark, seconds);
            }
            draw_spark(canvas, spark, seconds, 1.0);
        })
        .name(words::get("Working"))
        .role(Role::Status)
        .id("Cord")
    }

    /// The wait as a fuse along the island's bottom edge: a spark runs from left to right, leaving the lit stripes behind it.
    pub fn edge(self: &Rc<Self>) -> El {
        let me = self.clone();
        self.burning(Size::new(0.0, 14.0), move |el, canvas, frame| {
            let spark = me.spark(el);
            let stripes = rect(0.0, spark.y - 1.5, spark.x, 3.0);
            canvas.with_shape(&Path::rounded(stripes, 1.5), |canvas| {
                let mut x = 0.0;
                while x < spark.x {
                    canvas.fill_rect(rect(x, stripes.y, 7.0, 3.0), ink::PAPER);
                    canvas.fill_rect(rect(x + 7.0, stripes.y, 5.0, 3.0), RUST);
                    x += 12.0;
                }
            });
            // The spark flickers: a little bigger every other frame.
            let size = if frame.is_multiple_of(2) { 6.0 } else { 7.5 };
            canvas.fill_ellipse(spark, size, size, ink::ORANGE);
            canvas.fill_ellipse(spark, size * 0.45, size * 0.45, GOLD);
        })
        .down(Place::End)
        .margin(edges(18.0, 0.0, 18.0, 1.0))
        .name(words::get("Working"))
        .role(Role::Status)
        .id("EdgeFuse")
    }
    /// Where the spark is on such an edge, in its own units.
    pub fn spark(&self, edge: &El) -> Point {
        pt(edge.size().w * self.burnt(), edge.size().h - 7.5)
    }

    fn burning(&self, size: Size, draw: impl Fn(&El, &mut Canvas, u32) + 'static) -> El {
        let frame = Rc::new(Cell::new(0));
        let shown = frame.clone();
        // It ends with the element that draws it.
        let timer = Rc::new(Cell::new(None));
        let held = timer.clone();
        let el = drawing(size, move |el, canvas| {
            let _ = &held;
            draw(el, canvas, shown.get());
        })
        .hit(HitTest::Nothing);
        if self.moves {
            let me = el.weak();
            timer.set(Some(every(FRAME, move || {
                frame.set(frame.get() + 1);
                if let Some(me) = me.get() {
                    me.invalidate_paint();
                }
            })));
        }
        el
    }
}

/// The last moment of a cord, laid over whatever came after it so that nothing waits for it: the spark runs into the bomb and it pops into
/// smoke, or the spark goes out. `ended` is called when it has played.
pub fn ending(end: CordEnd, burnt: f64, ended: impl FnOnce() + 'static) -> El {
    let started = now();
    let timer = Rc::new(Cell::new(None));
    let held = timer.clone();
    let el = drawing(ENDING_SIZE, move |_, canvas| {
        let _ = &held;
        let t = now().saturating_sub(started);
        if t < ENDING {
            canvas.with_transform(Matrix::shift(AROUND, AROUND), |canvas| match end {
                CordEnd::Pop => pop(canvas, burnt, t),
                CordEnd::Fizzle => fizzle(canvas, burnt, t),
            });
        }
    })
    .hit(HitTest::Nothing)
    .id("CordEnding");
    let (me, mut ended) = (el.weak(), Some(ended));
    timer.set(Some(each_frame(move |t| {
        if let Some(me) = me.get() {
            me.invalidate_paint();
        }
        let is_over = t >= ENDING;
        if is_over && let Some(ended) = ended.take() {
            ended();
        }
        !is_over
    })));
    el
}

fn pop(canvas: &mut Canvas, burnt: f64, t: Duration) {
    if t < RUN {
        // The rest of the cord goes in one breath.
        let path = line();
        let at = path.length() * (burnt + (1.0 - burnt) * t.div_duration_f64(RUN));
        draw_rope(canvas, &path, at, path.length(), false);
        draw_bomb(canvas, BOMB, 1.0);
        draw_spark(canvas, path.at(at), t.as_secs_f64(), 1.1);
        return;
    }
    let u = (t - RUN).div_duration_f64(ENDING - RUN);
    // A burst first, then smoke that spreads and thins out as the result shows through it.
    if u < 0.45 {
        let burst = u / 0.45;
        draw_bomb(canvas, BOMB, 1.0 - burst * 2.0);
        draw_spark(canvas, BOMB, 0.0, 1.6 + burst * 2.4);
    }
    for i in 0..6 {
        let angle = i as f64 * PI / 3.0 + 0.4;
        let reach = 4.0 + u * 20.0;
        let r = (5.0 + u * 9.0) * if i % 2 == 0 { 1.0 } else { 0.8 };
        let alpha = 220.0 * (1.0 - u) * (1.0 - u);
        let p = BOMB + pt(angle.cos() * reach, angle.sin() * reach * 0.75 - u * 6.0);
        canvas.fill_ellipse(p, r, r, Color::rgb(0xE9, 0xE4, 0xD8).alpha(alpha as u8));
        canvas.stroke_ellipse(p, r, r, &pen(ink::IRON.alpha((alpha * 0.6) as u8), 1.2));
    }
}

fn fizzle(canvas: &mut Canvas, burnt: f64, t: Duration) {
    let (u, path) = (t.div_duration_f64(ENDING), line());
    let at = path.length() * burnt;
    canvas.with_opacity(1.0 - u * u, |canvas| {
        draw_rope(canvas, &path, at, path.length(), false);
        draw_bomb(canvas, BOMB, 1.0);
    });
    // The spark shrinks to grey, and one thin wisp rises from where it was.
    let spark = path.at(at);
    if u < 0.5 {
        draw_spark(canvas, spark, 0.0, 1.0 - u * 2.0);
    }
    let wisp = Path::build(|b| {
        b.move_to(spark);
        b.cubic_to(spark + pt(-4.0, -5.0 - u * 6.0), spark + pt(4.0, -9.0 - u * 8.0), spark + pt(-1.0, -14.0 - u * 10.0));
    });
    canvas.stroke(&wisp, &pen(Color::rgb(0x8A, 0x86, 0x7C).alpha((150.0 * (1.0 - u)) as u8), 1.4));
}

/// A gentle hand-drawn S from the left edge to the bomb's cap.
fn line() -> Line {
    // Low in its box, so the smoke has room to rise inside it.
    let (start, end, mid) = (13.0, SIZE.w - 25.0, SIZE.h / 2.0 + 5.0);
    Line::new((0..=40).map(|i| {
        let u = i as f64 / 40.0;
        pt(start + (end - start) * u, mid + 4.2 * (u * PI * 1.6 + 0.5).sin() * (1.0 - u * 0.55) - u * 3.0)
    }))
}

fn draw_rope(canvas: &mut Canvas, path: &Line, from: f64, to: f64, is_ash: bool) {
    if to - from < 0.5 {
        return;
    }
    let part = path.part(from, to);
    if is_ash {
        canvas.stroke(&part, &pen(Color::rgb(0x8A, 0x85, 0x7C).alpha(150), 1.2).dashed(&[1.5, 2.5]));
        return;
    }
    canvas.stroke(&part, &pen(ink::IRON, 4.6));
    canvas.stroke(&part, &pen(ROPE, 2.4));
    // The twist of the rope, a tick every few units.
    let mut d = (from / 5.0).ceil() * 5.0 + 2.5;
    while d < to - 1.0 {
        let (p, along) = (path.at(d), path.direction(d));
        let across = pt(-along.y, along.x);
        canvas.line(p - across * 1.1 - along * 0.8, p + across * 1.1 + along * 0.8, &pen(ink::IRON, 0.9));
        d += 5.0;
    }
}

fn draw_bomb(canvas: &mut Canvas, center: Point, opacity: f64) {
    if opacity <= 0.0 {
        return;
    }
    canvas.with_opacity(opacity, |canvas| {
        // The cap the cord goes into, then the round body with a shine.
        canvas.fill_rounded(rect(center.x - 14.5, center.y - 6.5, 7.0, 6.0), 1.5, ink::IRON);
        canvas.fill_ellipse(center, 11.25, 10.75, ink::IRON);
        let shine = Path::build(|b| {
            b.move_to(center + pt(-6.0, -3.0));
            b.arc_to(center + pt(-2.0, -7.0), 7.0, 7.0, 0.0, false, true);
        });
        canvas.stroke(&shine, &pen(ink::mix(ink::IRON, ink::PAPER, 0.55), 2.0));
    });
}

/// `flicker` in seconds; the rays change length with it. Zero holds them still.
fn draw_spark(canvas: &mut Canvas, at: Point, flicker: f64, size: f64) {
    if size <= 0.0 {
        return;
    }
    let rays: Vec<Point> = (0..16)
        .map(|i| {
            let angle = PI * i as f64 / 8.0 + flicker * 1.7;
            let reach = if i % 2 == 0 { 6.2 + 1.6 * (flicker * 23.0 + i as f64).sin() } else { 2.6 } * size;
            at + pt(angle.cos(), angle.sin()) * reach
        })
        .collect();
    let rays = Path::lines(&rays, true);
    canvas.fill(&rays, ink::ORANGE);
    canvas.stroke(&rays, &pen(ink::IRON, 1.0));
    canvas.fill_ellipse(at, 2.3 * size, 2.3 * size, EMBER);
}

/// A few puffs that leave the spark, rise and thin out.
fn draw_smoke(canvas: &mut Canvas, spark: Point, seconds: f64) {
    const LIFE: f64 = 1.4;
    for i in 0..4 {
        let age = (seconds + i as f64 * LIFE / 4.0) % LIFE / LIFE;
        let p = spark + pt(-3.0 - age * 7.0 + (i as f64 * 2.1 + age * 4.0).sin() * 2.0, -4.0 - age * 12.0);
        let r = 1.6 + age * 3.4;
        canvas.fill_ellipse(p, r, r, Color::rgb(0x9A, 0x96, 0x8C).alpha((110.0 * (1.0 - age)) as u8));
    }
}

/// Points joined up, that can be measured along their length.
struct Line {
    points: Vec<Point>,
    at: Vec<f64>,
}

impl Line {
    fn new(points: impl IntoIterator<Item = Point>) -> Self {
        let points: Vec<Point> = points.into_iter().collect();
        let mut at = vec![0.0];
        for pair in points.windows(2) {
            at.push(at[at.len() - 1] + pair[0].distance(pair[1]));
        }
        Self { points, at }
    }
    fn length(&self) -> f64 {
        self.at[self.at.len() - 1]
    }
    fn find(&self, distance: f64) -> (usize, f64) {
        let distance = distance.clamp(0.0, self.length());
        let i = self.at.partition_point(|a| *a < distance).saturating_sub(1).min(self.points.len() - 2);
        let span = self.at[i + 1] - self.at[i];
        (i, if span <= 0.0 { 0.0 } else { (distance - self.at[i]) / span })
    }
    fn at(&self, distance: f64) -> Point {
        let (i, share) = self.find(distance);
        self.points[i].lerp(self.points[i + 1], share)
    }
    fn direction(&self, distance: f64) -> Point {
        let (i, _) = self.find(distance);
        let way = self.points[i + 1] - self.points[i];
        way * (1.0 / way.length())
    }
    fn part(&self, from: f64, to: f64) -> Path {
        let inside = self.points.iter().zip(&self.at).filter(|(_, a)| **a > from && **a < to).map(|(p, _)| *p);
        let all: Vec<Point> = [self.at(from)].into_iter().chain(inside).chain([self.at(to)]).collect();
        Path::lines(&all, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn seconds(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn unmeasured_work_burns_ever_slower_and_never_reaches_the_bomb() {
        stop_the_clock();
        let cord = Cord::new(true, None);
        let mut burnt = vec![cord.burnt()];
        for wait in [3, 3, 3, 3, 48, 600] {
            advance(seconds(wait));
            burnt.push(cord.burnt());
        }
        assert_eq!(burnt[0], 0.0);
        assert!(burnt.is_sorted());
        // The same three seconds burn less each time.
        assert!(burnt[1] - burnt[0] > burnt[2] - burnt[1] && burnt[2] - burnt[1] > burnt[3] - burnt[2]);
        assert!((MOST_UNMEASURED - 0.01..=MOST_UNMEASURED).contains(&burnt[6]));
        assert!(!cord.is_measured());
    }

    #[test]
    fn measured_work_never_burns_past_the_step_under_way_and_never_goes_back() {
        stop_the_clock();
        let third = 1.0 / 3.0;
        let cord = Cord::new(true, None);
        cord.measure(third, third);
        assert!((cord.burnt() - third).abs() < 1e-9);
        advance(seconds(600));
        assert!((third..=third + INTO_STEP / 3.0 + 1e-9).contains(&cord.burnt()));
        let before = cord.burnt();
        cord.measure(0.2, 0.1);
        assert!(cord.burnt() >= before);
        cord.measure(2.0 * third, third);
        assert!((2.0 * third..1.0).contains(&cord.burnt()));
        // A rebuilt panel's cord carries on from the same place.
        let next = Cord::new(true, Some(&cord));
        assert!((cord.burnt() - next.burnt()).abs() < 1e-9 && next.is_measured());
    }

    #[test]
    fn without_animations_it_stands_still() {
        stop_the_clock();
        let cord = Cord::new(false, None);
        let still = cord.burnt();
        advance(seconds(300));
        assert_eq!(cord.burnt(), still);
        assert!((0.1..=0.9).contains(&still));
        cord.measure(0.5, 0.25);
        advance(seconds(300));
        assert_eq!(cord.burnt(), 0.5);
    }

    #[test]
    fn each_frame_draws_and_an_ending_tells_when_it_is_over() {
        stop_the_clock();
        let over = Rc::new(Cell::new(0));
        let count = |over: &Rc<Cell<i32>>| {
            let over = over.clone();
            move || over.set(over.get() + 1)
        };
        let looks = [
            Cord::new(true, None).picture(),
            Cord::new(false, None).picture(),
            Cord::new(true, None).edge(),
            ending(CordEnd::Pop, 0.6, count(&over)),
            ending(CordEnd::Fizzle, 0.6, count(&over)),
        ];
        let hosts = looks.map(|look| Host::off_screen(layers([look]), ENDING_SIZE, 1.0));
        for _ in 0..3 {
            advance(Duration::from_millis(60));
            for host in &hosts {
                // Something is on the paper: the spark, the rope or the smoke.
                assert!(host.snapshot().unwrap().pixels().as_chunks::<4>().0.iter().any(|p| p[3] > 100));
            }
        }
        assert_eq!(over.get(), 0);
        advance(Duration::from_millis(400));
        assert_eq!(over.get(), 2);
    }
}
