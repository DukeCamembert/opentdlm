//! The car container (`Data\lmcars\lmcars.trk`): its sections and the decoded records.
//!
//! It has 98 named sections, always in pairs (`LMCARnn`, `BODY`), each closed by the sentinel
//! `0xFFFFFFFF`. An `LMCARnn` section holds the material records (28 bytes each) and a pool of
//! normals; the `BODY` (the mesh and the wheels) is read by [`crate::lmcars_body`].

use std::fmt;

/// Size of the name block (`0x40`), as in the `.trk`.
pub const NAME_LEN: usize = 0x40;

/// The sentinel that closes the data of each section.
pub const SENTINEL: u32 = 0xFFFF_FFFF;

/// Size of a record of an `LMCARnn` section, in bytes (`0x1C` = 28).
pub const RECORD_SIZE: usize = 0x1C;

/// Size of a normal: 3 `i16` + 1 padding `i16` (`0x08`).
pub const NORMAL_SIZE: usize = 8;

/// The length of a unit normal in 12-bit fixed point (`4096` = 1.0).
pub const NORMAL_UNIT: i32 = 4096;

/// Tolerance of the length of the normals (`4096 ± 200` ≈ 5%), used to find the pool of normals at
/// the end of an `LMCARnn` section.
pub const NORMAL_TOL: i32 = 200;

/// How many bytes there are between the end of the pool of normals and the sentinel.
pub const TAIL_LEN: usize = 4;

//
// Sections
//

/// Which kind of section of `lmcars.trk` it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarSectionKind {
    /// `LMCARnn`: the closed layout (see [`parse_lmcar`]).
    LmCar,
    /// `BODY` (see [`probe_body`] and [`crate::lmcars_body`]).
    Body,
    /// Any other name (there is none in the real `lmcars.trk`).
    Other,
}

/// A named section of `lmcars.trk`.
#[derive(Debug, Clone)]
pub struct CarSection {
    /// The name (`LMCARnn` or `BODY`).
    pub name: String,
    /// Offset of the name block.
    pub name_offset: usize,
    /// Offset of the start of the data (`name_offset + NAME_LEN`).
    pub data_offset: usize,
    /// Offset of the sentinel `0xFFFFFFFF` that closes the data (for the last section, the end of
    /// the file).
    pub data_end: usize,
    /// The kind, by the name.
    pub kind: CarSectionKind,
    /// Was there a byte between the sentinel and the name? (`true` in the `BODY` ones).
    pub flag_before_name: Option<u8>,
}

impl CarSection {
    /// Size of the section data, in bytes.
    pub fn len(&self) -> usize {
        self.data_end.saturating_sub(self.data_offset)
    }

    /// Does the section have no data?
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The section data (a slice of the file already read).
    pub fn data<'a>(&self, b: &'a [u8]) -> &'a [u8] {
        let end = self.data_end.min(b.len());
        let start = self.data_offset.min(end);
        &b[start..end]
    }
}

/// Errors of the `LMCARnn` reader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarError {
    /// The section is not an `LMCARnn`.
    NotAnLmCar { name: String },
    /// The data end before what the layout needs.
    Truncated { at: usize },
    /// The layout does not close: bytes are left before the sentinel.
    NotClosed {
        /// Section name.
        name: String,
        /// Where the cursor stopped.
        cursor: usize,
        /// Where the section ends (the sentinel).
        section_end: usize,
        /// How many bytes are left.
        leftover: usize,
    },
    /// The count in the file (`u32` at `data − 0x20`) is not `m + 1`.
    DifferentCount {
        /// Section name.
        name: String,
        /// The `u32` of the file.
        count: u32,
        /// The records the layout gives (`m + 1`).
        records: usize,
    },
}

