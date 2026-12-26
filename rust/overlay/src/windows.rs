//! Fuse's separate windows: ordinary ones that stand in the taskbar, with Fuse's own look.

pub(crate) mod dialogs;
#[cfg(test)]
mod sheet;
pub(crate) mod title_bar;

fn no_window(error: ::windows::core::Error) -> fuse_contracts::Fail {
    fuse_contracts::Fail::new("Windows did not give Fuse a window to draw in. Restart Fuse.", error.to_string())
}
