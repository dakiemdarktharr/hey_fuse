//! Moves the real mouse and types on the real keyboard. Places are physical screen pixels.
//! After freefall's clients/windows/src/win/input.rs (MIT).

use std::thread;
use std::time::{Duration, Instant};

use fuse_contracts::{Cancel, Fail, Outcome, PixelPoint};

use crate::keys::{self, Key};
use crate::lines::MouseButton;
use crate::win;
use crate::win::clipboard::{self, Copied};

pub trait Hand {
    fn move_to(&mut self, to: PixelPoint, cancel: &Cancel) -> Outcome<()>;
    fn click(&mut self, at: PixelPoint, button: MouseButton, count: usize, shift: bool, cancel: &Cancel) -> Outcome<()>;
    fn drag(&mut self, from: PixelPoint, to: PixelPoint, shift: bool, cancel: &Cancel) -> Outcome<()>;
    fn scroll(&mut self, at: PixelPoint, right: i32, down: i32, cancel: &Cancel) -> Outcome<()>;
    fn write(&mut self, text: &str, cancel: &Cancel) -> Outcome<()>;
    fn press(&mut self, keys: &[Key], cancel: &Cancel) -> Outcome<()>;
    /// Puts text on the clipboard, presses Ctrl+V, and gives the user back what they had copied.
    fn paste(&mut self, text: &str, cancel: &Cancel) -> Outcome<()>;
    /// Lets go of everything that may still be down. Safe to call at any time.
    fn let_go(&mut self);
}

/// One thing the mouse or keyboard does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Move(PixelPoint),
    Button {
        button: MouseButton,
        down: bool,
    },
    /// Up is positive, as Windows has it.
    Wheel(i32),
    /// Right is positive.
    SidewaysWheel(i32),
    Key {
        key: Key,
        down: bool,
    },
    /// One UTF-16 unit of typed text, whatever key it is on.
    Letter {
        unit: u16,
        down: bool,
    },
}

/// The mouse, the keyboard, the clipboard and time. Tests keep what is done instead of doing it.
pub trait Desk: Send {
    fn cursor(&self) -> PixelPoint;
    /// Fails, with a detail for the log, when Windows did not take every event.
    fn send(&mut self, events: &[Event]) -> Result<(), String>;
    fn pause(&mut self, time: Duration, cancel: &Cancel) -> Outcome<()>;
    /// None when nothing was copied, or nothing Fuse can put back.
    fn copied(&mut self) -> Result<Option<Copied>, String>;
    fn copy(&mut self, what: &Copied) -> Result<(), String>;
    /// Copies `theirs`, or leaves nothing copied when there is none, but only while `ours` is still what was copied last.
    fn put_back(&mut self, ours: &str, theirs: Option<&Copied>) -> Result<(), String>;
}

pub struct RealDesk;

impl Desk for RealDesk {
    fn cursor(&self) -> PixelPoint {
        win::cursor()
    }
    fn send(&mut self, events: &[Event]) -> Result<(), String> {
        win::send(events)
    }
    fn pause(&mut self, time: Duration, cancel: &Cancel) -> Outcome<()> {
        cancel.sleep(time)
    }
    fn copied(&mut self) -> Result<Option<Copied>, String> {
        patiently(clipboard::copied)
    }
    fn copy(&mut self, what: &Copied) -> Result<(), String> {
        patiently(|| clipboard::set(what))
    }
    fn put_back(&mut self, ours: &str, theirs: Option<&Copied>) -> Result<(), String> {
        patiently(|| clipboard::replace(ours, theirs))
    }
}

/// The clipboard belongs to one program at a time, usually for a moment only.
fn patiently<T>(mut attempt: impl FnMut() -> windows::core::Result<T>) -> Result<T, String> {
    for _ in 0..8 {
        if let Ok(done) = attempt() {
            return Ok(done);
        }
        thread::sleep(Duration::from_millis(60));
    }
    attempt().map_err(|e| e.message())
}

const WHEEL_NOTCH: i32 = 120;
/// How long an app may take to read the clipboard before what the user had copied goes back on it.
const CLIPBOARD_READ: Duration = Duration::from_millis(2500);

const fn ms(time: u64) -> Duration {
    Duration::from_millis(time)
}

pub struct WindowsHand<D: Desk = RealDesk> {
    desk: D,
    keys_down: Vec<Key>,
    button_down: Option<MouseButton>,
}

impl WindowsHand {
    pub fn new() -> Self {
        Self::at(RealDesk)
    }
}

impl<D: Desk> WindowsHand<D> {
    fn at(desk: D) -> Self {
        Self { desk, keys_down: vec![], button_down: None }
    }

