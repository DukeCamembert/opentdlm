//! The race sound rules (`sound.dll`) and the layout of `Comment.dat`.
//!
//! - Attenuation, pan, pitch adjustment ("doppler") and volume table of `sound.dll` (load base
//!   `0x10000000`).
//! - The sample table: loop flag and reference distance of each sample of `LeMans.sam`.
//! - `Comment.dat`: blocks with an id and, for each of the 6 languages, the names and sizes of the
//!   `.cav` lines.

use std::fmt;
use std::path::Path;

//
// 1. The contract of `sound.dll`
//

//
// 2. The listener, the attenuation, the pan and the delta adjustment
//

/// DirectSound3D is not used: `0x1000f504` is set to 0 in `DLLOpen` (`0x10002772`) and never
/// written again.
pub const USE_DIRECTSOUND_3D: bool = false;

/// Rate (Hz) of the DirectSound primary buffer (`0x100022c8`: 44 100 Hz, 2 channels, 16 bits).
pub const PRIMARY_BUFFER_RATE: u32 = 44100;

/// Distance (engine units) beyond which the sound is no longer at full volume and falls with 1/d;
/// the default of the sample table.
pub const DEFAULT_REFERENCE_DISTANCE: f32 = 5720.0;

/// The speed of sound used by the delta term (`0x10003cea`: `_DAT_1000f518 = 340.0 /
/// distance_factor`).
pub const SOUND_SPEED: f32 = 340.0;

/// The distance factor set by `DLLOpen` (1/143.0, `0x100022a4`).
pub const DISTANCE_FACTOR: f32 = 0.006993_007;

/// The pitch is multiplied by this when the environment is 1 (`0x1000c170`: 0.95).
pub const ENVIRONMENT_ADJUSTMENT: f64 = 0.95;

/// Last index of the volume table (`0x1ffe`, `0x10003855`).
pub const VOLUME_MAXIMUM_INDEX: i32 = 0x1ffe;

/// `DSBVOLUME_MIN` (`0xffffd8f0`), entry 0 of the volume table: silence.
pub const MINIMUM_VOLUME: i32 = -10_000;

/// The volume table (`0x1000f540`, `FUN_10003720`), in hundredths of a decibel: `input[0] = -10000`
/// and the rest from `1000 · log10(i / 8191)`.
pub fn volume_input(i: i32) -> i32 {
    if i <= 0 {
        return MINIMUM_VOLUME;
    }
    (1000.0 * (f64::from(i) / 8192.0).log10()) as i32
}

/// What DirectSound does with the hundredths of a decibel of `SetVolume`/`SetPan`: the wave factor
/// `10^(cdB / 2000)`; `-10000` is silence.
pub fn decibel_factor(hundredths: i32) -> f32 {
    if hundredths <= MINIMUM_VOLUME {
        return 0.0;
    }
    10f64.powf(f64::from(hundredths) / 2000.0) as f32
}

/// The gain of a `sound_PlaySample` voice (`0x10002ec6..0x10002eea` and `FUN_10003830`): an index
/// into the volume table from volume, attenuation, master volume and environment.
pub fn voice_gain(volume: i32, attenuation: f32, master_volume: f32, environment: u32) -> f32 {
    let i = ((volume / 2) as f32 * attenuation * (master_volume * 0.5)) as i32;
    let factor = if environment == 1 { 1.1 } else { ENVIRONMENT_ADJUSTMENT };
    let i = (f64::from(i) * factor) as i32;
    decibel_factor(volume_input(i.min(VOLUME_MAXIMUM_INDEX)))
}

/// The commentator gain (`com_SetVolume`, `0x100018f0`): `SetVolume(table[ftol(v · 8192)])`.
pub fn commentator_gain(v: f32) -> f32 {
    decibel_factor(volume_input((v * 8192.0) as i32))
}

/// The gain of the menu sounds (`frontend.dll` `0x10009923..0x10009948`): `SetVolume(-2000 - ftol(v
/// · -2000))`.
pub fn menu_gain(v: f32) -> f32 {
    decibel_factor(-2000 - (v * -2000.0) as i32)
}

/// The frequency requested for the menu sounds (`0x57e4` Hz).
pub const MENU_FREQUENCY: u32 = 0x57e4;

/// The delta adjustment, the game's "doppler" (`0x10003500`). Takes the change of the distance
/// since the previous frame and returns the pitch factor, limited on both sides.
pub fn delta_adjustment(distance_delta: i32, distance_factor: f32) -> f32 {
    if distance_delta == 0 || !(distance_factor > 0.0) {
        return 1.0;
    }
    let base = SOUND_SPEED / distance_factor;
    let f = distance_delta as f32 / base;
    if !(-0.5..=0.5).contains(&f) {
        return 1.0;
    }
    1.0 - f * 10.0
}

