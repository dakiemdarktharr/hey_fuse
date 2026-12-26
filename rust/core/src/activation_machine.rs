//! Decides what each key and mouse event means.
//!
//! Ctrl and Win reach apps normally, because at that point they may belong to any shortcut. The final Alt is hidden, along with
//! its release, so no app ever sees half of it. A harmless key is injected while Win is down so releasing Win does not open Start.
//!
//! A single key (the Menu key, or the summon key from Settings) pressed with nothing else down is hidden while it is not yet
//! known what it is for. Released before the hold time, it is given back as a normal tap, so Caps Lock still toggles. Any other
//! key or a mouse button before that gives it back too, in the original order, so Ctrl+C with right Ctrl and AltGr typing work.
//! Held past the hold time it summons Fuse. Pause cannot be held (the keyboard sends its release at once), so it latches:
//! one press starts, the next ends.

use fuse_contracts::{ActivationEnd, ActivationEvent, PixelPoint, PixelRect, SummonKey};

use crate::keys::{self, KeyStroke, Modifiers};
use crate::lasso;

#[cfg(test)]
mod summon_tests;
#[cfg(test)]
mod tests;

/// AltGr reaches the hook as a left Ctrl with this scan code, followed by right Alt.
pub const ALT_GR_CTRL_SCAN: u16 = 0x21D;
const MIN_POINT_DISTANCE: i32 = 2;

/// What the state machine needs from Windows, so tests can stand in for it.
pub trait ActivationHost {
    fn menu_key_enabled(&self) -> bool;
    /// Read on every key, so a change in Settings applies at once.
    fn summon_key(&self) -> SummonKey;
    fn cursor(&self) -> PixelPoint;
    /// The state apps see: keys hidden by the hook read as up.
    fn is_key_down(&self, vk: u16) -> bool;
    /// None when Windows reports no monitor at all.
    fn monitor_at(&self, at: PixelPoint) -> Option<PixelRect>;
    fn inject(&mut self, keys: &[KeyStroke]);
    /// Sends the mouse event being handled again, after keys injected just before.
    fn replay_mouse(&mut self);
    fn tell(&mut self, event: ActivationEvent);
}

/// What keeps an activation going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    Keys,
    /// Started by a Pause press: ends on the next press, not on a release.
    Latched,
    /// Without held keys: ends after one stroke, and only Esc is taken from other apps.
    Keyless,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    /// A single key is down and it is not yet known whether this is a tap, a combination or a hold.
    Pending {
        /// So far only AltGr's left Ctrl came; the right Alt follows it.
        awaiting_alt_gr: bool,
    },
    Active {
        hold: Hold,
        /// A loop was closed.
        completed: bool,
    },
}

/// How far the user is with Ctrl, Win, Alt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    None,
    Ctrl,
    CtrlWin,
    Other,
}

impl Step {
    fn advance(self, vk: u16) -> Self {
        match self {
            Self::None if keys::is_ctrl(vk) => Self::Ctrl,
            Self::Ctrl if keys::is_win(vk) => Self::CtrlWin,
            _ => Self::Other,
        }
    }
}

struct Stroke {
    points: Vec<PixelPoint>,
    monitor: PixelRect,
}

impl Stroke {
    /// The hook reports positions slightly past the screen edge, and a loop belongs to the monitor it started on.
    fn keep_on_monitor(monitor: PixelRect, at: PixelPoint) -> PixelPoint {
        PixelPoint::new(
            at.x.min(monitor.right() - 1).max(monitor.x), //
            at.y.min(monitor.bottom() - 1).max(monitor.y),
        )
    }
}

/// Single-threaded: everything runs on the hook thread. The `on_*` methods for keys and buttons return true when the event must be
/// hidden from other apps.
pub struct ActivationMachine {
    /// Modifiers apps know are down.
    held: Modifiers,
    /// Keys whose press was hidden, so their repeats and release must be hidden too.
    hidden: Vec<KeyStroke>,
    phase: Phase,
    step: Step,
    /// The key that began the last pending phase or hold.
    trigger: u16,
    left_hidden: bool,
    stroke: Option<Stroke>,
}

impl ActivationMachine {
    pub fn new() -> Self {
        Self {
            held: Modifiers::default(),
            hidden: Vec::with_capacity(8),
            phase: Phase::Idle,
            step: Step::None,
            trigger: 0,
            left_hidden: false,
            stroke: None,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self.phase, Phase::Active { .. })
    }
    pub fn is_pending(&self) -> bool {
        matches!(self.phase, Phase::Pending { .. })
    }
    fn hold(&self) -> Option<Hold> {
        if let Phase::Active { hold, .. } = self.phase { Some(hold) } else { None }
    }
    fn is_hidden(&self, vk: u16) -> bool {
        self.hidden.iter().any(|k| k.vk == vk)
    }
    fn take_hidden(&mut self, vk: u16) -> Option<KeyStroke> {
        self.hidden.iter().position(|k| k.vk == vk).map(|at| self.hidden.swap_remove(at))
    }