    fn send(&mut self, events: &[Event]) -> Outcome<()> {
        const REFUSED: &str =
            "Windows didn't let Fuse use the mouse and keyboard here. If the app runs as administrator, open it normally, then try again.";
        self.desk.send(events).map_err(|why| Fail::new(REFUSED, why))
    }

    // What goes down is noted before it is sent and what comes up after, so nothing that may be down is ever forgotten.

    fn button(&mut self, button: MouseButton, down: bool) -> Outcome<()> {
        if down {
            self.button_down = Some(button);
        }
        self.send(&[Event::Button { button, down }])?;
        if !down {
            self.button_down = None;
        }
        Ok(())
    }

    fn key(&mut self, key: Key, down: bool) -> Outcome<()> {
        if down && !self.keys_down.contains(&key) {
            self.keys_down.push(key);
        }
        self.send(&[Event::Key { key, down }])?;
        if !down {
            self.keys_down.retain(|held| *held != key);
        }
        Ok(())
    }

    fn hold_shift(&mut self, shift: bool, down: bool) -> Outcome<()> {
        if shift { self.key(keys::SHIFT, down) } else { Ok(()) }
    }
}

fn clipboard_is_held(why: String) -> Fail {
    Fail::new("Another app is holding the clipboard, so Fuse couldn't paste. Try again.", why)
}

impl<D: Desk> Hand for WindowsHand<D> {
    fn move_to(&mut self, to: PixelPoint, cancel: &Cancel) -> Outcome<()> {
        let from = self.desk.cursor();
        let (dx, dy) = (f64::from(to.x) - f64::from(from.x), f64::from(to.y) - f64::from(from.y));
        // Slow enough to follow with the eye, quick enough not to wait for.
        let steps = ((dx.hypot(dy) / 45.0) as i32).clamp(1, 24);
        for i in 1..=steps {
            cancel.check()?;
            let t = f64::from(i) / f64::from(steps);
            let eased = t * t * (3.0 - 2.0 * t);
            let part = |from: i32, distance: f64| (f64::from(from) + distance * eased).round_ties_even() as i32;
            self.send(&[Event::Move(PixelPoint::new(part(from.x, dx), part(from.y, dy)))])?;
            if i < steps {
                self.desk.pause(ms(12), cancel)?;
            }
        }
        self.desk.pause(ms(40), cancel)
    }

    fn click(&mut self, at: PixelPoint, button: MouseButton, count: usize, shift: bool, cancel: &Cancel) -> Outcome<()> {
        self.move_to(at, cancel)?;
        self.hold_shift(shift, true)?;
        for i in 0..count {
            if i > 0 {
                self.desk.pause(ms(70), cancel)?;
            }
            self.button(button, true)?;
            self.desk.pause(ms(35), cancel)?;
            self.button(button, false)?;
        }
        self.hold_shift(shift, false)
    }

    fn drag(&mut self, from: PixelPoint, to: PixelPoint, shift: bool, cancel: &Cancel) -> Outcome<()> {
        self.move_to(from, cancel)?;
        self.hold_shift(shift, true)?;
        self.button(MouseButton::Left, true)?;
        // Apps start a drag only after a short hold.
        self.desk.pause(ms(120), cancel)?;
        self.move_to(to, cancel)?;
        self.desk.pause(ms(120), cancel)?;
        self.button(MouseButton::Left, false)?;
        self.hold_shift(shift, false)
    }

    fn scroll(&mut self, at: PixelPoint, right: i32, down: i32, cancel: &Cancel) -> Outcome<()> {
        self.move_to(at, cancel)?;
        for i in 0..right.abs().max(down.abs()) {
            cancel.check()?;
            if i < down.abs() {
                self.send(&[Event::Wheel(-down.signum() * WHEEL_NOTCH)])?;
            }
            if i < right.abs() {
                self.send(&[Event::SidewaysWheel(right.signum() * WHEEL_NOTCH)])?;
            }
            self.desk.pause(ms(30), cancel)?;
        }
        Ok(())
    }

    fn write(&mut self, text: &str, cancel: &Cancel) -> Outcome<()> {
        for unit in text.replace("\r\n", "\n").encode_utf16() {
            cancel.check()?;
            match u8::try_from(unit) {
                Ok(b'\n') => self.press(&[keys::ENTER], cancel)?,
                Ok(b'\t') => self.press(&[keys::TAB], cancel)?,
                _ => self.send(&[Event::Letter { unit, down: true }, Event::Letter { unit, down: false }])?,
            }
            self.desk.pause(ms(9), cancel)?;
        }
        Ok(())
    }