// ---------------------------------------------------------------------------
// 3. O *pitch*
// ---------------------------------------------------------------------------

/// Lowest frequency accepted by the DLL's `SetFrequency` (`0x100038f7`).
pub const MINIMUM_FREQ: u32 = 100;

/// Highest frequency accepted (100 000; `0x100038ff`).
pub const MAXIMUM_FREQ: u32 = 100_000;

/// The frequency clamp of `sound.dll` (`0x100038d0`): `0` = "leave alone"; `1..99` → 100; above 100
/// 000 → 100 000.
pub fn valid_frequency(hz: i32) -> u32 {
    if hz == 0 {
        return 0;
    }
    if hz > MAXIMUM_FREQ as i32 {
        MAXIMUM_FREQ
    } else if hz < MINIMUM_FREQ as i32 {
        MINIMUM_FREQ
    } else {
        hz as u32
    }
}

/// Applies the environment: with `sound_SetEnvironment(1)` the frequency is multiplied by 0.95
/// (`0x100038dc`).
pub fn frequency_with_environment(hz: i32, environment: u32) -> u32 {
    if environment != 1 {
        return valid_frequency(hz);
    }
    valid_frequency((hz as f64 * ENVIRONMENT_ADJUSTMENT) as i32)
}

//
// 4. The sample table of the DLL (loop and distances)
//

/// An entry of the sample table of `sound.dll` (`0x1001a520`, records of `0x60` bytes, indexed by
/// the sample number in `LeMans.sam`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Sample number in `LeMans.sam`.
    pub index: u8,
    /// `+0x08`: 3D, always false (see [`USE_DIRECTSOUND_3D`]).
    pub three_d: bool,
    /// `+0x0c`: the sound repeats (`DSBPLAY_LOOPING`).
    pub repeat: bool,
    /// `+0x10`: the pitch takes the delta adjustment ("doppler").
    pub use_adjustment: bool,
    /// `+0x14`: not identified.
    pub amount: u32,
    /// `+0x18`: reference distance (full volume up to here).
    pub reference_distance: f32,
}

/// Up to this index (exclusive) the sample table uses the defaults (`0x10002390`): repeat, use the
/// adjustment and the default distance.
pub const DEFAULT_SAMPLES: usize = 30;

/// The table's own values (`0x1001b068` = index 30), by index: `(repeat, use_adjustment, amount,
/// distance)`.
pub const OWN_VALUES: &[(u8, bool, bool, u32, f32)] = &[
    (30, false, false, 5, 3432.0),
    (31, true, false, 8, 3432.0),
    (32, false, false, 1, 1430.0),
    (33, true, false, 5, 3432.0),
    (34, true, false, 2, 3432.0),
    (35, true, false, 1, 14300.0),
    (36, false, false, 3, 4290.0),
    (37, false, false, 1, 4290.0),
    (38, false, false, 1, 4290.0),
    (39, false, false, 3, 4290.0),
    (40, true, true, 1, 14300.0),
    (41, true, false, 1, 14300.0),
    (42, false, false, 1, 14300.0),
    (43, false, false, 1, 14300.0),
    (44, false, false, 1, 14300.0),
    (45, false, true, 1, 3432.0),
    (46, false, true, 1, 3432.0),
    (47, false, true, 1, 3432.0),
    (48, true, false, 1, 3432.0),
    (49, false, false, 1, 3432.0),
    (50, true, true, 5, 7150.0),
    (51, true, false, 1, 3432.0),
    (52, false, false, 1, 3432.0),
    (53, true, false, 1, 3432.0),
    (54, false, false, 1, 3432.0),
    (55, false, false, 1, 3432.0),
];

/// The table entry for a sample number of `LeMans.sam`. `None` above the last index (55).
pub fn sample(index: usize) -> Option<Sample> {
    if index > 55 {
        return None;
    }
    let (repeat, use_adjustment, amount, distance) = if index < DEFAULT_SAMPLES {
        (true, true, 1, DEFAULT_REFERENCE_DISTANCE)
    } else {
        let (_, repeat, use_adjustment, amount, distance) =
            *OWN_VALUES.iter().find(|v| v.0 as usize == index)?;
        (repeat, use_adjustment, amount, distance)
    };
    Some(Sample {
        index: index as u8,
        three_d: USE_DIRECTSOUND_3D,
        repeat,
        use_adjustment,
        amount,
        reference_distance: distance,
    })
}