impl fmt::Display for CarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CarError::NotAnLmCar { name } => write!(f, "'{name}' is not an LMCARnn section"),
            CarError::Truncated { at } => write!(f, "data truncated at 0x{at:X}"),
            CarError::NotClosed {
                name,
                cursor,
                section_end,
                leftover,
            } => write!(
                f,
                "'{name}': the cursor stopped at 0x{cursor:X} and the section ends at 0x{section_end:X}: {leftover} bytes left"
            ),
            CarError::DifferentCount {
                name,
                count,
                records,
            } => write!(
                f,
                "'{name}': the file says {count} records and the layout gives {records}"
            ),
        }
    }
}

impl std::error::Error for CarError {}

/// Reads the name of a section at `at`: printable text ended by `0` within `NAME_LEN` bytes, with ≥
/// 3 characters. Otherwise `None`.
pub fn name_at(b: &[u8], at: usize) -> Option<String> {
    if at + NAME_LEN > b.len() {
        return None;
    }
    let mut s = String::new();
    for &c in &b[at..at + NAME_LEN] {
        if c == 0 {
            break;
        }
        if !(0x20..0x7F).contains(&c) {
            return None;
        }
        s.push(char::from(c));
    }
    (s.len() >= 3).then_some(s)
}

/// The sections of `lmcars.trk`, in file order. Each one follows a sentinel `0xFFFFFFFF`, with the
/// name in the `0x40` bytes after it.
pub fn scan_car_sections(b: &[u8]) -> Vec<CarSection> {
    // (name, name offset, offset of the sentinel before it)
    let mut found: Vec<(String, usize, usize, Option<u8>)> = Vec::new();
    if let Some(name) = name_at(b, 0) {
        found.push((name, 0, 0, None));
    }
    let mut o = 4usize;
    while o + NAME_LEN <= b.len() {
        if u32_at(b, o - 4) == SENTINEL {
            if let Some(name) = name_at(b, o) {
                found.push((name, o, o - 4, None));
            } else if let Some(name) = name_at(b, o + 1) {
                found.push((name, o + 1, o - 4, Some(b[o])));
            }
        }
        o += 1;
    }
    found.sort_by_key(|(_, off, _, _)| *off);
    found.dedup_by_key(|(_, off, _, _)| *off);

    // The end of the file may be the final sentinel (which does not belong to the data).
    let file_end = if b.len() >= 4 && u32_at(b, b.len() - 4) == SENTINEL {
        b.len() - 4
    } else {
        b.len()
    };

    let mut out = Vec::with_capacity(found.len());
    for i in 0..found.len() {
        let (name, name_offset, _sentinel_offset, flag) = found[i].clone();
        // The data end at the sentinel of the next section; those of the last one at the end of the
        // file.
        let data_end = found
            .get(i + 1)
            .map(|(_, _, sent, _)| *sent)
            .unwrap_or(file_end);
        let kind = if name.starts_with("LMCAR") {
            CarSectionKind::LmCar
        } else if name == "BODY" {
            CarSectionKind::Body
        } else {
            CarSectionKind::Other
        };
        out.push(CarSection {
            name,
            name_offset,
            data_offset: name_offset + NAME_LEN,
            data_end,
            kind,
            flag_before_name: flag,
        });
    }
    out
}

/// The section with a name (e.g. `"LMCAR01"`).
pub fn find_car_section<'a>(sections: &'a [CarSection], name: &str) -> Option<&'a CarSection> {
    sections.iter().find(|s| s.name == name)
}

//
// 28-byte records
//

/// A material record of an `LMCARnn` section (`0x1C` = 28 bytes): colour at `+0x00..+0x02`, texture
/// at `+0x08`, tags at `+0x0C` and `+0x14`, marker at `+0x10` and code at `+0x1b`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarRecord {
    /// The raw `0x1C` bytes.
    pub raw: [u8; RECORD_SIZE],
}

impl CarRecord {
    /// The marker `+0x10`: `0xFFFF` in the "full" records, `0` in the empty ones.
    pub fn marker(&self) -> u16 {
        u16::from_le_bytes([self.raw[0x10], self.raw[0x11]])
    }

    /// Does the record have the marker `0xFFFF` (a "full" record)?
    pub fn is_filled(&self) -> bool {
        self.marker() == 0xFFFF
    }

