//! Finds what is on the screen and where: the app under the pointer, its controls, and the place a model's answer means.
//! Port of the C# module `src/Fuse.Pointing`.

mod app_identity;
mod point_resolver;
mod screen_reader;
mod tree_walk;
mod win;
mod window_stack;

pub use point_resolver::ControlResolver;
pub use screen_reader::{AutomationReader, RECOMMENDED_BUDGET};

use fuse_contracts::{PixelPoint, PixelRect};

/// Pixels between the point and the rectangle; 0 inside it.
fn distance(r: PixelRect, p: PixelPoint) -> f64 {
    let beside = |start: i32, size: i32, at: i32| f64::from((start - at).max(at - (start + size - 1)).max(0));
    let (dx, dy) = (beside(r.x, r.width, p.x), beside(r.y, r.height, p.y));
    (dx * dx + dy * dy).sqrt()
}
