//! Looks at a design: what can be measured from its pixels, the signs of generic AI design in a page, and what a model says about it.
//! Port of the C# `Fuse.Design`.

mod advisor;
mod net;
pub mod page_svg;
mod pixel_measure;
mod review_parser;
pub mod slop_check;
mod svg_sanitizer;
mod xml;

pub use advisor::{DesignAdvisor, GUIDE, PRINCIPLES, REVIEW_SCHEMA};
