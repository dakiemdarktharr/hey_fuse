//! Which Fuse this build is, chosen with `--features launch`. The launch edition is the public one: the island and Adjust page, with no
//! Claude, voice, editing or anything else running. The full edition has everything and never updates itself from GitHub, where only
//! the launch edition is published.

pub const IS_LAUNCH: bool = cfg!(feature = "launch");