    /// The tagged dword at `+0x0C` (raw; the top byte is `0xE2` in the records seen).
    pub fn tag_a(&self) -> u32 {
        u32::from_le_bytes([
            self.raw[0x0C],
            self.raw[0x0D],
            self.raw[0x0E],
            self.raw[0x0F],
        ])
    }

    /// The tagged dword at `+0x14` (like [`CarRecord::tag_a`]).
    pub fn tag_b(&self) -> u32 {
        u32::from_le_bytes([
            self.raw[0x14],
            self.raw[0x15],
            self.raw[0x16],
            self.raw[0x17],
        ])
    }

    /// The dword at `+0x08`: the low `u16` is the texture.
    pub fn value(&self) -> u32 {
        u32::from_le_bytes([
            self.raw[0x08],
            self.raw[0x09],
            self.raw[0x0A],
            self.raw[0x0B],
        ])
    }

    /// The code at `+0x1b` (`1`, `2`, `3`, `8`, `9`, …).
    pub fn kind(&self) -> u8 {
        self.raw[0x1B]
    }

    /// The colour at `+0x00..+0x02` (the engine multiplies it by 4, saturated).
    pub fn color(&self) -> [u8; 3] {
        [self.raw[0x00], self.raw[0x01], self.raw[0x02]]
    }
}

//
// LMCARnn section
//

/// An `LMCARnn` section walked to its exact end.
#[derive(Debug, Clone)]
pub struct LmCarSection {
    /// Section name (e.g. `"LMCAR01"`).
    pub name: String,
    /// The header `i32` (`0`).
    pub header: i32,
    /// The `m` records of [`RECORD_SIZE`] bytes.
    pub records: Vec<CarRecord>,
    /// The final pool of normals (`n` × [`NORMAL_SIZE`]).
    pub normals: Vec<[i16; 3]>,
    /// The tail `i32` (`0`).
    pub tail: i32,
    /// Where the cursor stopped: must be `== section.data_end`.
    pub cursor: usize,
}

impl LmCarSection {
    /// The box of the normals (min, max): they are unit vectors, so they fit in `[-4096, 4096]`.
    pub fn normal_bounds(&self) -> Option<([i16; 3], [i16; 3])> {
        let mut min = [i16::MAX; 3];
        let mut max = [i16::MIN; 3];
        if self.normals.is_empty() {
            return None;
        }
        for v in &self.normals {
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }
        Some((min, max))
    }

