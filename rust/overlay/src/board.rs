//! The reference board: a frozen screenshot on which the user moves, deletes, draws and writes what should be different.

pub(crate) mod art;
pub(crate) mod editor;
pub(crate) mod model;
pub(crate) mod view;
pub(crate) mod window;

#[cfg(test)]
mod tests;