/// The number of each named sample of `LeMans.sam` (the order of the `RIFF` blocks).
pub const SAMPLES_WITH_NAME: &[(&str, usize)] = &[
    ("mid_1", 4),
    ("high_1", 5),
    ("4x4_2_idle", 6),
    ("4x4_2_mid", 7),
    ("4x4_2_idle", 8),
    ("4x4_2_mid", 9),
    ("911_idle", 10),
    ("911_high", 11),
    ("911_mid", 12),
    ("fall_2", 34),
];

// ---------------------------------------------------------------------------
// 5. O `Comment.dat`
// ---------------------------------------------------------------------------

/// Languages of `Comment.dat` (the order of the `switch` in `FUN_10001c30`).
pub const LANGUAGES: usize = 6;

/// The name of each language (index → language).
pub const LANGUAGE_NAMES: [&str; LANGUAGES] = [
    "english",
    "french",
    "german",
    "spanish",
    "italian",
    "portugese",
];

/// The name of each line is a field of 32 bytes.
pub const BYTE_NAME: usize = 32;

/// The value with which Microsoft's debug runtime fills the rest of the name field (uninitialised
/// memory).
pub const FILL: u8 = 0xCD;

/// A line of the index: the `.cav` name and its size in that language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The `u32` right before the name field.
    pub size: u32,
    /// The file name (e.g. `a01.cav`).
    pub name: String,
}

/// A block of `Comment.dat`: an `id` and the lines, by language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The `u32` of the block (96…100 in the real file).
    pub id: u32,
    /// The lines of each language (see [`LANGUAGE_NAMES`]).
    pub by_language: [Vec<Line>; LANGUAGES],
}

/// Where `Comment.dat` does not close.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentError {
    /// The file ended in the middle of a field.
    Short {
        /// Byte where it was going to read.
        offset: usize,
        /// How many bytes were missing.
        miss: usize,
        /// How many were left.
        remain: usize,
    },
    /// A name field is not `name` + `0x00` + `0xCD…`.
    InvalidName {
        /// The block.
        block: usize,
        /// The language.
        language: usize,
        /// The byte of the field.
        offset: usize,
    },
    /// The file could not be read.
    Io {
        /// The error message.
        message: String,
    },
    /// The walk did not end at the end of the file.
    DoNotClose {
        /// How many bytes were consumed.
        consumed: usize,
        /// The file size.
        total: usize,
    },
}

impl fmt::Display for CommentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommentError::Short {
                offset,
                miss,
                remain,
            } => write!(
                f,
                "the file ended at {offset:#X}: {miss} bytes missing and {remain} left"
            ),
            CommentError::InvalidName {
                block,
                language,
                offset,
            } => write!(
                f,
                "invalid name field at {offset:#X} (block {block}, language {language})"
            ),
            CommentError::DoNotClose { consumed, total } => write!(
                f,
                "the walk consumed {consumed} bytes and the file has {total}"
            ),
            CommentError::Io { message } => write!(f, "could not read: {message}"),
        }
    }
}

impl std::error::Error for CommentError {}

/// A name field: `name` + `0x00` + `0xCD…` up to 32 bytes.
fn field_name(field: &[u8]) -> Option<String> {
    let z = field.iter().position(|&c| c == 0)?;
    if z == 0 {
        return None;
    }
    if !field[z + 1..].iter().all(|&c| c == FILL) {
        return None;
    }
    let name = std::str::from_utf8(&field[..z]).ok()?;
    if !name
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'.')
    {
        return None;
    }
    Some(name.to_string())
}

