//! The car settings: the `.car` files and the `.cl` (the list of cars), in `Data\lmcars\`. Read
//! only.
//!
//! A `.car` is a sequence of little-endian `i32`: 27 fields (108 bytes) in the newer `LMCARnn.car`
//! and 26 (104 bytes) in `default.car` and the older ones. `FUN_00485880` (`0x485880`, "LOAD CAR
//! SETTINGS") reads it. What each field does is in [`crate::car_fields`].
//!
//! The `.cl` is text: groups of a count, car numbers and a label line.

use std::fmt;
use std::path::Path;

/// Number of fields of the large `.car`.
pub const FIELDS: usize = 27;
/// Size of a large `.car`, in bytes (`27 × 4`).
pub const FILE_BYTES: usize = FIELDS * 4; // 108
/// Size of a small `.car`, in bytes (`26 × 4`).
pub const SHORT_FILE_BYTES: usize = FILE_BYTES - 4; // 104
/// The value with which the reader replaces an out-of-range field 26 (`1.0` in `Q12`).
pub const RESET_VALUE: i32 = 0x1000;

/// The minimum of each field (table `0xA227D0`, offset `+0x00`).
pub const MIN: [i32; FIELDS] = [
    2, 40_960, 40_960, -61_440, 28_672, 28_672, 0, 1_000, 5, 0, 0, 61_440, 4_096, 4_096, 0, 1_024,
    1_024, 1_024, 1_024, 1_024, 1_024, 4_096, 20_480_000, 20_480_000, 12_288_000, 0, 2_048,
];

/// The maximum of each field (the same table, `+0x04`).
pub const MAX: [i32; FIELDS] = [
    6, 122_880, 122_880, 102_400, 57_344, 57_344, 2, 1_200, 1_024, 4_095, 3, 294_912, 1_024_000,
    122_880, 4_194_304, 24_576, 24_576, 24_576, 24_576, 24_576, 24_576, 49_152, 40_960_000,
    40_960_000, 36_864_000, 6, 8_192,
];

/// The 3rd value of each table entry (`+0x08`), whose meaning is not proven.
pub const STEP: [i32; FIELDS] = [
    1, 1_024, 1_024, 4_096, 4_096, 4_096, 1, 20, 10, 205, 1, 4_096, 2_048, 4_096, 8_192, 10, 10,
    10, 10, 10, 10, 10, 204_800, 204_800, 204_800, 1, 8,
];

/// Error opening/parsing a `.car` or a `.cl`.
#[derive(Debug)]
pub enum CarError {
    /// The `.car` has neither 104 nor 108 bytes.
    CarSize { current: usize },
    /// The `.cl` cannot be understood (`byte` + position).
    ClSyntax { offset: usize, detail: String },
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for CarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CarError::CarSize { current } => write!(
                f,
                "invalid .car size: expected 104 (26 fields) or 108 (27), the file has {current}"
            ),
            CarError::ClSyntax { offset, detail } => {
                write!(f, "syntax error in the .cl (byte {offset}): {detail}")
            }
            CarError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for CarError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CarError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for CarError {
    fn from(e: std::io::Error) -> Self {
        CarError::Io(e)
    }
}

/// The values of a `.car` (26 or 27 `i32`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarSettings {
    /// The fields in order.
    pub fields: Vec<i32>,
}

impl CarSettings {
    /// Parses the bytes of a `.car` (104 or 108 bytes).
    pub fn parse(data: &[u8]) -> Result<Self, CarError> {
        if data.len() != SHORT_FILE_BYTES && data.len() != FILE_BYTES {
            return Err(CarError::CarSize { current: data.len() });
        }
        let fields = data
            .chunks_exact(4)
            .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        Ok(Self { fields })
    }