    pub fn on_key(&mut self, host: &mut impl ActivationHost, key: KeyStroke) -> bool {
        if key.up { self.on_key_up(host, key) } else { self.on_key_down(host, key) }
    }

    fn on_key_down(&mut self, host: &mut impl ActivationHost, key: KeyStroke) -> bool {
        if self.is_hidden(key.vk) {
            return true;
        }
        if self.phase == Phase::Idle {
            return self.on_idle_key_down(host, key);
        }
        let hold = self.hold();
        if self.held.contains(key.vk) {
            return hold != Some(Hold::Keyless);
        }
        if self.phase == (Phase::Pending { awaiting_alt_gr: true }) && key.vk == keys::RIGHT_ALT {
            // The left Ctrl stays hidden with it, as AltGr's other half.
            self.phase = Phase::Pending { awaiting_alt_gr: false };
            self.hidden.push(key);
            self.trigger = key.vk;
            return true;
        }
        if hold.is_some() && key.vk == keys::ESCAPE {
            self.hidden.push(key);
            self.finish(host, ActivationEnd::Cancelled);
            return true;
        }
        if hold == Some(Hold::Latched) && key.vk == self.trigger {
            self.hidden.push(key);
            self.release(host);
            return true;
        }
        if hold == Some(Hold::Keyless) {
            return false;
        }

        // Any other key means the user wanted a shortcut, so give back the key we hid, in the original order.
        // A Menu, Caps Lock, Scroll Lock or Pause key that already summoned Fuse stays hidden: returning it late would
        // pop up a context menu or flip a lock. Modifiers are given back, so a long Ctrl or AltGr hold still types.
        let gives_back = hold.is_none_or(|h| h != Hold::Latched && keys::is_modifier(self.trigger));
        if hold.is_some() {
            self.finish(host, ActivationEnd::Cancelled);
        }
        if !gives_back {
            self.held.insert(key.vk);
            return false;
        }
        let mut back = self.give_back();
        self.step = if self.trigger == keys::LEFT_ALT { Step::Other } else { self.step.advance(key.vk) };
        self.held.insert(key.vk);
        back.push(key);
        host.inject(&back);
        true
    }

    /// Ends a pending or held single key and returns what apps must now receive, in order.
    fn give_back(&mut self) -> Vec<KeyStroke> {
        self.phase = Phase::Idle;
        self.step = Step::None;
        let mut back = Vec::with_capacity(3);
        let has_alt_gr_ctrl = self.hidden.iter().any(|k| k.vk == keys::LEFT_CTRL && k.scan == ALT_GR_CTRL_SCAN);
        if self.trigger != keys::LEFT_CTRL && has_alt_gr_ctrl {
            back.extend(self.take_hidden(keys::LEFT_CTRL));
        }
        back.extend(self.take_hidden(self.trigger));
        for key in &back {
            self.held.insert(key.vk);
            self.step = self.step.advance(key.vk);
        }
        back
    }

    fn on_idle_key_down(&mut self, host: &mut impl ActivationHost, key: KeyStroke) -> bool {
        // Releases can be missed while the lock screen or an elevated window has the keyboard.
        for vk in self.held.iter() {
            if !host.is_key_down(vk) {
                self.held.remove(vk);
            }
        }
        if self.held.contains(key.vk) {
            return false;
        }
        if self.held.is_empty() {
            self.step = Step::None;
            let summon = host.summon_key();
            if key.vk == keys::MENU && host.menu_key_enabled() || keys::summon_vk(summon) == Some(key.vk) {
                self.hidden.push(key);
                self.trigger = key.vk;
                if key.vk == keys::PAUSE {
                    self.activate(host, Hold::Latched);
                } else {
                    self.phase = Phase::Pending { awaiting_alt_gr: false };
                }
                return true;
            }
            if key.vk == keys::LEFT_CTRL && key.scan == ALT_GR_CTRL_SCAN && summon == SummonKey::RightAlt {
                self.hidden.push(key);
                self.trigger = key.vk;
                self.phase = Phase::Pending { awaiting_alt_gr: true };
                return true;
            }
        }

        // Right Alt is left out on purpose: on many layouts it is AltGr.
        if self.step == Step::CtrlWin && key.vk == keys::LEFT_ALT {
            self.hidden.push(key);
            self.trigger = key.vk;
            let mask = KeyStroke { vk: keys::MASK, scan: 0, extended: false, up: false };
            host.inject(&[mask, KeyStroke { up: true, ..mask }]);
            self.activate(host, Hold::Keys);
            return true;
        }

        self.step = self.step.advance(key.vk);
        self.held.insert(key.vk);
        false
    }

    fn on_key_up(&mut self, host: &mut impl ActivationHost, key: KeyStroke) -> bool {
        let was_held = self.held.remove(key.vk);
        let press = self.take_hidden(key.vk);

        if self.is_pending() && key.vk == self.trigger {
            // A tap: the key does its own job after all. AltGr's hidden left Ctrl is dropped with it, so nothing is left down.
            self.phase = Phase::Idle;
            if let Some(press) = press {
                host.inject(&[press, key]);
            }
        } else if self.hold() == Some(Hold::Keys) && (was_held || key.vk == self.trigger) {
            self.release(host);
        } else if was_held {
            self.step = if self.step == Step::CtrlWin && keys::is_win(key.vk) { Step::Ctrl } else { Step::Other };
        }
        press.is_some()
    }