/// Reads a little-endian `u32` and advances.
fn read_u32(data: &[u8], p: &mut usize) -> Result<u32, CommentError> {
    let b = data.get(*p..*p + 4).ok_or(CommentError::Short {
        offset: *p,
        miss: 4,
        remain: data.len().saturating_sub(*p),
    })?;
    *p += 4;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The index `Comment.dat` (the layout of `FUN_10001f90`); the parse must end exactly at the end of
/// the file.
#[derive(Debug, Clone)]
pub struct CommentIndex {
    blocks: Vec<Block>,
}

impl CommentIndex {
    /// Reads the `Comment.dat` of the installation.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CommentError> {
        let data = std::fs::read(path).map_err(|e| CommentError::Io {
            message: e.to_string(),
        })?;
        Self::parse(&data)
    }

    /// Parses bytes already in memory.
    pub fn parse(data: &[u8]) -> Result<Self, CommentError> {
        let mut p = 0usize;
        let n_blocks = read_u32(data, &mut p)? as usize;
        let mut blocks = Vec::with_capacity(n_blocks.min(4096));
        for b in 0..n_blocks {
            let id = read_u32(data, &mut p)?;
            let mut by_language: [Vec<Line>; LANGUAGES] = std::array::from_fn(|_| Vec::new());
            for (language, lines) in by_language.iter_mut().enumerate() {
                let n = read_u32(data, &mut p)? as usize;
                for _ in 0..n {
                    let size = read_u32(data, &mut p)?;
                    let field = data.get(p..p + BYTE_NAME).ok_or(CommentError::Short {
                        offset: p,
                        miss: BYTE_NAME,
                        remain: data.len().saturating_sub(p),
                    })?;
                    let name = field_name(field).ok_or(CommentError::InvalidName {
                        block: b,
                        language,
                        offset: p,
                    })?;
                    p += BYTE_NAME;
                    lines.push(Line { size, name });
                }
            }
            blocks.push(Block { id, by_language });
        }
        if p != data.len() {
            return Err(CommentError::DoNotClose {
                consumed: p,
                total: data.len(),
            });
        }
        Ok(CommentIndex { blocks })
    }

    /// The blocks, in file order.
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// How many lines a language has.
    pub fn language_lines(&self, language: usize) -> usize {
        self.blocks
            .iter()
            .map(|b| b.by_language.get(language).map_or(0, Vec::len))
            .sum()
    }

    /// The first line with this name (in a language).
    pub fn search(&self, language: usize, name: &str) -> Option<&Line> {
        self.blocks
            .iter()
            .filter_map(|b| b.by_language.get(language))
            .flatten()
            .find(|f| f.name.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn volume_table_and_root() {
        assert_eq!(volume_input(0), -10_000);
        assert_eq!(volume_input(8192), 0);
        assert_eq!(volume_input(4096), -301);
        assert_eq!(volume_input(819), -1000);
        assert_eq!(decibel_factor(-10_000), 0.0);
        assert!((decibel_factor(-301) - 0.7071).abs() < 1e-3);
    }

    #[test]
    fn voice_gain_follows_play_sample() {
        let g = |i: i32| decibel_factor(volume_input(i));
        assert_eq!(voice_gain(0x4000, 1.0, 1.0, 0), g(3891));
        assert_eq!(voice_gain(0x4000, 1.0, 1.0, 1), g(4505));
        assert_eq!(voice_gain(0x4000, 0.5, 1.0, 0), g(1945));
        assert_eq!(voice_gain(0x20000, 1.0, 1.0, 0), g(0x1ffe), "the clamp");
        assert_eq!(voice_gain(0x4000, 0.0, 1.0, 0), 0.0);
        assert_eq!(voice_gain(1, 1.0, 1.0, 0), 0.0, "1/2 = 0 in integers");
        assert_eq!(voice_gain(-100, 1.0, 1.0, 0), 0.0);
    }

    #[test]
    fn commentator_and_menu_has_its_count() {
        assert_eq!(commentator_gain(1.0), 1.0);
        assert_eq!(commentator_gain(0.0), 0.0);
        assert!((commentator_gain(0.25) - 0.5).abs() < 2e-3);
        assert_eq!(menu_gain(1.0), 1.0);
        assert!((menu_gain(0.5) - decibel_factor(-1000)).abs() < 1e-6);
        assert!((menu_gain(0.0) - 0.1).abs() < 1e-6);
    }


    #[test]
    fn without_delta_adjustment_is_neutral() {
        assert_eq!(delta_adjustment(0, DISTANCE_FACTOR), 1.0);
    }

    #[test]
    fn delta_adjustment_moves_away_and_approaches_from_1_and_refuses_exaggeration() {
        let base = SOUND_SPEED / DISTANCE_FACTOR; // 48 618,6
        let near = delta_adjustment(-(base * 0.01) as i32, DISTANCE_FACTOR);
        let far = delta_adjustment((base * 0.01) as i32, DISTANCE_FACTOR);
        assert!(near > 1.0, "approaching should raise it: {near}");
        assert!(far < 1.0, "moving away should lower it: {far}");
        assert!((near - 1.1).abs() < 0.01, "{near}");
        assert!((far - 0.9).abs() < 0.01, "{far}");
        assert_eq!(
            delta_adjustment((base * 0.6) as i32, DISTANCE_FACTOR),
            1.0
        );
        assert_eq!(
            delta_adjustment(-(base * 0.6) as i32, DISTANCE_FACTOR),
            1.0
        );
    }

    // ----- o pitch -----------------------------------------------------

    #[test]
    fn frequency_follows_dll_stop_rules() {
        assert_eq!(valid_frequency(0), 0);
        assert_eq!(valid_frequency(1), 100);
        assert_eq!(valid_frequency(99), 100);
        assert_eq!(valid_frequency(100), 100);
        assert_eq!(valid_frequency(16_000), 16_000);
        assert_eq!(valid_frequency(100_000), 100_000);
        assert_eq!(valid_frequency(100_001), 100_000);
        assert_eq!(valid_frequency(i32::MAX), 100_000);
    }

    #[test]
    fn environment_lowers_pitch_95_per_hundred() {
        assert_eq!(frequency_with_environment(16_000, 0), 16_000);
        assert_eq!(frequency_with_environment(16_000, 1), 15_200);
    }


    #[test]
    fn engine_samples_are_in_default_group_and_repeat() {
        // 4 e 5 = `mid_1`/`high_1`; 10/11/12 = `911_idle`/`911_high`/`911_mid`.
        for index_name in SAMPLES_WITH_NAME {
            let (name, i) = *index_name;
            let a = sample(i).expect("known sample");
            assert!(!a.three_d, "{name} cannot be 3D");
            if i < DEFAULT_SAMPLES {
                assert!(a.repeat, "{name} ({i}) should repeat");
                assert_eq!(a.reference_distance, DEFAULT_REFERENCE_DISTANCE);
            }
        }
        assert!(sample(10).unwrap().repeat);
        assert!(sample(11).unwrap().repeat);
        assert!(sample(12).unwrap().repeat);
        assert!(sample(34).unwrap().repeat);
        assert_eq!(sample(34).unwrap().reference_distance, 3432.0);
        assert!(!sample(34).unwrap().use_adjustment);
    }

    #[test]
    fn sample_table_and_exact_that_was_measured() {
        assert_eq!(sample(0).unwrap().amount, 1);
        assert_eq!(sample(29).unwrap().reference_distance, 5720.0);
        assert_eq!(sample(30).unwrap().reference_distance, 3432.0);
        assert_eq!(sample(32).unwrap().reference_distance, 1430.0);
        assert_eq!(sample(42).unwrap().reference_distance, 14300.0);
        assert_eq!(sample(43).unwrap().reference_distance, 14300.0);
        assert!(sample(56).is_none());
    }

    // ----- o `Comment.dat` ---------------------------------------------

    fn fake(n_blocks: u32, id: u32, lines: &[&str]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&n_blocks.to_le_bytes());
        for _ in 0..n_blocks {
            v.extend_from_slice(&id.to_le_bytes());
            for language in 0..LANGUAGES {
                let n = if language == 0 { lines.len() as u32 } else { 0 };
                v.extend_from_slice(&n.to_le_bytes());
                if language == 0 {
                    for name in lines {
                        v.extend_from_slice(&7u32.to_le_bytes());
                        let mut field = [FILL; BYTE_NAME];
                        field[..name.len()].copy_from_slice(name.as_bytes());
                        field[name.len()] = 0;
                        v.extend_from_slice(&field);
                    }
                }
            }
        }
        v
    }

    #[test]
    fn toy_comment_dat_closes_and_reads_that_written() {
        let data = fake(2, 100, &["a01.cav", "a02.cav"]);
        let idx = CommentIndex::parse(&data).expect("should close");
        assert_eq!(idx.blocks().len(), 2);
        assert_eq!(idx.language_lines(0), 4);
        assert_eq!(idx.blocks()[0].id, 100);
        let f = idx.search(0, "A01.CAV").expect("finds it ignoring case");
        assert_eq!(f.size, 7);
    }

    #[test]
    fn one_byte_to_more_makes_route_do_not_close() {
        let mut data = fake(1, 100, &["a01.cav"]);
        data.push(0xCD);
        match CommentIndex::parse(&data) {
            Err(CommentError::DoNotClose { consumed, total }) => {
                assert_eq!(total, data.len());
                assert_eq!(consumed + 1, total);
            }
            other => panic!("expected the 'does not close' error, got {other:?}"),
        }
    }

    #[test]
    fn one_short_cut_file() {
        let data = fake(1, 100, &["a01.cav"]);
        let was_cut = &data[..data.len() - 10];
        match CommentIndex::parse(was_cut) {
            Err(CommentError::Short { .. }) => {}
            other => panic!("expected the 'short' error, got {other:?}"),
        }
    }

    #[test]
    fn one_spoiled_name_field_is_caught() {
        let mut data = fake(1, 100, &["a01.cav"]);
        data[16 + BYTE_NAME - 1] = 0x41;
        match CommentIndex::parse(&data) {
            Err(CommentError::InvalidName { .. }) => {}
            other => panic!("expected the 'invalid name' error, got {other:?}"),
        }
    }
}