    /// Reads and parses a `.car` from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CarError> {
        Ok(Self::parse(&std::fs::read(path)?)?)
    }

    /// Number of fields present in the file (26 or 27).
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Is the file empty? (Never: a valid `.car` has 26 or 27 fields.)
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// Field `i`, if the file has it.
    pub fn field(&self, i: usize) -> Option<i32> {
        self.fields.get(i).copied()
    }

    /// The 27 fields as the game uses them, applying the two rules of the reader `FUN_00485880`:
    /// each field is clamped to `[MIN[i], MAX[i]]`, and a missing or invalid field 26 becomes 1.0.
    pub fn sanitized(&self) -> [i32; FIELDS] {
        let mut out = [0i32; FIELDS];
        for (i, v) in out.iter_mut().enumerate() {
            let Some(field) = self.fields.get(i).copied() else {
                *v = RESET_VALUE;
                continue;
            };
            if i == FIELDS - 1 {
                *v = if (MIN[i]..=MAX[i]).contains(&field) {
                    field
                } else {
                    RESET_VALUE
                };
            } else {
                *v = field.clamp(MIN[i], MAX[i]);
            }
        }
        out
    }
}

/// A group of the `.cl`: a count, the cars and the label that follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarGroup {
    /// The number that opens the group (`n`).
    pub count: usize,
    /// The `n` car numbers (`LMCARnn`).
    pub cars: Vec<u16>,
    /// The label on the next line (e.g. `"LE MANS RACE"`); empty if there is none.
    pub label: String,
}

/// All the groups of a `.cl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarList {
    /// The groups, in file order.
    pub groups: Vec<CarGroup>,
}

impl CarList {
    /// The group the game loads: the first (`FUN_004478f0` reads no other).
    pub fn first(&self) -> Option<&CarGroup> {
        self.groups.first()
    }
}

/// Skips spaces, line breaks, `0x1A` and `;` comments to the end of the line.
fn skip_blank(data: &[u8], mut i: usize) -> usize {
    loop {
        while i < data.len() && matches!(data[i], b' ' | b'\t' | b'\r' | b'\n' | 0x1A) {
            i += 1;
        }
        if i < data.len() && data[i] == b';' {
            while i < data.len() && data[i] != b'\n' {
                i += 1;
            }
        } else {
            return i;
        }
    }
}

/// Reads a decimal integer (optional sign). Returns the index after it.
fn read_int(data: &[u8], mut i: usize) -> Result<(i64, usize), CarError> {
    let start = i;
    let mut neg = false;
    if i < data.len() && (data[i] == b'-' || data[i] == b'+') {
        neg = data[i] == b'-';
        i += 1;
    }
    let digits_start = i;
    let mut v: i64 = 0;
    while i < data.len() && data[i].is_ascii_digit() {
        v = v * 10 + i64::from(data[i] - b'0');
        i += 1;
    }
    if i == digits_start {
        return Err(CarError::ClSyntax {
            offset: start,
            detail: "expected a number".to_string(),
        });
    }
    Ok((if neg { -v } else { v }, i))
}

/// Reads a line from `i` (up to `\n`), without the final `\r`.
fn read_line(data: &[u8], start: usize) -> (String, usize) {
    let mut end = start;
    while end < data.len() && data[end] != b'\n' {
        end += 1;
    }
    let mut text = &data[start..end];
    while let Some((&last, rest)) = text.split_last() {
        if last == b'\r' || last == b' ' || last == b'\t' {
            text = rest;
        } else {
            break;
        }
    }
    let next = if end < data.len() { end + 1 } else { end };
    (String::from_utf8_lossy(text).into_owned(), next)
}

