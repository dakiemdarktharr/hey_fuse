//! One change of the island's shape, as a plan over time: the old content goes, then the shape moves, then the new content comes.
//! Content never travels with the shape. Growing, the island pulls a pixel or two up into the edge, drops, and settles past and back;
//! shrinking, its height snaps up first and its width follows, and it rests empty a moment before the new content comes.

use std::f64::consts::FRAC_PI_2;
use std::time::Duration;

use fuse_ui::Size;

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// How far the wind-up pulls the island up into the edge, in units, and for how long.
pub const PULL_UP: f64 = 2.0;
pub const WIND_UP: Duration = ms(60);
/// How long new content takes to come in from a blur, once the shape has stopped.
pub const FADE_IN: Duration = ms(120);
/// The blur content leaves into and arrives from, in units.
pub const BLUR: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandMove {
    pub from: Size,
    pub to: Size,
    pub has_old: bool,
    pub is_appearing: bool,
}

/// How much of some content shows, 0 to 1, and how blurred it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Showing {
    pub opacity: f64,
    pub blur: f64,
}

const NOTHING: Showing = Showing { opacity: 0.0, blur: BLUR };

impl IslandMove {
    #[cfg(test)]
    pub const fn new(from: Size, to: Size) -> Self {
        Self { from, to, has_old: true, is_appearing: false }
    }
    pub fn grows(&self) -> bool {
        self.is_appearing || self.to.w * self.to.h >= self.from.w * self.from.h
    }
    /// When the old content is gone and the shape starts to move: within two frames when growing, about 70 ms when shrinking.
    pub fn shape_start(&self) -> Duration {
        match (self.has_old, self.grows()) {
            (false, _) => Duration::ZERO,
            (true, true) => ms(35),
            (true, false) => ms(70),
        }
    }
    /// The strong move: the drop when growing, the snap up when shrinking.
    pub fn strike(&self) -> Duration {
        self.shape_start() + if self.grows() { WIND_UP } else { Duration::ZERO }
    }
    /// How long the height takes, how much later the width starts, and how long that takes.
    fn times(&self) -> (Duration, Duration, Duration) {
        match (self.grows(), self.is_appearing) {
            (true, true) => (ms(400), ms(40), ms(400)),
            (true, false) => (ms(230), ms(20), ms(230)),
            (false, _) => (ms(130), ms(90), ms(300)),
        }
    }
    /// When the shape has stopped, overshoot settled.
    pub fn shape_end(&self) -> Duration {
        let (height, lag, width) = self.times();
        self.strike() + height.max(lag + width)
    }
    /// When new content starts to come in: as the shape stops, or after a short empty rest when shrinking.
    pub fn content_in(&self) -> Duration {
        self.shape_end() + if self.grows() { Duration::ZERO } else { ms(120) }
    }
    pub fn end(&self) -> Duration {
        self.content_in() + FADE_IN
    }

    pub fn shape_at(&self, t: Duration) -> Size {
        let to = self.to;
        let from = if self.is_appearing { Size::new(to.w * 0.55, 0.0) } else { self.from };
        let (height_time, lag, width_time) = self.times();
        let height_share = share(t, self.strike(), height_time);
        let width_share = share(t, self.strike() + lag, width_time);
        let (w, h) = if self.grows() {
            let wind_up = share(t, self.shape_start(), WIND_UP);
            let pulled = (from.h - PULL_UP * (wind_up * FRAC_PI_2).sin()).max(0.0);
            (from.w + (to.w - from.w) * overshoot(width_share), pulled + (to.h - pulled) * ease_out(height_share))
        } else {
            (from.w + (to.w - from.w) * ease_out(width_share), from.h + (to.h - from.h) * ease_in_out(height_share))
        };
        Size::new(w.max(0.0), h.max(0.0))
    }

    pub fn old_at(&self, t: Duration) -> Showing {
        if !self.has_old || t >= self.shape_start() {
            return NOTHING;
        }
        let u = share(t, Duration::ZERO, self.shape_start());
        Showing { opacity: 1.0 - u, blur: BLUR * u }
    }

    /// Nothing at all until the shape has stopped.
    pub fn new_at(&self, t: Duration) -> Showing {
        if t < self.content_in() {
            return NOTHING;
        }
        let u = ease_out(share(t, self.content_in(), FADE_IN));
        Showing { opacity: u, blur: BLUR * (1.0 - u) }
    }
}

fn share(t: Duration, start: Duration, length: Duration) -> f64 {
    (t.saturating_sub(start).as_secs_f64() / length.as_secs_f64()).min(1.0)
}

fn ease_out(u: f64) -> f64 {
    1.0 - (1.0 - u).powi(3)
}

fn ease_in_out(u: f64) -> f64 {
    if u < 0.5 { 4.0 * u.powi(3) } else { 1.0 - (2.0 - 2.0 * u).powi(3) / 2.0 }
}

/// Out past the mark by a few percent and back: the relax of the three phases.
fn overshoot(u: f64) -> f64 {
    const S: f64 = 0.9;
    let v = u - 1.0;
    1.0 + (S + 1.0) * v.powi(3) + S * v * v
}

/// How far something is at a point of its time, from 0 to 1, as a CSS cubic-bezier says it.
#[derive(Clone, Copy, Debug)]
pub struct Spline(f64, f64, f64, f64);