    /// Is record `k` of the pool a unit normal?
    pub fn normal_is_unit(&self, k: usize) -> bool {
        self.normals.get(k).is_some_and(|v| {
            let n2 = (v[0] as i64).pow(2) + (v[1] as i64).pow(2) + (v[2] as i64).pow(2);
            let u = (NORMAL_UNIT as i64).pow(2);
            (n2 - u).abs() <= 4 * (NORMAL_TOL as i64) * (NORMAL_UNIT as i64)
        })
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn i32_at(b: &[u8], at: usize) -> i32 {
    u32_at(b, at) as i32
}

fn i16_at(b: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([b[at], b[at + 1]])
}

/// Is an 8-byte record at `at` a unit normal? This is how the pool of normals at the end of an
/// `LMCARnn` section is found.
pub fn is_unit_normal(b: &[u8], at: usize) -> bool {
    if at + NORMAL_SIZE > b.len() {
        return false;
    }
    let x = i16_at(b, at) as i32;
    let y = i16_at(b, at + 2) as i32;
    let z = i16_at(b, at + 4) as i32;
    let filler = i16_at(b, at + 6);
    if filler != 0 {
        return false;
    }
    let n = ((x * x + y * y + z * z) as f64).sqrt().round() as i32;
    (n - NORMAL_UNIT).abs() <= NORMAL_TOL
}

/// Walks an `LMCARnn` section and returns the records and the normals. Refuses leftovers: the
/// layout only holds if the cursor lands exactly on the sentinel.
pub fn parse_lmcar(b: &[u8], sec: &CarSection) -> Result<LmCarSection, CarError> {
    if sec.kind != CarSectionKind::LmCar {
        return Err(CarError::NotAnLmCar {
            name: sec.name.clone(),
        });
    }
    let start = sec.data_offset;
    let end = sec.data_end.min(b.len());
    if start + 4 > end {
        return Err(CarError::Truncated { at: start });
    }
    let header = i32_at(b, start);

    // The pool of normals: the longest run of unit 8-byte records that ends `TAIL_LEN` bytes before
    // the sentinel.
    let pool_end = end
        .checked_sub(TAIL_LEN)
        .ok_or(CarError::Truncated { at: end })?;
    let mut n = 0usize;
    let mut o = pool_end;
    while o >= start + 4 + NORMAL_SIZE {
        if !is_unit_normal(b, o - NORMAL_SIZE) {
            break;
        }
        n += 1;
        o -= NORMAL_SIZE;
    }
    let pool_start = pool_end - n * NORMAL_SIZE;
    let mid = pool_start.saturating_sub(start + 4);
    let m = mid / RECORD_SIZE;

    let cursor = start + 4 + m * RECORD_SIZE + n * NORMAL_SIZE + TAIL_LEN;
    if cursor != end {
        return Err(CarError::NotClosed {
            name: sec.name.clone(),
            cursor,
            section_end: end,
            leftover: end.saturating_sub(cursor),
        });
    }

    // The count at `data − 0x20` and the records from `data − 0x1C`: `m + 1` records.
    let count = start
        .checked_sub(0x20)
        .map(|c| u32_at(b, c))
        .ok_or(CarError::Truncated { at: start })?;
    if count as usize != m + 1 {
        return Err(CarError::DifferentCount {
            name: sec.name.clone(),
            count,
            records: m + 1,
        });
    }
    let mut records = Vec::with_capacity(m + 1);
    for i in 0..=m {
        let at = start - 0x1C + i * RECORD_SIZE;
        let mut raw = [0u8; RECORD_SIZE];
        raw.copy_from_slice(&b[at..at + RECORD_SIZE]);
        records.push(CarRecord { raw });
    }
    let mut normals = Vec::with_capacity(n);
    for i in 0..n {
        let at = pool_start + i * NORMAL_SIZE;
        normals.push([i16_at(b, at), i16_at(b, at + 2), i16_at(b, at + 4)]);
    }
    let tail = i32_at(b, pool_end);

    Ok(LmCarSection {
        name: sec.name.clone(),
        header,
        records,
        normals,
        tail,
        cursor,
    })
}

//
// Probe of the BODY
//

/// A contiguous run of 20-byte records with 4 UV-like `f32` in `[0,1]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UvRun {
    /// How many records.
    pub records: usize,
    /// Offset (in the file) of the 1st record.
    pub offset: usize,
    /// The alignment used (`offset - data % 20`).
    pub align: usize,
}

/// What was measured in a `BODY` section.
#[derive(Debug, Clone)]
pub struct BodyProbe {
    /// Size of the section data.
    pub size: usize,
    /// Does the section close with the layout of the `LMCARnn`?
    pub lmcar_layout_closes: bool,
    /// If it does not close, how many bytes are left.
    pub lmcar_leftover: usize,
    /// Per thousand, the share of `f32` in `[0, 1]` for alignments `0..3` (relative to the start of
    /// the data).
    pub uv_permille: [usize; 4],
    /// How many dwords are `0x0000FFFF` (the rule in the `LMCARnn`).
    pub marker_ffff: usize,
    /// The longest run of 20-byte records with 4 `f32` in `[0,1]` (`None` if none has ≥ 16
    /// records).
    pub longest_uv_run: Option<UvRun>,
}

/// Measures a `BODY` section without assuming any layout (for the explorer and the report).
pub fn probe_body(b: &[u8], sec: &CarSection) -> BodyProbe {
    let start = sec.data_offset;
    let end = sec.data_end.min(b.len());
    let data = &b[start.min(end)..end];
    let size = data.len();

    // 1. Does the LMCARnn layout close?
    let (closes, leftover) = match parse_lmcar(b, sec) {
        Ok(_) => (true, 0usize),
        Err(CarError::NotClosed { leftover, .. }) => (false, leftover),
        Err(_) => (false, size),
    };

    // 2. Share of f32 in [0,1] per alignment (0..3).
    let mut uv_permille = [0usize; 4];
    for (a, slot) in uv_permille.iter_mut().enumerate() {
        let mut total = 0usize;
        let mut ok = 0usize;
        let mut o = a;
        while o + 4 <= size {
            let v = f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
            total += 1;
            if (0.0..=1.001).contains(&v) {
                ok += 1;
            }
            o += 4;
        }
        *slot = if total == 0 { 0 } else { ok * 1000 / total };
    }

    // 3. How many 0x0000FFFF markers?
    let mut marker_ffff = 0usize;
    let mut o = 0usize;
    while o + 4 <= size {
        if u16::from_le_bytes([data[o], data[o + 1]]) == 0xFFFF
            && data[o + 2] == 0
            && data[o + 3] == 0
        {
            marker_ffff += 1;
        }
        o += 1;
    }

    // 4. The longest run of 20-byte records with 4 f32 in [0,1].
    let mut best: Option<UvRun> = None;
    for a in 0..20usize {
        let mut run = 0usize;
        let mut run_start = 0usize;
        let mut o = a;
        while o + 20 <= size {
            let mut ok = true;
            for k in 0..4 {
                let t = o + 4 + k * 4;
                let v = f32::from_le_bytes([data[t], data[t + 1], data[t + 2], data[t + 3]]);
                if !(-0.001..=1.001).contains(&v) {
                    ok = false;
                    break;
                }
            }
            if ok {
                if run == 0 {
                    run_start = o;
                }
                run += 1;
            } else {
                if run >= 16 && best.map_or(true, |r| r.records < run) {
                    best = Some(UvRun {
                        records: run,
                        offset: start + run_start,
                        align: a,
                    });
                }
                run = 0;
            }
            o += 20;
        }
        if run >= 16 && best.map_or(true, |r| r.records < run) {
            best = Some(UvRun {
                records: run,
                offset: start + run_start,
                align: a,
            });
        }
    }

    BodyProbe {
        size,
        lmcar_layout_closes: closes,
        lmcar_leftover: leftover,
        uv_permille,
        marker_ffff,
        longest_uv_run: best,
    }
}

//
// Tests (without the real file)
//

#[cfg(test)]
mod tests {
    use super::*;