    fn press(&mut self, keys: &[Key], cancel: &Cancel) -> Outcome<()> {
        for key in keys {
            self.key(*key, true)?;
        }
        self.desk.pause(ms(35), cancel)?;
        for key in keys.iter().rev() {
            self.key(*key, false)?;
        }
        Ok(())
    }

    fn paste(&mut self, text: &str, cancel: &Cancel) -> Outcome<()> {
        let before = self.desk.copied().map_err(clipboard_is_held)?;
        self.desk.copy(&Copied::in_passing(text)).map_err(clipboard_is_held)?;
        let since = Instant::now();
        let pasted = self.press(&[keys::CTRL, keys::V], cancel).and_then(|()| self.desk.pause(CLIPBOARD_READ, cancel));
        if pasted == Err(Fail::Cancelled) && since.elapsed().is_zero() {
            // The keys were pressed. Put back now, the app might paste what the user had copied into the design instead.
            self.let_go();
            let _ = self.desk.pause(CLIPBOARD_READ.saturating_sub(since.elapsed()), &Cancel::new());
        }
        // Also after a stop. Losing what the user had copied is worth telling before anything else.
        self.desk.put_back(text, before.as_ref()).map_err(clipboard_is_held)?;
        pasted
    }

    fn let_go(&mut self) {
        // Windows refusing here leaves nothing better to do; the next key the user presses clears it.
        if let Some(button) = self.button_down.take() {
            let _ = self.send(&[Event::Button { button, down: false }]);
        }
        for key in std::mem::take(&mut self.keys_down) {
            let _ = self.send(&[Event::Key { key, down: false }]);
        }
    }
}