/// The prototype's three easings: wind-up, hit, rest.
pub const IN: Spline = Spline(0.5, 0.0, 0.8, 0.35);
pub const HIT: Spline = Spline(0.12, 0.9, 0.22, 1.0);
pub const REST: Spline = Spline(0.4, 0.0, 0.3, 1.0);

impl Spline {
    pub fn at(self, time: f64) -> f64 {
        let bend = |a: f64, b: f64, u: f64| 3.0 * a * u * (1.0 - u).powi(2) + 3.0 * b * u * u * (1.0 - u) + u.powi(3);
        // Time only ever goes forward along the curve, so halving finds the place.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..40 {
            let middle = (low + high) / 2.0;
            if bend(self.0, self.2, middle) < time { low = middle } else { high = middle }
        }
        bend(self.1, self.3, (low + high) / 2.0)
    }
}

/// Values at points of an animation's time, each reached by its own easing.
pub fn between(frames: &[(f64, f64, Option<Spline>)], time: f64) -> f64 {
    let Some(i) = frames.iter().position(|f| f.1 >= time) else { return frames.last().map_or(0.0, |f| f.0) };
    let (value, at, ease) = frames[i];
    if i == 0 {
        return value;
    }
    let before = frames[i - 1];
    let u = (time - before.1) / (at - before.1);
    before.0 + (value - before.0) * ease.map_or(u, |e| e.at(u))
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: Size = Size::new(112.0, 34.0);
    const MENU: Size = Size::new(330.0, 64.0);
    const EXPAND: IslandMove = IslandMove::new(IDLE, MENU);
    const COLLAPSE: IslandMove = IslandMove::new(MENU, IDLE);
    const RETRACT: IslandMove = IslandMove::new(Size::new(450.0, 170.0), IDLE);
    const APPEAR: IslandMove = IslandMove { from: IDLE, to: IDLE, has_old: false, is_appearing: true };
    const PEEK: IslandMove = IslandMove::new(IDLE, Size::new(178.0, 34.0));

    fn each_ms(m: &IslandMove) -> impl Iterator<Item = Duration> {
        (0..=m.end().as_millis() as u64).map(ms)
    }

    #[test]
    fn an_easing_starts_and_ends_where_it_should_and_key_frames_are_met() {
        for ease in [IN, HIT, REST] {
            assert!(ease.at(0.0).abs() < 1e-9 && (ease.at(1.0) - 1.0).abs() < 1e-9);
        }
        // CSS ease-in-out is halfway at half its time.
        assert!((Spline(0.42, 0.0, 0.58, 1.0).at(0.5) - 0.5).abs() < 1e-9);
        assert!(IN.at(0.5) < 0.35 && HIT.at(0.3) > 0.8);
        let frames = [(1.0, 0.0, None), (0.8, 0.25, Some(IN)), (1.0, 1.0, None)];
        assert_eq!([0.0, 0.25, 1.0, 2.0].map(|t| (between(&frames, t) * 1e6).round()), [1e6, 0.8e6, 1e6, 1e6]);
        assert!((between(&frames, 0.625) - 0.9).abs() < 1e-9);
    }

    #[test]
    fn no_content_shows_while_the_shape_moves() {
        for m in [APPEAR, EXPAND, COLLAPSE, RETRACT, PEEK] {
            let mut before = m.shape_at(Duration::ZERO);
            for t in each_ms(&m) {
                let now = m.shape_at(t);
                if (now.w - before.w).abs() + (now.h - before.h).abs() > 1e-6 {
                    assert_eq!((m.old_at(t).opacity, m.new_at(t).opacity), (0.0, 0.0), "{m:?} at {t:?}");
                }
                before = now;
            }
            assert_eq!(m.shape_at(m.end()), m.to);
            assert_eq!(m.new_at(m.end()), Showing { opacity: 1.0, blur: 0.0 });
        }
    }

    #[test]
    fn growing_pulls_up_into_the_edge_drops_and_settles_past_and_back() {
        let pulled = IDLE.h - EXPAND.shape_at(EXPAND.shape_start() + WIND_UP).h;
        assert!((1.0..=PULL_UP + 0.01).contains(&pulled));
        let widest = each_ms(&EXPAND).map(|t| EXPAND.shape_at(t).w).fold(0.0, f64::max);
        assert!((MENU.w + 2.0..=MENU.w * 1.06).contains(&widest), "{widest}");
        // The grow itself takes about a quarter second, the drop out of nothing about 400 ms.
        assert!((ms(200)..=ms(320)).contains(&(EXPAND.shape_end() - EXPAND.strike())));
        assert!((ms(380)..=ms(520)).contains(&(APPEAR.shape_end() - APPEAR.strike())));
    }

    #[test]
    fn shrinking_snaps_its_height_up_first_then_its_width_then_rests_empty() {
        for m in [COLLAPSE, RETRACT] {
            let first = |is_there: &dyn Fn(Size) -> bool| each_ms(&m).find(|t| is_there(m.shape_at(*t))).unwrap();
            let height = first(&|s| (s.h - m.to.h).abs() < 0.01);
            let width = first(&|s| (s.w - m.to.w).abs() < 0.01);
            assert!((ms(100)..=ms(160)).contains(&(height - m.shape_start())));
            assert!((ms(150)..=ms(320)).contains(&(width - height)));
            assert!((ms(50)..=ms(90)).contains(&m.shape_start()));
            assert!((ms(100)..=ms(140)).contains(&(m.content_in() - m.shape_end())));
        }
    }
}