    fn build_section(name: &str, m: usize, n: usize) -> Vec<u8> {
        let mut b = Vec::new();
        let mut name_block = [0u8; NAME_LEN];
        name_block[..name.len()].copy_from_slice(name.as_bytes());
        name_block[0x20..0x24].copy_from_slice(&((m + 1) as u32).to_le_bytes());
        name_block[0x24 + 0x10] = 0xFF;
        name_block[0x24 + 0x11] = 0xFF;
        name_block[0x24 + 0x1B] = 9;
        b.extend_from_slice(&name_block);
        for k in 0..m {
            let mut rec = [0u8; RECORD_SIZE];
            rec[0x10] = 0xFF;
            rec[0x11] = 0xFF;
            rec[0x1B] = (k % 9 + 1) as u8;
            b.extend_from_slice(&rec);
        }
        b.extend_from_slice(&0i32.to_le_bytes());
        for _ in 0..n {
            b.extend_from_slice(&4096i16.to_le_bytes());
            b.extend_from_slice(&0i16.to_le_bytes());
            b.extend_from_slice(&0i16.to_le_bytes());
            b.extend_from_slice(&0i16.to_le_bytes());
        }
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&SENTINEL.to_le_bytes());
        b
    }

    #[test]
    fn finds_the_synthetic_lmcar_section() {
        let b = build_section("LMCAR99", 3, 2);
        let secs = scan_car_sections(&b);
        assert_eq!(secs.len(), 1);
        let s = &secs[0];
        assert_eq!(s.name, "LMCAR99");
        assert_eq!(s.kind, CarSectionKind::LmCar);
        assert_eq!(s.data_offset, NAME_LEN);
        assert_eq!(s.data_end, b.len() - 4, "end = sentinel");
        assert_eq!(s.len(), 4 + 3 * RECORD_SIZE + 2 * NORMAL_SIZE + TAIL_LEN);
    }

