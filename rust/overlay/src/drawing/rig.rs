//! Tia's motions from the approved prototype as plain functions of time, so a frame can be checked without waiting for it.

use std::time::Duration;

use fuse_contracts::MascotMood;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TiaMotion {
    #[default]
    Still,
    Idle,
    Hop,
    Splat,
    Stretch,
    Thinking,
    Point,
    Confused,
    Talk,
    Wink,
    Startle,
}

/// Scale is applied first, then angle, then the shift. Shifts are in Tia's 96-unit box for the head and in units for the whole figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub scale_x: f64,
    pub scale_y: f64,
}

impl Pose {
    pub const REST: Self = Self { x: 0.0, y: 0.0, angle: 0.0, scale_x: 1.0, scale_y: 1.0 };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigFrame {
    pub actor: Pose,
    pub head: Pose,
    pub tail_angle: f64,
    pub cord_offset: f64,
    pub mouth: f64,
}

impl RigFrame {
    pub const REST: Self = Self { actor: Pose::REST, head: Pose::REST, tail_angle: 0.0, cord_offset: 0.0, mouth: 1.0 };
}

/// When, as a share of the motion, and the pose then: x, y, angle, scale across, scale down.
type Key = (f64, [f64; 5]);
type Keys = &'static [Key];

struct Motion {
    duration: f64,
    actor: Keys,
    head: Keys,
    tail: &'static [(f64, f64)],
}

const fn k(at: f64) -> Key {
    (at, [0.0, 0.0, 0.0, 1.0, 1.0])
}
const fn moved(at: f64, x: f64, y: f64, angle: f64) -> Key {
    (at, [x, y, angle, 1.0, 1.0])
}
const fn squashed(at: f64, x: f64, y: f64) -> Key {
    (at, [0.0, 0.0, 0.0, x, y])
}

const NONE: Keys = &[k(0.0), k(1.0)];

fn motion(motion: TiaMotion) -> Option<Motion> {
    let (duration, actor, head, tail): (f64, Keys, Keys, &'static [(f64, f64)]) = match motion {
        TiaMotion::Still => return None,
        TiaMotion::Idle => const { (2400.0, NONE, &[k(0.0), moved(0.5, 0.0, -1.6, 0.0), k(1.0)], &[(0.0, 0.0), (0.58, 3.0), (1.0, 0.0)]) },
        TiaMotion::Hop => {
            const {
                (
                    920.0,
                    &[
                        k(0.0),
                        k(0.16),
                        moved(0.33, 0.0, -22.0, -6.0),
                        moved(0.5, 0.0, -38.0, 0.0),
                        moved(0.72, 0.0, 0.0, 3.0),
                        moved(0.86, 0.0, -4.0, -1.0),
                        k(1.0),
                    ],
                    &[
                        k(0.0),
                        squashed(0.16, 1.22, 0.77),
                        squashed(0.29, 0.84, 1.18),
                        k(0.5),
                        squashed(0.73, 1.28, 0.72),
                        squashed(0.87, 0.95, 1.06),
                        k(1.0),
                    ],
                    &[(0.0, 0.0), (0.19, 9.0), (0.39, -18.0), (0.63, 13.0), (0.83, -8.0), (1.0, 0.0)],
                )
            }
        }
        TiaMotion::Splat => {
            const {
                (
                    1100.0,
                    NONE,
                    &[
                        k(0.0),
                        squashed(0.18, 0.9, 1.1),
                        squashed(0.42, 1.48, 0.35),
                        squashed(0.61, 1.45, 0.38),
                        squashed(0.8, 0.78, 1.23),
                        squashed(0.91, 1.08, 0.92),
                        k(1.0),
                    ],
                    &[(0.0, 0.0), (0.47, -22.0), (0.65, -16.0), (0.87, 16.0), (1.0, 0.0)],
                )
            }
        }
        TiaMotion::Stretch => {
            const {
                (
                    900.0,
                    NONE,
                    &[
                        k(0.0),
                        squashed(0.2, 1.12, 0.86),
                        squashed(0.5, 0.72, 1.28),
                        squashed(0.7, 0.82, 1.2),
                        squashed(0.88, 1.08, 0.91),
                        k(1.0),
                    ],
                    &[(0.0, 0.0), (0.57, -14.0), (0.85, 8.0), (1.0, 0.0)],
                )
            }
        }
        TiaMotion::Thinking => {
            const {
                (
                    1800.0,
                    NONE,
                    &[k(0.0), moved(0.35, 0.0, -2.0, -7.0), moved(0.65, 0.0, -2.0, -5.0), k(1.0)],
                    &[(0.0, 0.0), (0.48, 8.0), (1.0, 0.0)],
                )
            }
        }
        TiaMotion::Point => {
            const {
                (
                    760.0,
                    &[k(0.0), moved(0.2, -2.0, 2.0, 0.0), moved(0.55, 7.0, -6.0, 0.0), moved(0.8, 5.0, -4.0, 0.0), k(1.0)],
                    &[k(0.0), squashed(0.2, 1.1, 0.9), squashed(0.55, 0.91, 1.1), k(1.0)],
                    &[(0.0, 0.0), (0.35, -7.0), (0.7, 6.0), (1.0, 0.0)],
                )
            }
        }
        TiaMotion::Confused => {
            const {
                (
                    1200.0,
                    NONE,
                    &[k(0.0), moved(0.25, 0.0, 0.0, -9.0), moved(0.52, 0.0, 0.0, 7.0), moved(0.78, 0.0, 0.0, -3.0), k(1.0)],
                    &[(0.0, 0.0), (0.38, 6.0), (0.64, -7.0), (1.0, 0.0)],
                )
            }
        }
        TiaMotion::Talk => {
            const {
                (
                    900.0,
                    NONE,
                    &[k(0.0), squashed(0.2, 1.03, 0.97), squashed(0.5, 0.98, 1.02), squashed(0.8, 1.03, 0.97), k(1.0)],
                    &[(0.0, 0.0), (0.5, 4.0), (1.0, 0.0)],
                )
            }
        }
        TiaMotion::Wink => {
            const {
                (
                    1100.0,
                    NONE,
                    &[
                        k(0.0),
                        (0.18, [0.0, 0.0, 5.0, 1.04, 0.96]),
                        (0.42, [0.0, -3.0, -11.0, 0.97, 1.04]),
                        moved(0.72, 0.0, -2.0, -9.0),
                        k(1.0),
                    ],
                    &[(0.0, 0.0), (0.42, 10.0), (0.72, 7.0), (1.0, 0.0)],
                )
            }
        }
        TiaMotion::Startle => {
            const {
                (
                    1000.0,
                    &[
                        k(0.0),
                        moved(0.14, 0.0, 2.0, 0.0),
                        moved(0.32, 0.0, -26.0, 0.0),
                        moved(0.5, 0.0, -30.0, 0.0),
                        k(0.72),
                        moved(0.84, 0.0, -3.0, 0.0),
                        k(1.0),
                    ],
                    &[
                        k(0.0),
                        squashed(0.14, 1.16, 0.82),
                        squashed(0.32, 0.82, 1.22),
                        squashed(0.5, 0.9, 1.12),
                        squashed(0.72, 1.18, 0.84),
                        squashed(0.86, 0.97, 1.03),
                        k(1.0),
                    ],
                    &[(0.0, 0.0), (0.32, -20.0), (0.6, 12.0), (0.85, -5.0), (1.0, 0.0)],
                )
            }
        }
    };
    Some(Motion { duration, actor, head, tail })
}

pub fn duration(of: TiaMotion) -> Duration {
    Duration::from_millis(motion(of).map_or(0, |m| m.duration as u64))
}

pub fn loops(motion: TiaMotion) -> bool {
    matches!(motion, TiaMotion::Idle | TiaMotion::Thinking | TiaMotion::Talk)
}

/// The motion played when a mood starts.
pub fn motion_for(mood: MascotMood) -> TiaMotion {
    match mood {
        MascotMood::Listening => TiaMotion::Stretch,
        MascotMood::Thinking => TiaMotion::Thinking,
        MascotMood::Talking => TiaMotion::Talk,
        MascotMood::Pointing => TiaMotion::Point,
        MascotMood::Happy => TiaMotion::Hop,
        MascotMood::Confused => TiaMotion::Confused,
        MascotMood::Wink => TiaMotion::Wink,
        MascotMood::Surprised => TiaMotion::Startle,
        MascotMood::Hidden | MascotMood::Idle => TiaMotion::Idle,
    }
}

pub fn frame(of: TiaMotion, time: Duration) -> RigFrame {
    let Some(m) = motion(of) else { return RigFrame::REST };
    let ms = time.as_secs_f64() * 1000.0;
    let t = if loops(of) { ms % m.duration / m.duration } else { (ms / m.duration).min(1.0) };
    let eased = ease_in_out(t);
    RigFrame {
        actor: pose(m.actor, t),
        head: pose(m.head, eased),
        tail_angle: between(m.tail, eased, |a, b, p| mix(*a, *b, p)),
        cord_offset: if of == TiaMotion::Thinking { -9.0 * (ms % 900.0 / 900.0) } else { 0.0 },
        mouth: if of == TiaMotion::Talk { 0.4 + 0.6 * (ms % 420.0 / 210.0 - 1.0).abs() } else { 1.0 },
    }
}

fn pose(keys: &[Key], t: f64) -> Pose {
    let [x, y, angle, scale_x, scale_y] = between(keys, t, |a, b, p| std::array::from_fn(|i| mix(a[i], b[i], p)));
    Pose { x, y, angle, scale_x, scale_y }
}

fn between<T, R>(keys: &[(f64, T)], t: f64, mix: impl Fn(&T, &T, f64) -> R) -> R {
    let next = (1..keys.len() - 1).find(|i| t < keys[*i].0).unwrap_or(keys.len() - 1);
    let (a, b) = (&keys[next - 1], &keys[next]);
    mix(&a.1, &b.1, (t - a.0) / (b.0 - a.0))
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// CSS ease-in-out, cubic-bezier(.42, 0, .58, 1).
pub fn ease_in_out(t: f64) -> f64 {
    if t <= 0.0 || t >= 1.0 {
        return t.clamp(0.0, 1.0);
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let mid: f64 = (low + high) / 2.0;
        let rest = 1.0 - mid;
        if 3.0 * rest * rest * mid * 0.42 + 3.0 * rest * mid * mid * 0.58 + mid * mid * mid < t { low = mid } else { high = mid }
    }
    3.0 * (1.0 - low) * low * low + low * low * low
}
