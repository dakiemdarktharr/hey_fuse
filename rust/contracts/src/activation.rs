use crate::{Fail, PixelPoint, PixelRect};

/// A completed loop drawn while the activation keys were held. Open loops are cancelled and never reach this type.
#[derive(Clone, Debug, PartialEq)]
pub struct LassoGesture {
    pub points: Vec<PixelPoint>,
    pub bounds: PixelRect,
    pub monitor: PixelRect,
}

impl LassoGesture {
    /// From this share of the monitor, a loop opens the recreate-and-annotate board instead of suggestions.
    pub const LARGE_FRACTION: f64 = 0.60;

    pub fn screen_fraction(&self) -> f64 {
        if self.monitor.area() == 0 { 0.0 } else { self.bounds.area() as f64 / self.monitor.area() as f64 }
    }
    pub fn is_large(&self) -> bool {
        self.screen_fraction() >= Self::LARGE_FRACTION
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationEnd {
    ReleasedWithoutDrawing,
    LassoCompleted,
    /// Esc, another key, or lost input.
    Cancelled,
    /// A stroke was drawn and let go without closing.
    MissedLoop,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActivationEvent {
    Started(PixelPoint),
    /// Raised while drawing, for the glowing trail.
    Drawing(PixelPoint),
    LassoCompleted(LassoGesture),
    Ended(ActivationEnd),
}

/// Global hold-to-activate input: Ctrl, then Win, then Alt held in that order, or the Menu key held. Its events are [`ActivationEvent`].
pub trait ActivationSource: Send + Sync {
    fn start(&self) -> Result<(), Fail>;
    /// Lets the user draw one loop with the left button alone, as if the keys were held. Raises the same events and ends after
    /// that stroke, or on Esc. Does nothing during a hold.
    fn start_drawing(&self);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_lasso_starts_at_sixty_percent() {
        for (width, large) in [(599, false), (600, true)] {
            let lasso =
                LassoGesture { points: vec![], bounds: PixelRect::new(0, 0, width, 1000), monitor: PixelRect::new(0, 0, 1000, 1000) };
            assert_eq!(lasso.is_large(), large, "{width}");
        }
    }
}
