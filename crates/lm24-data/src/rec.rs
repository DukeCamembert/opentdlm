//! Parser of the lap records (`.rec` and `hi.dat`).
//!
//! A `Data\Records\trackNN.rec` has 768 bytes = 6 blocks of 128 (`0x80`). Each block is a category:
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | `+0x00` | `6 × 4` | 6 times (`u32` LE, in 30 Hz ticks) |
//! | `+0x18` | `6 × 16` | 6 names (`char[16]`, padded with NUL) |
//! | `+0x78` | 4 | extra time 1 (`u32` LE) |
//! | `+0x7C` | 4 | extra time 2 (`u32` LE) |
//!
//! The unit of the times is `1/30` of a second. `hi.dat` is the 14 tracks together, obfuscated
//! ([`crate::obfuscation`]).

use std::fmt;
use std::path::Path;

use crate::obfuscation;

/// Size of a block (category), in bytes.
pub const BLOCK_SIZE: usize = 0x80;
/// Number of blocks (categories) per track file.
pub const BLOCKS_PER_FILE: usize = 6;
/// Size of a `trackNN.rec`.
pub const TRACK_FILE_SIZE: usize = BLOCK_SIZE * BLOCKS_PER_FILE; // 768
/// Number of entries (times/names) per block.
pub const ENTRIES_PER_BLOCK: usize = 6;
/// Size of a name, in bytes.
pub const NAME_LEN: usize = 16;
/// Ticks per second of the times (30 Hz).
pub const TICKS_PER_SECOND: u32 = 30;

/// Error opening/parsing a record.
#[derive(Debug)]
pub enum RecError {
    /// The size is not the expected one (a `.rec` = 768; `hi.dat` = a multiple of 768).
    SizeMismatch { expected: usize, current: usize },
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for RecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecError::SizeMismatch { expected, current } => write!(
                f,
                "invalid size: expected {expected} bytes (or a multiple), the file has {current}"
            ),
            RecError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for RecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RecError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for RecError {
    fn from(e: std::io::Error) -> Self {
        RecError::Io(e)
    }
}

/// A record category (128 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordBlock {
    /// The 6 times, in order (usually from the fastest to the slowest), in 30 Hz ticks.
    pub times: [u32; ENTRIES_PER_BLOCK],
    /// The 6 names (raw `char[16]`, padded with NUL).
    pub names: [[u8; NAME_LEN]; ENTRIES_PER_BLOCK],
    /// The 2 extra times (`+0x78`/`+0x7C`), in ticks.
    pub extra: [u32; 2],
}

impl RecordBlock {
    /// Parses a block from 128 bytes.
    fn parse(bytes: &[u8]) -> Self {
        debug_assert_eq!(bytes.len(), BLOCK_SIZE);

        let mut times = [0u32; ENTRIES_PER_BLOCK];
        for (i, t) in times.iter_mut().enumerate() {
            *t = u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        }

        let mut names = [[0u8; NAME_LEN]; ENTRIES_PER_BLOCK];
        for (i, n) in names.iter_mut().enumerate() {
            let off = 0x18 + i * NAME_LEN;
            n.copy_from_slice(&bytes[off..off + NAME_LEN]);
        }

        let extra = [
            u32::from_le_bytes(bytes[0x78..0x7C].try_into().unwrap()),
            u32::from_le_bytes(bytes[0x7C..0x80].try_into().unwrap()),
        ];

        Self {
            times,
            names,
            extra,
        }
    }

    /// Name `i` as text (cut at the first NUL; does not assume valid UTF-8).
    pub fn name(&self, i: usize) -> String {
        name_str(&self.names[i])
    }
}

/// Converts a raw name field (`char[16]`) to text.
pub fn name_str(raw: &[u8; NAME_LEN]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(NAME_LEN);
    String::from_utf8_lossy(&raw[..end]).into_owned()
}

/// Formats a time (in 30 Hz ticks) as `M:SS.CC`, like the game screen.
pub fn format_time(ticks: u32) -> String {
    let centis = u64::from(ticks) * 100 / u64::from(TICKS_PER_SECOND);
    let minutes = centis / 6000;
    let seconds = (centis / 100) % 60;
    let cs = centis % 100;
    format!("{minutes}:{seconds:02}.{cs:02}")
}