/// Parses `default.cl`: all the groups (`<n> <car> …` + label line).
///
/// The game only reads the first: use [`CarList::first`].
pub fn parse_cl(data: &[u8]) -> Result<CarList, CarError> {
    let mut groups = Vec::new();
    let mut i = skip_blank(data, 0);
    while i < data.len() {
        let (n, next) = read_int(data, i)?;
        if n < 0 {
            return Err(CarError::ClSyntax {
                offset: i,
                detail: format!("negative count ({n})"),
            });
        }
        let count = n as usize;
        i = next;
        let mut cars = Vec::with_capacity(count);
        for _ in 0..count {
            i = skip_blank(data, i);
            let (v, next) = read_int(data, i)?;
            if !(0..=u16::MAX as i64).contains(&v) {
                return Err(CarError::ClSyntax {
                    offset: i,
                    detail: format!("car number outside 0..65535 ({v})"),
                });
            }
            cars.push(v as u16);
            i = next;
        }
        // The rest of the number line (must be blank) and the label.
        i = skip_blank(data, i);
        let (label, next) = if i < data.len() && data[i] != b'\n' {
            read_line(data, i)
        } else {
            i = skip_blank(data, i);
            if i < data.len() {
                read_line(data, i)
            } else {
                (String::new(), i)
            }
        };
        i = next;
        groups.push(CarGroup { count, cars, label });
        i = skip_blank(data, i);
    }
    Ok(CarList { groups })
}

/// Reads and parses a `default.cl` from disk.
pub fn open_cl(path: impl AsRef<Path>) -> Result<CarList, CarError> {
    Ok(parse_cl(&std::fs::read(path)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_car(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn read_fields_of_one_big_car_and_one_small() {
        let big = CarSettings::parse(&synth_car(&(0..27).collect::<Vec<_>>())).unwrap();
        assert_eq!(big.len(), FIELDS);
        assert_eq!(big.field(0), Some(0));
        assert_eq!(big.field(26), Some(26));

        let small = CarSettings::parse(&synth_car(&(0..26).collect::<Vec<_>>())).unwrap();
        assert_eq!(small.len(), 26);
        assert_eq!(small.field(26), None);
    }

    #[test]
    fn refuse_sizes_that_are_not_104_or_108() {
        assert!(matches!(
            CarSettings::parse(&[0u8; 100]),
            Err(CarError::CarSize { current: 100 })
        ));
    }

    #[test]
    fn limit_fields_how_game() {
        let mut vals = vec![i32::MAX; FIELDS];
        vals[0] = i32::MIN;
        let s = CarSettings::parse(&synth_car(&vals)).unwrap().sanitized();
        assert_eq!(s[0], MIN[0]);
        for i in 1..FIELDS - 1 {
            assert_eq!(s[i], MAX[i], "field {i}");
        }
        assert_eq!(s[26], RESET_VALUE);
    }

    #[test]
    fn field_26_absent_is_restored_4096() {
        let small = CarSettings::parse(&synth_car(&[3; 26]))
            .unwrap()
            .sanitized();
        assert_eq!(small[26], RESET_VALUE);
        assert_eq!(small[0], 3);
    }

    #[test]
    fn small_car_brings_fields_that_brings() {
        let small = CarSettings::parse(&synth_car(&[3; 26])).unwrap();
        assert_eq!(small.len(), 26);
        assert_eq!(small.field(25), Some(3));
        assert_eq!(small.field(26), None);
    }

    #[test]
    fn read_cl_synthetic_in_groups() {
        let text = b"; comentario\r\n3 01 02 03\r\nPRIMEIRO\r\n\r\n2 04 05\r\nSEGUNDO\r\n";
        let list = parse_cl(text).unwrap();
        assert_eq!(list.groups.len(), 2);
        assert_eq!(list.groups[0].count, 3);
        assert_eq!(list.groups[0].cars, vec![1, 2, 3]);
        assert_eq!(list.groups[0].label, "PRIMEIRO");
        assert_eq!(list.groups[1].cars, vec![4, 5]);
        assert_eq!(list.groups[1].label, "SEGUNDO");
        assert_eq!(list.first().unwrap().label, "PRIMEIRO");
    }

    #[test]
    fn cl_accepts_labels_with_spaces_and_ampersand() {
        let text = b"2 07 08\r\nGT1 & GT2 CARS\r\n";
        let l = parse_cl(text).unwrap();
        assert_eq!(l.groups[0].label, "GT1 & GT2 CARS");
    }

    #[test]
    fn cl_claims_of_one_cut_group() {
        assert!(matches!(
            parse_cl(b"4 01 02\r\n"),
            Err(CarError::ClSyntax { .. })
        ));
    }
}
