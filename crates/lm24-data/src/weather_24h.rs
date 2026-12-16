//! The weather of the 24 Hours mode: the `track.coN` as the engine sees it (88 `u32`). The meaning
//! of the slots is in [`crate::colour_map`].

use crate::colour::WORDS_PER_FILE;

/// The divisor of the time of day in the chain of `FUN_004669e0`: `86400` (`0x004a2528`).
pub const SECONDS_PER_DAY: u32 = 86400;

/// A `track.coN` as the engine sees it (88 `u32`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkyPalette {
    /// The index `N` of the file (`track.coN`).
    pub index: u32,
    /// The 88 `u32` values (little-endian), in file order.
    pub words: [u32; WORDS_PER_FILE],
}

impl SkyPalette {
    /// The `u32` value of the slot.
    pub fn word(&self, slot: usize) -> Option<u32> {
        self.words.get(slot).copied()
    }
}
