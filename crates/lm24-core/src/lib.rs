//! `lm24-core`: the shared foundations of the *Le Mans 24 Hours* rewrite.
//!
//! Pure Rust (no Bevy, no GPU), with no knowledge of any game file format, so every other
//! crate can depend on it at no cost.
//!
//! - [`game_dir`]: finds the installed game at run time. No game asset ships with this
//!   project; everything is read from the player's own copy.
//! - [`fixed_timestep`]: the fixed-step clock. Physics advances in steps of constant length,
//!   independent of the number of frames drawn. The original race runs at 30 Hz.
//! - [`md5`]: the digest used to check extracted files and the version of `lemans.exe`.
//!
//! ## Crate rules
//!
//! 1. No external dependencies (`std` only).
//! 2. Nothing here knows about `.trk`, `.tex` and so on; that belongs to `lm24-data`.
//! 3. Every constant taken from the original game cites the address it came from in a comment
//!    (e.g. `0x47a5e0`), so it can be checked again.

pub mod fixed_timestep;
pub mod game_dir;
pub mod md5;