impl<D: Desk> Drop for WindowsHand<D> {
    fn drop(&mut self) {
        self.let_go();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is sent to Windows, so the user's mouse, keyboard and clipboard stay theirs.
    #[derive(Default)]
    struct Paper {
        sent: Vec<Event>,
        clipboard: Option<Copied>,
        /// What the clipboard held each time Ctrl+V was pressed.
        pasted: Vec<Option<Copied>>,
        refuses: bool,
        /// Cancelled when the left button goes down.
        stops_at_button: Option<Cancel>,
        /// Copied by the user while Fuse waits for the app to paste.
        user_copies: Option<Copied>,
        /// Cancelled when a wait of this length begins.
        stops_at_pause: Option<(Duration, Cancel)>,
        /// The waits that went on to their end.
        waited: Vec<Wait>,
    }

    /// How long, what was on the clipboard, and whether V was up again.
    type Wait = (Duration, Option<Copied>, bool);

    impl Desk for Paper {
        fn cursor(&self) -> PixelPoint {
            PixelPoint::new(0, 0)
        }
        fn send(&mut self, events: &[Event]) -> Result<(), String> {
            if self.refuses {
                return Err("none taken".into());
            }
            self.sent.extend(events);
            if events.contains(&Event::Button { button: MouseButton::Left, down: true })
                && let Some(stop) = &self.stops_at_button
            {
                stop.cancel();
            }
            if events.contains(&Event::Key { key: keys::V, down: true }) {
                self.pasted.push(self.clipboard.clone());
            }
            Ok(())
        }
        fn pause(&mut self, time: Duration, cancel: &Cancel) -> Outcome<()> {
            if time == CLIPBOARD_READ && self.user_copies.is_some() {
                self.clipboard = self.user_copies.take();
            }
            if let Some((_, stop)) = self.stops_at_pause.as_ref().filter(|(at, _)| *at == time) {
                stop.cancel();
            }
            cancel.check()?;
            self.waited.push((time, self.clipboard.clone(), self.sent.contains(&Event::Key { key: keys::V, down: false })));
            Ok(())
        }
        fn copied(&mut self) -> Result<Option<Copied>, String> {
            Ok(self.clipboard.clone())
        }
        fn copy(&mut self, what: &Copied) -> Result<(), String> {
            self.clipboard = Some(what.clone());
            Ok(())
        }
        fn put_back(&mut self, ours: &str, theirs: Option<&Copied>) -> Result<(), String> {
            if self.clipboard.as_ref().is_some_and(|now| now.text.as_deref() == Some(ours)) {
                self.clipboard = theirs.cloned();
            }
            Ok(())
        }
    }

    fn at(x: i32, y: i32) -> PixelPoint {
        PixelPoint::new(x, y)
    }

    #[test]
    fn a_stopped_drag_lets_go_of_the_button_and_the_key() {
        let stop = Cancel::new();
        let mut hand = WindowsHand::at(Paper { stops_at_button: Some(stop.clone()), ..Default::default() });
        assert_eq!(hand.drag(at(1, 1), at(500, 500), true, &stop), Err(Fail::Cancelled));
        hand.let_go();
        let up = [Event::Button { button: MouseButton::Left, down: false }, Event::Key { key: keys::SHIFT, down: false }];
        assert!(hand.desk.sent.ends_with(&up), "{:?}", hand.desk.sent);
        let count = hand.desk.sent.len();
        hand.let_go();
        assert_eq!(hand.desk.sent.len(), count);
    }

    #[test]
    fn windows_refusing_is_said_plainly() {
        let mut hand = WindowsHand::at(Paper { refuses: true, ..Default::default() });
        match hand.press(&[keys::ENTER], &Cancel::new()) {
            Err(Fail::Because { message, .. }) => assert!(message.contains("administrator")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_mouse_arrives_and_everything_pressed_comes_up_again() {
        let mut hand = WindowsHand::at(Paper::default());
        let go_on = Cancel::new();
        hand.click(at(300, 400), MouseButton::Right, 2, true, &go_on).unwrap();
        hand.scroll(at(10, 10), 1, -2, &go_on).unwrap();
        hand.write("ả\r\n", &go_on).unwrap();
        assert!(hand.keys_down.is_empty() && hand.button_down.is_none());
        let sent = &hand.desk.sent;
        assert!(sent.contains(&Event::Move(at(300, 400))));
        let count = |event| sent.iter().filter(|e| **e == event).count();
        assert_eq!(count(Event::Button { button: MouseButton::Right, down: true }), 2);
        assert_eq!((count(Event::Wheel(120)), count(Event::SidewaysWheel(120))), (2, 1));
        assert_eq!((count(Event::Letter { unit: 0x1EA3, down: true }), count(Event::Key { key: keys::ENTER, down: true })), (1, 1));
    }

    #[test]
    fn a_paste_gives_the_user_their_own_text_back() {
        let theirs = Copied::unmarked("theirs");
        let paper = || Paper { clipboard: Some(theirs.clone()), ..Default::default() };
        let mut hand = WindowsHand::at(paper());
        hand.paste("<svg/>", &Cancel::new()).unwrap();
        assert_eq!(hand.desk.pasted.iter().flatten().filter_map(|c| c.text.as_deref()).collect::<Vec<_>>(), ["<svg/>"]);
        assert_eq!(hand.desk.clipboard.as_ref(), Some(&theirs));

        // Also when stopped half-way.
        let mut hand = WindowsHand::at(paper());
        let stop = Cancel::new();
        stop.cancel();
        assert_eq!(hand.paste("<svg/>", &stop), Err(Fail::Cancelled));
        assert_eq!(hand.desk.clipboard.as_ref(), Some(&theirs));

        // But not over something they copied since.
        let mut hand = WindowsHand::at(Paper { user_copies: Some(Copied::unmarked("newer")), ..paper() });
        hand.paste("<svg/>", &Cancel::new()).unwrap();
        assert_eq!(hand.desk.clipboard, Some(Copied::unmarked("newer")));
    }

    #[test]
    fn a_paste_the_user_interrupts_still_reaches_an_app_that_reads_late() {
        let theirs = Copied::unmarked("theirs");
        // Stopped while the keys are down, or while the app may still be reading.
        for at in [ms(35), CLIPBOARD_READ] {
            let stop = Cancel::new();
            let paper = Paper { clipboard: Some(theirs.clone()), stops_at_pause: Some((at, stop.clone())), ..Default::default() };
            let mut hand = WindowsHand::at(paper);
            assert_eq!(hand.paste("<svg/>", &stop), Err(Fail::Cancelled));
            let (time, held, is_up) = hand.desk.waited.last().cloned().unwrap();
            assert!(time > CLIPBOARD_READ - ms(1000) && is_up);
            assert_eq!(held, Some(Copied::in_passing("<svg/>")));
            assert_eq!(hand.desk.clipboard.as_ref(), Some(&theirs));
        }
    }

    #[test]
    fn what_fuse_pastes_does_not_stay_when_nothing_can_be_put_back() {
        let mut hand = WindowsHand::at(Paper::default());
        hand.paste("<svg/>", &Cancel::new()).unwrap();
        assert_eq!(hand.desk.pasted.len(), 1);
        assert_eq!(hand.desk.clipboard, None);
    }

    #[test]
    fn a_secret_copy_stays_out_of_the_clipboard_history_and_so_does_what_fuse_pastes() {
        let secret = Copied::in_passing("hunter2");
        let mut hand = WindowsHand::at(Paper { clipboard: Some(secret.clone()), ..Default::default() });
        hand.paste("<svg/>", &Cancel::new()).unwrap();
        assert_eq!(hand.desk.pasted, [Some(Copied::in_passing("<svg/>"))]);
        assert_eq!(hand.desk.clipboard, Some(secret));
    }
}
