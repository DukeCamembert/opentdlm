//! `COS.BIN`: the two trigonometry tables of the engine (`Data\COS.BIN`, 16,384 bytes). Read only.
//!
//! Two tables of 4,096 `i16` in Q12, read by `FUN_004533d0` (`0x4533d0`): the first is the sine of
//! the angle (to `0x4b619a`), the second the cosine from the sine, `sqrt(4096² − s²)` (to
//! `0x4b819a`).

use std::f64::consts::PI;
use std::fmt;
use std::path::Path;

/// Number of entries of each table.
pub const ENTRIES: usize = 4096;
/// Size of each table, in bytes (`4096 × i16`).
pub const TABLE_BYTES: usize = ENTRIES * 2; // 8192
/// Total size of `COS.BIN` (2 tables).
pub const FILE_SIZE: usize = TABLE_BYTES * 2; // 16384
/// How many angle units a turn has (`2π`).
pub const UNITS_PER_TURN: i32 = 4096;
/// `π/2` in angle units (the shift that gives the cosine).
pub const QUARTER_TURN: i32 = 1024;
/// Fixed-point scale: `4096` = `1.0` (`Q12`).
pub const ONE_Q12: i16 = 4096;

/// Error opening/parsing `COS.BIN`.
#[derive(Debug)]
pub enum CosError {
    /// The size is not `16384` bytes.
    SizeMismatch { expected: usize, current: usize },
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for CosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CosError::SizeMismatch { expected, current } => write!(
                f,
                "invalid size: expected {expected} bytes (2 tables of 4096 i16), the file has {current}"
            ),
            CosError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for CosError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CosError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for CosError {
    fn from(e: std::io::Error) -> Self {
        CosError::Io(e)
    }
}

/// The two tables of `COS.BIN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CosFile {
    /// Table 1 (read to `0x4b619a`): the sine in `Q12`.
    pub sin: Vec<i16>,
    /// Table 2 (to `0x4b819a`): the cosine from the sine (`sqrt(4096² − s²)`).
    pub cos_of_sin: Vec<i16>,
}

impl CosFile {
    /// Parses the 16,384 bytes of `COS.BIN`.
    pub fn parse(data: &[u8]) -> Result<Self, CosError> {
        if data.len() != FILE_SIZE {
            return Err(CosError::SizeMismatch {
                expected: FILE_SIZE,
                current: data.len(),
            });
        }
        let read = |start: usize| -> Vec<i16> {
            data[start..start + TABLE_BYTES]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect()
        };
        Ok(Self {
            sin: read(0),
            cos_of_sin: read(TABLE_BYTES),
        })
    }

    /// Reads and parses `COS.BIN` from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CosError> {
        Ok(Self::parse(&std::fs::read(path)?)?)
    }

    /// Sine of an angle in `Q12`, like the engine: table 1 indexed by the angle masked to
    /// `0..4095`.
    pub fn sin_q12(&self, angle: i32) -> i16 {
        self.sin[(angle & 0xFFF) as usize]
    }

    /// Cosine of an angle in `Q12`: table 1 shifted by `+1024` (`+π/2`), as `FUN_00453010` does.
    pub fn cos_q12(&self, angle: i32) -> i16 {
        self.sin_q12(angle + QUARTER_TURN)
    }

    /// Cosine from the sine (table 2), with the engine's guard (`FUN_00452860`): outside `0..4096`
    /// it returns `0`.
    pub fn cos_of_sin_q12(&self, sin_q12: i32) -> i16 {
        if (0..UNITS_PER_TURN).contains(&sin_q12) {
            self.cos_of_sin[sin_q12 as usize]
        } else {
            0
        }
    }
}

/// The exact formula of table 1: `floor(4096 × sin(2π·i/4096))`, in `i16`.
pub fn sin_exact_q12(i: usize) -> i16 {
    let x = 2.0 * PI * (i as f64) / (UNITS_PER_TURN as f64);
    (ONE_Q12 as f64 * x.sin()).floor() as i16
}

/// The exact formula of table 2: `floor(sqrt(4096² − i²))`, in `i16`.
pub fn cos_of_sin_exact(i: usize) -> i16 {
    let r = ONE_Q12 as f64;
    (r * r - (i as f64) * (i as f64)).sqrt().floor() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic() -> Vec<u8> {
        let mut v = Vec::with_capacity(FILE_SIZE);
        for i in 0..ENTRIES {
            v.extend_from_slice(&sin_exact_q12(i).to_le_bytes());
        }
        for i in 0..ENTRIES {
            v.extend_from_slice(&cos_of_sin_exact(i).to_le_bytes());
        }
        v
    }

    #[test]
    fn file_has_two_tables_4096() {
        let c = CosFile::parse(&synthetic()).unwrap();
        assert_eq!(c.sin.len(), ENTRIES);
        assert_eq!(c.cos_of_sin.len(), ENTRIES);
    }

    #[test]
    fn sine_has_lap_in_4096() {
        let c = CosFile::parse(&synthetic()).unwrap();
        assert_eq!(c.sin_q12(0), 0);
        assert_eq!(c.sin_q12(QUARTER_TURN), ONE_Q12); // sen(π/2) = 1,0
        assert_eq!(c.sin_q12(2 * QUARTER_TURN), 0); // sen(π) = 0
        assert_eq!(c.sin_q12(3 * QUARTER_TURN), -ONE_Q12); // sen(3π/2) = −1,0
        assert_eq!(c.sin_q12(4096), c.sin_q12(0));
        assert_eq!(c.sin_q12(-1), c.sin_q12(4095));
    }

    #[test]
    fn cosine_and_shifted_sine() {
        let c = CosFile::parse(&synthetic()).unwrap();
        assert_eq!(c.cos_q12(0), ONE_Q12);
        assert_eq!(c.cos_q12(QUARTER_TURN), 0);
        for a in 0..UNITS_PER_TURN {
            assert_eq!(c.cos_q12(a), c.sin_q12(a + QUARTER_TURN));
        }
    }

    #[test]
    fn table_2_and_sine_taken_cosine() {
        let c = CosFile::parse(&synthetic()).unwrap();
        assert_eq!(c.cos_of_sin[0], ONE_Q12);
        assert_eq!(c.cos_of_sin[4095], 90); // sqrt(4096² − 4095²) = 90,5 → 90
        assert_eq!(c.cos_of_sin_q12(4096), 0);
        assert_eq!(c.cos_of_sin_q12(-1), 0);
    }

    #[test]
    fn refuse_wrong_size() {
        assert!(matches!(
            CosFile::parse(&[0u8; 16]),
            Err(CosError::SizeMismatch {
                expected: 16384,
                current: 16
            })
        ));
    }
}