    /// Called once a single key has been down for the hold time without anything else happening.
    pub fn on_hold_elapsed(&mut self, host: &mut impl ActivationHost) {
        if self.phase == (Phase::Pending { awaiting_alt_gr: false }) {
            self.activate(host, Hold::Keys);
        }
    }

    fn release(&mut self, host: &mut impl ActivationHost) {
        self.end_stroke(host);
        if let Phase::Active { completed, .. } = self.phase {
            self.finish(host, if completed { ActivationEnd::LassoCompleted } else { ActivationEnd::ReleasedWithoutDrawing });
        }
    }

    /// Lets the user draw one loop without holding the keys.
    pub fn start_drawing(&mut self, host: &mut impl ActivationHost) {
        if self.phase == Phase::Idle {
            self.activate(host, Hold::Keyless);
        }
    }

    /// A right, middle or side button, or the wheel. While a single key is pending it belongs to that key (Ctrl+wheel,
    /// Ctrl+right-click), so the key is given back first and the event is sent again after it; true hides the original.
    pub fn on_other_mouse(&mut self, host: &mut impl ActivationHost) -> bool {
        self.is_pending() && self.give_back_before_mouse(host)
    }

    fn give_back_before_mouse(&mut self, host: &mut impl ActivationHost) -> bool {
        let back = self.give_back();
        if !back.is_empty() {
            host.inject(&back);
        }
        host.replay_mouse();
        true
    }

    pub fn on_left_down(&mut self, host: &mut impl ActivationHost, at: PixelPoint) -> bool {
        self.left_hidden = self.is_active();
        match self.phase {
            Phase::Idle => false,
            Phase::Pending { .. } => self.give_back_before_mouse(host),
            Phase::Active { completed: true, .. } => true,
            Phase::Active { .. } => {
                match host.monitor_at(at) {
                    Some(monitor) => {
                        let at = Stroke::keep_on_monitor(monitor, at);
                        self.stroke = Some(Stroke { points: vec![at], monitor });
                        host.tell(ActivationEvent::Drawing(at));
                    }
                    None => self.finish(host, ActivationEnd::Cancelled),
                }
                true
            }
        }
    }

    pub fn on_move(&mut self, host: &mut impl ActivationHost, at: PixelPoint) {
        let Some(stroke) = &mut self.stroke else { return };
        let at = Stroke::keep_on_monitor(stroke.monitor, at);
        let is_near = |last: &PixelPoint| (at.x - last.x).abs() < MIN_POINT_DISTANCE && (at.y - last.y).abs() < MIN_POINT_DISTANCE;
        if stroke.points.last().is_some_and(is_near) {
            return;
        }
        stroke.points.push(at);
        host.tell(ActivationEvent::Drawing(at));
    }

    pub fn on_left_up(&mut self, host: &mut impl ActivationHost, at: PixelPoint) -> bool {
        self.on_move(host, at);
        self.end_stroke(host);
        std::mem::take(&mut self.left_hidden)
    }

    /// Ends a hold whose key release never reached the hook.
    pub fn check_still_held(&mut self, host: &mut impl ActivationHost) {
        if self.hold().is_some_and(|h| h != Hold::Keyless) && self.held.iter().any(|vk| !host.is_key_down(vk)) {
            self.reset(host);
        }
    }

    /// Forgets all state, for when events were certainly missed.
    pub fn reset(&mut self, host: &mut impl ActivationHost) {
        if self.is_active() {
            self.finish(host, ActivationEnd::Cancelled);
        }
        self.phase = Phase::Idle;
        self.step = Step::None;
        self.held.clear();
        self.hidden.clear();
        self.left_hidden = false;
    }

    fn activate(&mut self, host: &mut impl ActivationHost, hold: Hold) {
        self.phase = Phase::Active { hold, completed: false };
        host.tell(ActivationEvent::Started(host.cursor()));
    }

    /// Judges what was drawn, if anything is being drawn.
    fn end_stroke(&mut self, host: &mut impl ActivationHost) {
        let Some(stroke) = self.stroke.take() else { return };
        let Some(lasso) = lasso::detect(&stroke.points, stroke.monitor) else {
            self.finish(host, ActivationEnd::MissedLoop);
            return;
        };
        host.tell(ActivationEvent::LassoCompleted(lasso));
        // The hold continues until the keys are released, so the user can keep talking about what was circled.
        if let Phase::Active { hold, completed } = &mut self.phase {
            *completed = true;
            if *hold == Hold::Keyless {
                self.finish(host, ActivationEnd::LassoCompleted);
            }
        }
    }

    fn finish(&mut self, host: &mut impl ActivationHost, end: ActivationEnd) {
        self.phase = Phase::Idle;
        self.step = Step::Other;
        self.stroke = None;
        host.tell(ActivationEvent::Ended(end));
    }
}
