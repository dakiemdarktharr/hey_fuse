//! The nine sounds Fuse has, and what makes them.

mod wav;

#[allow(unused_imports)]
pub use wav::WavPlayer;

/// Their files are `sounds/<name>.wav`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SoundId {
    IslandPeek,
    IslandOpen,
    IslandExpand,
    IslandClose,
    SummonHold,
    MenuKey,
    AnalyzeDone,
    ChatSend,
    ChatReply,
}

pub const SOUNDS: [SoundId; 9] = [
    SoundId::IslandPeek,
    SoundId::IslandOpen,
    SoundId::IslandExpand,
    SoundId::IslandClose,
    SoundId::SummonHold,
    SoundId::MenuKey,
    SoundId::AnalyzeDone,
    SoundId::ChatSend,
    SoundId::ChatReply,
];

/// Everything that happens on screen that could make a sound. Most of it stays silent, by the user's choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiMoment {
    /// The pointer enters the island and "Ask Fuse" shows.
    IslandHovered,
    IslandLeft,
    MenuOpened,
    /// The island grows into the review.
    ReviewOpened,
    /// The island takes the shape of any other panel: the wait, an answer, a guide step, done, hello.
    PanelOpened,
    PanelResized,
    /// The island shrinks back to rest.
    IslandClosed,
    /// Enough keys are held and the pointer lights up.
    KeysHeld,
    /// A keycap or any button is pressed.
    ButtonPressed,
    ReviewArrived,
    AnswerArrived,
    /// The user sends an objection to the review.
    ObjectionSent,
    ObjectionAnswered,
    /// The brush paints a guide step's target.
    StepPainted,
    MarksShown,
    /// Something failed and the user is told.
    ErrorShown,
}

impl UiMoment {
    /// Which sound it makes. None: it is silent.
    pub fn sound(self) -> Option<SoundId> {
        Some(match self {
            Self::IslandHovered => SoundId::IslandPeek,
            Self::MenuOpened => SoundId::IslandOpen,
            Self::ReviewOpened => SoundId::IslandExpand,
            Self::IslandClosed => SoundId::IslandClose,
            Self::KeysHeld => SoundId::SummonHold,
            Self::ButtonPressed => SoundId::MenuKey,
            Self::ReviewArrived => SoundId::AnalyzeDone,
            Self::ObjectionSent => SoundId::ChatSend,
            Self::ObjectionAnswered => SoundId::ChatReply,
            _ => return None,
        })
    }
}

/// Plays a sound and returns at once; it never waits for the sound to finish.
pub trait SoundPlayer {
    fn play(&self, id: SoundId, volume: f64);
}

/// Whether Fuse makes sounds, and how loud, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundSettings {
    pub is_on: bool,
    pub volume: f64,
}

/// Turns what happens on screen into sounds, as the user set them.
pub struct Sounds {
    player: Box<dyn SoundPlayer>,
    settings: Box<dyn Fn() -> SoundSettings>,
}

impl Sounds {
    pub fn new(player: impl SoundPlayer + 'static, settings: impl Fn() -> SoundSettings + 'static) -> Self {
        Self { player: Box::new(player), settings: Box::new(settings) }
    }
    pub fn play(&self, moment: UiMoment) {
        let Some(id) = moment.sound() else { return };
        let SoundSettings { is_on, volume } = (self.settings)();
        if is_on && volume > 0.0 {
            self.player.play(id, volume.min(1.0));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use super::*;

    /// Remembers what would have played. No sound reaches the speakers in tests.
    #[derive(Clone, Default)]
    pub struct FakeSound(pub Rc<RefCell<Vec<(SoundId, f64)>>>);

    impl FakeSound {
        pub fn heard(&self) -> Vec<SoundId> {
            self.0.borrow().iter().map(|p| p.0).collect()
        }
    }
    impl SoundPlayer for FakeSound {
        fn play(&self, id: SoundId, volume: f64) {
            self.0.borrow_mut().push((id, volume));
        }
    }

    const MOMENTS: [UiMoment; 16] = [
        UiMoment::IslandHovered,
        UiMoment::IslandLeft,
        UiMoment::MenuOpened,
        UiMoment::ReviewOpened,
        UiMoment::PanelOpened,
        UiMoment::PanelResized,
        UiMoment::IslandClosed,
        UiMoment::KeysHeld,
        UiMoment::ButtonPressed,
        UiMoment::ReviewArrived,
        UiMoment::AnswerArrived,
        UiMoment::ObjectionSent,
        UiMoment::ObjectionAnswered,
        UiMoment::StepPainted,
        UiMoment::MarksShown,
        UiMoment::ErrorShown,
    ];

    #[test]
    fn nine_moments_make_a_sound_each_their_own() {
        let mut used: Vec<_> = MOMENTS.iter().filter_map(|m| m.sound()).collect();
        used.sort();
        assert_eq!(used, SOUNDS);
    }

    #[test]
    fn a_silent_moment_never_plays_and_turning_sound_off_mutes_everything() {
        let player = FakeSound::default();
        let now = Rc::new(Cell::new(SoundSettings { is_on: true, volume: 0.6 }));
        let settings = now.clone();
        let sounds = Sounds::new(player.clone(), move || settings.get());
        MOMENTS.iter().filter(|m| m.sound().is_none()).for_each(|m| sounds.play(*m));
        assert!(player.0.borrow().is_empty());
        sounds.play(UiMoment::ButtonPressed);
        assert_eq!(*player.0.borrow(), [(SoundId::MenuKey, 0.6)]);
        for quiet in [SoundSettings { is_on: false, volume: 0.6 }, SoundSettings { is_on: true, volume: 0.0 }] {
            now.set(quiet);
            MOMENTS.iter().for_each(|m| sounds.play(*m));
        }
        assert_eq!(player.0.borrow().len(), 1);
        now.set(SoundSettings { is_on: true, volume: 3.0 });
        sounds.play(UiMoment::KeysHeld);
        assert_eq!(player.0.borrow()[1], (SoundId::SummonHold, 1.0));
    }
}