    #[test]
    fn parses_and_closes_exactly() {
        let b = build_section("LMCAR99", 3, 2);
        let secs = scan_car_sections(&b);
        let parsed = parse_lmcar(&b, &secs[0]).expect("should close");
        assert_eq!(parsed.header, 0);
        assert_eq!(
            parsed.records.len(),
            4,
            "m + 1: record 0 comes from data − 0x1C"
        );
        assert_eq!(parsed.records[0].kind(), 9);
        assert_eq!(parsed.normals.len(), 2);
        assert_eq!(parsed.tail, 0);
        assert_eq!(parsed.cursor, secs[0].data_end, "cursor at the exact end");
        assert!(parsed.records.iter().all(CarRecord::is_filled));
        assert_eq!(parsed.records[2].kind(), 2);
        for i in 0..parsed.normals.len() {
            assert!(parsed.normal_is_unit(i));
        }
        let (min, max) = parsed.normal_bounds().expect("there are normals");
        assert_eq!(min[0], 4096);
        assert_eq!(max[0], 4096);
    }

    #[test]
    fn refuses_a_section_that_does_not_close() {
        let mut b = build_section("LMCAR98", 3, 1);
        let at = NAME_LEN + 4 + 3 * RECORD_SIZE;
        b[at..at + 2].copy_from_slice(&100i16.to_le_bytes());
        let secs = scan_car_sections(&b);
        match parse_lmcar(&b, &secs[0]) {
            Err(CarError::NotClosed { leftover, .. }) => assert_eq!(leftover, NORMAL_SIZE),
            other => panic!("expected NotClosed, got {other:?}"),
        }
    }

    #[test]
    fn recognises_both_name_forms_and_body_kind() {
        let mut b = Vec::new();
        let mut nb = [0u8; NAME_LEN];
        nb[..7].copy_from_slice(b"LMCAR01");
        b.extend_from_slice(&nb);
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&SENTINEL.to_le_bytes());
        b.push(0x01);
        let mut nb2 = [0u8; NAME_LEN];
        nb2[..4].copy_from_slice(b"BODY");
        b.extend_from_slice(&nb2);
        b.extend_from_slice(&[0u8; 16]);
        b.extend_from_slice(&SENTINEL.to_le_bytes());

        let secs = scan_car_sections(&b);
        assert_eq!(secs.len(), 2, "{secs:?}");
        assert_eq!(secs[0].name, "LMCAR01");
        assert_eq!(secs[0].kind, CarSectionKind::LmCar);
        assert_eq!(secs[0].flag_before_name, None);
        assert_eq!(secs[1].name, "BODY");
        assert_eq!(secs[1].kind, CarSectionKind::Body);
        assert_eq!(secs[1].flag_before_name, Some(0x01));
    }

    #[test]
    fn probe_body_reports_no_closure_for_random_data() {
        let mut b = Vec::new();
        let mut nb = [0u8; NAME_LEN];
        nb[..4].copy_from_slice(b"BODY");
        b.extend_from_slice(&nb);
        b.extend(std::iter::repeat_n(0x5Au8, 64));
        b.extend_from_slice(&SENTINEL.to_le_bytes());
        let secs = scan_car_sections(&b);
        let p = probe_body(&b, &secs[0]);
        assert_eq!(p.size, 64);
        assert!(!p.lmcar_layout_closes);
        assert!(p.marker_ffff == 0);
    }
}