/// Parses a `trackNN.rec` (768 bytes) → 6 categories.
pub fn parse_track(data: &[u8]) -> Result<Vec<RecordBlock>, RecError> {
    if data.len() != TRACK_FILE_SIZE {
        return Err(RecError::SizeMismatch {
            expected: TRACK_FILE_SIZE,
            current: data.len(),
        });
    }
    Ok(data
        .chunks_exact(BLOCK_SIZE)
        .map(RecordBlock::parse)
        .collect())
}

/// Reads and parses a `trackNN.rec` from disk.
pub fn open_track(path: impl AsRef<Path>) -> Result<Vec<RecordBlock>, RecError> {
    Ok(parse_track(&std::fs::read(path)?)?)
}

/// Parses `hi.dat` (14 × 768 bytes, obfuscated) → 14 tracks, each with 6 categories.
pub fn parse_hi_scores(data: &[u8]) -> Result<Vec<Vec<RecordBlock>>, RecError> {
    if data.len() % TRACK_FILE_SIZE != 0 {
        return Err(RecError::SizeMismatch {
            expected: TRACK_FILE_SIZE,
            current: data.len(),
        });
    }
    let decoded = obfuscation::toggle_high_bit(data);
    Ok(decoded
        .chunks_exact(TRACK_FILE_SIZE)
        .map(|track| parse_track(track).expect("block of 768 already validated"))
        .collect())
}

/// Reads and parses `hi.dat` from disk.
pub fn open_hi_scores(path: impl AsRef<Path>) -> Result<Vec<Vec<RecordBlock>>, RecError> {
    Ok(parse_hi_scores(&std::fs::read(path)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_block(seed: u32) -> [u8; BLOCK_SIZE] {
        let mut b = [0u8; BLOCK_SIZE];
        for i in 0..ENTRIES_PER_BLOCK {
            b[i * 4..i * 4 + 4].copy_from_slice(&(seed + i as u32).to_le_bytes());
            let name = format!("P{i}");
            let off = 0x18 + i * NAME_LEN;
            b[off..off + name.len()].copy_from_slice(name.as_bytes());
        }
        b[0x78..0x7C].copy_from_slice(&1350u32.to_le_bytes());
        b[0x7C..0x80].copy_from_slice(&2250u32.to_le_bytes());
        b
    }

    #[test]
    fn parses_a_block() {
        let block = RecordBlock::parse(&synth_block(100));
        assert_eq!(block.times, [100, 101, 102, 103, 104, 105]);
        assert_eq!(block.name(0), "P0");
        assert_eq!(block.name(5), "P5");
        assert_eq!(block.extra, [1350, 2250]);
    }

    #[test]
    fn format_time_matches_the_game() {
        assert_eq!(format_time(2164), "1:12.13"); // 2164/30 = 72,13 s
        assert_eq!(format_time(0), "0:00.00");
        assert_eq!(format_time(30), "0:01.00");
        assert_eq!(format_time(1800), "1:00.00");
    }

    #[test]
    fn parses_track_with_six_blocks() {
        let mut data = Vec::new();
        for s in 0..BLOCKS_PER_FILE as u32 {
            data.extend_from_slice(&synth_block(s * 10));
        }
        let blocks = parse_track(&data).unwrap();
        assert_eq!(blocks.len(), BLOCKS_PER_FILE);
        assert_eq!(blocks[0].times[0], 0);
        assert_eq!(blocks[1].times[0], 10);
    }

    #[test]
    fn rejects_wrong_size() {
        assert!(matches!(
            parse_track(&[0u8; 100]),
            Err(RecError::SizeMismatch {
                expected: 768,
                current: 100
            })
        ));
    }

    #[test]
    fn hi_scores_decodes_obfuscation() {
        let mut plain = Vec::new();
        for s in 0..BLOCKS_PER_FILE as u32 {
            plain.extend_from_slice(&synth_block(s));
        }
        let mut obfuscated = plain.clone();
        obfuscation::toggle_high_bit_in_place(&mut obfuscated);

        let tracks = parse_hi_scores(&obfuscated).unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0][0].times, [0, 1, 2, 3, 4, 5]);
    }
}
