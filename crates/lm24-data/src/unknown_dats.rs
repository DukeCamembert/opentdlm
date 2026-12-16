//! Three small files: the `.lmf` fonts of the frontend, `Bin\reload.dat` and
//! `Data\Frontend\lmcds.dat`. Read only.
//!
//! The parse of each one ends exactly at the end of the file. The meaning of some fields of
//! `lmcds.dat` is not identified.

use std::fmt;
use std::path::Path;

// `.lmf`: the fonts of the frontend

/// Signature at the start of a `.lmf`.
pub const LMF_MAGIC: &[u8; 4] = b".lmf";
/// Size of the header (`".lmf"` + height + number of glyphs).
pub const LMF_HEADER_SIZE: usize = 12;

/// Error parsing a `.lmf`.
#[derive(Debug)]
pub enum LmfError {
    /// File too short to have a header.
    TooShort { len: usize },
    /// Signature other than `".lmf"` (the test `frontend.dll` does at `0x100099b0`).
    BadMagic([u8; 4]),
    /// A glyph would go beyond the end of the file.
    Truncated { at: usize },
    /// Bytes were left at the end of the parse (the layout does not match).
    TrailingBytes { consumed: usize, total: usize },
    /// `width × height × 3` does not fit in a `usize`.
    Overflow,
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for LmfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LmfError::TooShort { len } => {
                write!(
                    f,
                    "file too short ({len} bytes) for a `.lmf` header"
                )
            }
            LmfError::BadMagic(m) => write!(f, "invalid signature: {m:?} (expected '.lmf')"),
            LmfError::Truncated { at } => write!(f, "glyph beyond the end of the file ({at:#X})"),
            LmfError::TrailingBytes { consumed, total } => write!(
                f,
                "{} bytes left (read {consumed} of {total})",
                total.saturating_sub(*consumed)
            ),
            LmfError::Overflow => write!(f, "width × height × 3 does not fit in a usize"),
            LmfError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for LmfError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LmfError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for LmfError {
    fn from(e: std::io::Error) -> Self {
        LmfError::Io(e)
    }
}

/// A glyph (a character) of a `.lmf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LmfGlyph {
    /// The character code (the index of the frontend's 256-entry table).
    pub code: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels (the same for all the glyphs of the file).
    pub height: u32,
    /// 24-bit pixels, row by row from top to bottom: `pixels[y * width + x]`.
    pub pixels: Vec<[u8; 3]>,
    /// 1st of the two masks: per row, the x of the 1st pixel (the width if the row is empty).
    pub left: Vec<u8>,
    /// 2nd of the two masks: per row, the number of empty columns on the right (the width if the
    /// row is empty).
    pub right: Vec<u8>,
}

impl LmfGlyph {
    /// The pixel `(x, y)`, with the origin at the top left.
    pub fn pixel(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        let (w, h) = (self.width as usize, self.height as usize);
        (x < w && y < h).then(|| self.pixels[y * w + x])
    }
}

/// A parsed `.lmf` font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LmfFont {
    /// Height in pixels (from the header).
    pub height: u32,
    /// The glyphs, in file order.
    pub glyphs: Vec<LmfGlyph>,
}

impl LmfFont {
    /// Reads and parses a `.lmf` of the installation (at run time).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, LmfError> {
        Ok(Self::parse(&std::fs::read(path)?)?)
    }

    /// Parses a `.lmf` already in memory. The parse must land exactly at the end of the file.
    pub fn parse(data: &[u8]) -> Result<Self, LmfError> {
        let len = data.len();
        if len < LMF_HEADER_SIZE {
            return Err(LmfError::TooShort { len });
        }
        if &data[0..4] != LMF_MAGIC {
            return Err(LmfError::BadMagic([data[0], data[1], data[2], data[3]]));
        }
        let u32_at =
            |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
        let height = u32_at(4);
        let count = u32_at(8);
        let planes = 2 * height as usize;

        let mut p = LMF_HEADER_SIZE;
        let mut glyphs = Vec::new();
        for _ in 0..count {
            if p + 8 > len {
                return Err(LmfError::Truncated { at: p });
            }
            let code = u32_at(p);
            let width = u32_at(p + 4);
            p += 8;

            let px_count = (width as usize)
                .checked_mul(height as usize)
                .ok_or(LmfError::Overflow)?;
            let px_bytes = px_count.checked_mul(3).ok_or(LmfError::Overflow)?;
            let need = px_bytes.checked_add(planes).ok_or(LmfError::Overflow)?;
            if need > len - p {
                return Err(LmfError::Truncated { at: p });
            }

            let mut pixels = Vec::with_capacity(px_count);
            for i in 0..px_count {
                let o = p + i * 3;
                pixels.push([data[o], data[o + 1], data[o + 2]]);
            }
            p += px_bytes;

            let mut left = Vec::with_capacity(height as usize);
            let mut right = Vec::with_capacity(height as usize);
            for _ in 0..height {
                left.push(data[p]);
                right.push(data[p + 1]);
                p += 2;
            }

            glyphs.push(LmfGlyph {
                code,
                width,
                height,
                pixels,
                left,
                right,
            });
        }
        if p != len {
            return Err(LmfError::TrailingBytes {
                consumed: p,
                total: len,
            });
        }
        Ok(LmfFont { height, glyphs })
    }

    /// The glyph of a character code.
    pub fn glyph(&self, code: u32) -> Option<&LmfGlyph> {
        self.glyphs.iter().find(|g| g.code == code)
    }

    /// The maximum width (useful to size a block of text).
    pub fn max_width(&self) -> u32 {
        self.glyphs.iter().map(|g| g.width).max().unwrap_or(0)
    }
}

impl fmt::Display for LmfFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "LmfFont(height {}, {} glyphs, max width {})",
            self.height,
            self.glyphs.len(),
            self.max_width()
        )
    }
}

// `reload.dat`

/// Size of `reload.dat`: 7 `u32`.
pub const RELOAD_BYTES: usize = 28;
/// Number of fields.
pub const RELOAD_FIELDS: usize = 7;

/// Error parsing `reload.dat`.
#[derive(Debug)]
pub enum ReloadError {
    /// The size is not 28 bytes.
    SizeMismatch { expected: usize, current: usize },
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for ReloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReloadError::SizeMismatch { expected, current } => write!(
                f,
                "invalid size: expected {expected} bytes (7 u32), the file has {current}"
            ),
            ReloadError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for ReloadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ReloadError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for ReloadError {
    fn from(e: std::io::Error) -> Self {
        ReloadError::Io(e)
    }
}

/// The parsed `Bin\reload.dat`: 7 `u32`, also changed by the options screen/menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReloadDat {
    /// The 7 values, in file order.
    pub fields: [u32; RELOAD_FIELDS],
}

impl ReloadDat {
    /// Parses the 28 bytes of `reload.dat` (requires the exact size).
    pub fn parse(data: &[u8]) -> Result<Self, ReloadError> {
        if data.len() != RELOAD_BYTES {
            return Err(ReloadError::SizeMismatch {
                expected: RELOAD_BYTES,
                current: data.len(),
            });
        }
        let mut fields = [0u32; RELOAD_FIELDS];
        for (i, v) in fields.iter_mut().enumerate() {
            let o = i * 4;
            *v = u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
        }
        Ok(Self { fields })
    }

    /// Reads and parses the `reload.dat` of the installation (at run time).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ReloadError> {
        Ok(Self::parse(&std::fs::read(path)?)?)
    }

    /// The 28 bytes as the game writes them.
    pub fn bytes(&self) -> [u8; RELOAD_BYTES] {
        let mut out = [0u8; RELOAD_BYTES];
        for (i, v) in self.fields.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        out
    }
}

impl fmt::Display for ReloadDat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "reload.dat(")?;
        for (i, v) in self.fields.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{v:#010X}")?;
        }
        write!(f, ")")
    }
}

// =====================================================================================
// `lmcds.dat` — o "car data set" do frontend
// =====================================================================================

/// Size of `Data\Frontend\lmcds.dat` (= the sum of the 4 sections).
pub const LMCDS_BYTES: usize = 68_840;
/// The obfuscation of the integers: `stored = value + 0x53`.
pub const LMCDS_OFFSET: i32 = 0x53;
/// The same obfuscation for the `float` (`0x1006f2c4` = `0x42A60000`).
pub const LMCDS_OFFSET_F32: f32 = 83.0;
/// Section 1: 2 blocks.
pub const LMCDS_SECTION1_BLOCKS: usize = 2;
/// Section 1: size of each block.
pub const LMCDS_BLOCK244_BYTES: usize = 244;
/// Section 2: number of groups (`0x10208740 − 0x10207c00) / 32`).
pub const LMCDS_GROUPS: usize = 90;
/// Section 2: size of each group: `160 + 8 + 7` dwords.
pub const LMCDS_GROUP_BYTES: usize = 700;
/// Section 2: number of large dwords per group.
pub const LMCDS_GROUP_BIG: usize = 160;
/// Section 2: number of codes per group.
pub const LMCDS_GROUP_CODES: usize = 8;
/// Section 3: number of blocks (`0x12` = 18 in the `fread`).
pub const LMCDS_SECTION3_BLOCKS: usize = 18;
/// Section 3: size of each block (`0x104` = 260 in the `fread`).
pub const LMCDS_BLOCK260_BYTES: usize = 260;
/// Size of a 24-byte record (sections 1 and 3).
pub const LMCDS_RECORD24_BYTES: usize = 24;
/// Section 4: number of records (`EDI < 0x60` with step 4).
pub const LMCDS_SECTION4_RECORDS: usize = 24;
/// Section 4: size of each record (4 `f32` + 3 `i32`).
pub const LMCDS_RECORD7_BYTES: usize = 28;

/// Error parsing `lmcds.dat`.
#[derive(Debug)]
pub enum LmcdsError {
    /// File too short.
    TooShort { len: usize },
    /// A section would go beyond the end of the file.
    Truncated { at: usize },
    /// Bytes were left at the end of the parse (the layout does not match).
    TrailingBytes { consumed: usize, total: usize },
    /// The record count of a block of 244/260 does not fit in the block.
    BadRecordCount { at: usize, count: u32 },
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for LmcdsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LmcdsError::TooShort { len } => {
                write!(f, "file too short ({len} bytes) for `lmcds.dat`")
            }
            LmcdsError::Truncated { at } => write!(f, "section beyond the end of the file ({at:#X})"),
            LmcdsError::TrailingBytes { consumed, total } => write!(
                f,
                "{} bytes left (read {consumed} of {total})",
                total.saturating_sub(*consumed)
            ),
            LmcdsError::BadRecordCount { at, count } => write!(
                f,
                "block at {at:#X}: the count {count} does not fit in the block (max. 10 records)"
            ),
            LmcdsError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for LmcdsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LmcdsError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for LmcdsError {
    fn from(e: std::io::Error) -> Self {
        LmcdsError::Io(e)
    }
}

/// A 24-byte record (6 dwords), as in sections 1 and 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CdRecord24 {
    /// The 24 bytes as they are in the file (these two sections are not obfuscated).
    pub raw: [u8; LMCDS_RECORD24_BYTES],
}

impl CdRecord24 {
    /// A dword (0..6) of the record.
    pub fn dword(&self, i: usize) -> Option<u32> {
        (i < 6).then(|| {
            let o = i * 4;
            u32::from_le_bytes([
                self.raw[o],
                self.raw[o + 1],
                self.raw[o + 2],
                self.raw[o + 3],
            ])
        })
    }

    /// The 1st dword (the small id: `3`, `5`, `8`, `9`, …).
    pub fn id(&self) -> u32 {
        self.dword(0).unwrap_or(0)
    }
}

/// A block of 244 bytes (section 1): `u32` count + up to 10 records of 24.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CdBlock244 {
    /// The 244 bytes of the block.
    pub raw: [u8; LMCDS_BLOCK244_BYTES],
}

impl CdBlock244 {
    /// The count in the 1st `u32`.
    pub fn count(&self) -> u32 {
        u32::from_le_bytes([self.raw[0], self.raw[1], self.raw[2], self.raw[3]])
    }

    /// Record `i` (24 bytes from `+4`).
    pub fn record(&self, i: usize) -> Option<CdRecord24> {
        if i >= self.count() as usize {
            return None;
        }
        let mut raw = [0u8; LMCDS_RECORD24_BYTES];
        let o = 4 + i * LMCDS_RECORD24_BYTES;
        if o + LMCDS_RECORD24_BYTES > self.raw.len() {
            return None;
        }
        raw.copy_from_slice(&self.raw[o..o + LMCDS_RECORD24_BYTES]);
        Some(CdRecord24 { raw })
    }

    /// All the valid records.
    pub fn records(&self) -> Vec<CdRecord24> {
        (0..self.count() as usize)
            .filter_map(|i| self.record(i))
            .collect()
    }
}

/// A group of 700 bytes (section 2), already decoded (value `− 83`).
#[derive(Debug, Clone, PartialEq)]
pub struct CdGroup700 {
    /// 160 decoded dwords (in memory they go to `0x10210f60`).
    pub big: Vec<i32>,
    /// 8 decoded dwords (they go to `0x10207c00 + 32·index`).
    pub codes: Vec<i32>,
    /// 4 decoded `float`.
    pub floats: [f32; 4],
    /// 3 decoded `i32`.
    pub ints: [i32; 3],
}

/// A block of 260 bytes (section 3): count in the 1st byte + up to 10 records of 24.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CdBlock260 {
    /// The 260 bytes of the block.
    pub raw: [u8; LMCDS_BLOCK260_BYTES],
}

impl CdBlock260 {
    /// The count in the 1st byte (`0x1001e7a4`).
    pub fn count(&self) -> u8 {
        self.raw[0]
    }

    /// Record `i` (24 bytes from `+4`).
    pub fn record(&self, i: usize) -> Option<CdRecord24> {
        if i >= self.count() as usize {
            return None;
        }
        let mut raw = [0u8; LMCDS_RECORD24_BYTES];
        let o = 4 + i * LMCDS_RECORD24_BYTES;
        if o + LMCDS_RECORD24_BYTES > self.raw.len() {
            return None;
        }
        raw.copy_from_slice(&self.raw[o..o + LMCDS_RECORD24_BYTES]);
        Some(CdRecord24 { raw })
    }

    /// All the valid records.
    pub fn records(&self) -> Vec<CdRecord24> {
        (0..self.count() as usize)
            .filter_map(|i| self.record(i))
            .collect()
    }

    /// The 16 bytes at the end of the block (`+244`): a length and 3..5 code bytes. Not identified.
    pub fn tail(&self) -> &[u8] {
        &self.raw[244..]
    }
}

/// A record of 28 bytes (section 4), already decoded (`− 83`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CdRecord7 {
    /// 4 `float`.
    pub floats: [f32; 4],
    /// 3 integers.
    pub ints: [i32; 3],
}

/// The parsed `lmcds.dat`: the 4 sections, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Lmcds {
    /// Section 1: 2 blocks of 244 (destination `0x10209a20`).
    pub blocks1: Vec<CdBlock244>,
    /// Section 2: 90 groups of 700.
    pub groups: Vec<CdGroup700>,
    /// Section 3: 18 blocks of 260 (destination `0x10208740`).
    pub blocks3: Vec<CdBlock260>,
    /// Section 4: 24 records of 28.
    pub records4: Vec<CdRecord7>,
}

impl Lmcds {
    /// Reads and parses the `lmcds.dat` of the installation (at run time).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, LmcdsError> {
        Ok(Self::parse(&std::fs::read(path)?)?)
    }

    /// Parses a `lmcds.dat` already in memory, in the order in which `FUN_1001c7e0` reads the 4
    /// sections.
    pub fn parse(data: &[u8]) -> Result<Self, LmcdsError> {
        let len = data.len();
        let need = LMCDS_BYTES;
        if len < need {
            return Err(LmcdsError::TooShort { len });
        }
        let mut p = 0usize;

        // --- section 1: 2 × 244 (fread(size=0xF4, count=2), 0x1001e7f5)
        let mut blocks1 = Vec::with_capacity(LMCDS_SECTION1_BLOCKS);
        for _ in 0..LMCDS_SECTION1_BLOCKS {
            if p + LMCDS_BLOCK244_BYTES > len {
                return Err(LmcdsError::Truncated { at: p });
            }
            let mut raw = [0u8; LMCDS_BLOCK244_BYTES];
            raw.copy_from_slice(&data[p..p + LMCDS_BLOCK244_BYTES]);
            let block = CdBlock244 { raw };
            let c = block.count();
            if c as usize * LMCDS_RECORD24_BYTES + 4 > LMCDS_BLOCK244_BYTES {
                return Err(LmcdsError::BadRecordCount { at: p, count: c });
            }
            blocks1.push(block);
            p += LMCDS_BLOCK244_BYTES;
        }

        // --- section 2: 90 × 700 (loops at 0x1001e82d / 0x1001e86b / 0x1001e88f)
        let mut groups = Vec::with_capacity(LMCDS_GROUPS);
        for _ in 0..LMCDS_GROUPS {
            if p + LMCDS_GROUP_BYTES > len {
                return Err(LmcdsError::Truncated { at: p });
            }
            let g = &data[p..p + LMCDS_GROUP_BYTES];
            let mut big = Vec::with_capacity(LMCDS_GROUP_BIG);
            for i in 0..LMCDS_GROUP_BIG {
                big.push(decoded_i32(g, i * 4));
            }
            let mut codes = Vec::with_capacity(LMCDS_GROUP_CODES);
            for i in 0..LMCDS_GROUP_CODES {
                codes.push(decoded_i32(g, LMCDS_GROUP_BIG * 4 + i * 4));
            }
            let f = LMCDS_GROUP_BIG * 4 + LMCDS_GROUP_CODES * 4;
            let mut floats = [0f32; 4];
            for (i, v) in floats.iter_mut().enumerate() {
                *v = decoded_f32(g, f + i * 4);
            }
            let mut ints = [0i32; 3];
            for (i, v) in ints.iter_mut().enumerate() {
                *v = decoded_i32(g, f + 16 + i * 4);
            }
            groups.push(CdGroup700 {
                big,
                codes,
                floats,
                ints,
            });
            p += LMCDS_GROUP_BYTES;
        }

        // --- section 3: 18 × 260 (fread(size=0x104, count=0x12), 0x1001e9ad)
        let mut blocks3 = Vec::with_capacity(LMCDS_SECTION3_BLOCKS);
        for _ in 0..LMCDS_SECTION3_BLOCKS {
            if p + LMCDS_BLOCK260_BYTES > len {
                return Err(LmcdsError::Truncated { at: p });
            }
            let mut raw = [0u8; LMCDS_BLOCK260_BYTES];
            raw.copy_from_slice(&data[p..p + LMCDS_BLOCK260_BYTES]);
            let block = CdBlock260 { raw };
            let c = block.count() as usize;
            if c * LMCDS_RECORD24_BYTES + 4 > LMCDS_BLOCK260_BYTES {
                return Err(LmcdsError::BadRecordCount {
                    at: p,
                    count: c as u32,
                });
            }
            blocks3.push(block);
            p += LMCDS_BLOCK260_BYTES;
        }

        // --- section 4: 24 × 28 (0x1001e9bf..0x1001ea2d)
        let mut records4 = Vec::with_capacity(LMCDS_SECTION4_RECORDS);
        for _ in 0..LMCDS_SECTION4_RECORDS {
            if p + LMCDS_RECORD7_BYTES > len {
                return Err(LmcdsError::Truncated { at: p });
            }
            let r = &data[p..p + LMCDS_RECORD7_BYTES];
            let mut floats = [0f32; 4];
            for (i, v) in floats.iter_mut().enumerate() {
                *v = decoded_f32(r, i * 4);
            }
            let mut ints = [0i32; 3];
            for (i, v) in ints.iter_mut().enumerate() {
                *v = decoded_i32(r, 16 + i * 4);
            }
            records4.push(CdRecord7 { floats, ints });
            p += LMCDS_RECORD7_BYTES;
        }

        if p != len {
            return Err(LmcdsError::TrailingBytes {
                consumed: p,
                total: len,
            });
        }
        Ok(Lmcds {
            blocks1,
            groups,
            blocks3,
            records4,
        })
    }
}

/// An `i32` of a group/record, decoded (`stored − 0x53`).
fn decoded_i32(b: &[u8], o: usize) -> i32 {
    let raw = u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    (raw as i32).wrapping_sub(LMCDS_OFFSET)
}

/// An `f32`, decoded (`stored − 83.0`).
fn decoded_f32(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) - LMCDS_OFFSET_F32
}

impl fmt::Display for Lmcds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "lmcds.dat({} blocks of 244, {} groups of 700, {} blocks of 260, {} records of 28)",
            self.blocks1.len(),
            self.groups.len(),
            self.blocks3.len(),
            self.records4.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    fn synthetic_lmf() -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(LMF_MAGIC);
        v.extend_from_slice(&2u32.to_le_bytes());
        v.extend_from_slice(&2u32.to_le_bytes());
        v.extend_from_slice(&(b'A' as u32).to_le_bytes());
        v.extend_from_slice(&2u32.to_le_bytes());
        v.extend_from_slice(&[10, 20, 30, 0, 0, 0, 40, 50, 60, 70, 80, 90]);
        v.extend_from_slice(&[0, 1, 1, 0]);
        v.extend_from_slice(&(b'B' as u32).to_le_bytes());
        v.extend_from_slice(&1u32.to_le_bytes());
        v.extend_from_slice(&[7, 7, 7, 8, 8, 8]);
        v.extend_from_slice(&[0, 0, 0, 0]);
        v
    }

    #[test]
    fn lmf_reads_header_and_glyphs() {
        let f = LmfFont::parse(&synthetic_lmf()).unwrap();
        assert_eq!(f.height, 2);
        assert_eq!(f.glyphs.len(), 2);
        assert_eq!(f.max_width(), 2);
        let a = f.glyph(b'A' as u32).unwrap();
        assert_eq!(a.width, 2);
        assert_eq!(a.pixel(0, 0), Some([10, 20, 30]));
        assert_eq!(a.pixel(1, 0), Some([0, 0, 0]));
        assert_eq!(a.left, vec![0, 1]);
        assert_eq!(a.right, vec![1, 0]);
        assert!(f.glyph(b'B' as u32).is_some());
        assert!(f.glyph(b'Z' as u32).is_none());
    }

    #[test]
    fn lmf_refuses_wrong_signature_and_leftovers() {
        let mut bad = synthetic_lmf();
        bad[0] = b'X';
        assert!(matches!(LmfFont::parse(&bad), Err(LmfError::BadMagic(_))));
        let mut remained = synthetic_lmf();
        remained.push(0xAA);
        assert!(matches!(
            LmfFont::parse(&remained),
            Err(LmfError::TrailingBytes { .. })
        ));
        assert!(matches!(
            LmfFont::parse(&[0u8; 4]),
            Err(LmfError::TooShort { len: 4 })
        ));
    }


    #[test]
    fn reload_reads_7_u32_and_closes_in_end() {
        let mut b = Vec::new();
        for v in [1u32, 2, 3, 4, 5, 6, 7] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        let r = ReloadDat::parse(&b).unwrap();
        assert_eq!(r.fields, [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(r.bytes().as_slice(), b.as_slice());
        assert!(matches!(
            ReloadDat::parse(&b[..27]),
            Err(ReloadError::SizeMismatch { .. })
        ));
        let mut m = b.clone();
        m.push(0);
        assert!(matches!(
            ReloadDat::parse(&m),
            Err(ReloadError::SizeMismatch { .. })
        ));
    }


    fn synthetic_group() -> Vec<u8> {
        let mut b = vec![0u8; LMCDS_GROUP_BYTES];
        for c in b.chunks_exact_mut(4) {
            c[0] = LMCDS_OFFSET as u8;
        }
        let f = LMCDS_GROUP_BIG * 4 + LMCDS_GROUP_CODES * 4;
        for i in 0..4 {
            b[f + i * 4..f + i * 4 + 4].copy_from_slice(&LMCDS_OFFSET_F32.to_le_bytes());
        }
        b
    }

    fn synthetic_lmcds() -> Vec<u8> {
        let mut v = Vec::with_capacity(LMCDS_BYTES);
        for _ in 0..LMCDS_SECTION1_BLOCKS {
            let mut b = vec![0u8; LMCDS_BLOCK244_BYTES];
            b[0..4].copy_from_slice(&10u32.to_le_bytes());
            v.extend_from_slice(&b);
        }
        let g = synthetic_group();
        for _ in 0..LMCDS_GROUPS {
            v.extend_from_slice(&g);
        }
        for _ in 0..LMCDS_SECTION3_BLOCKS {
            let mut b = vec![0u8; LMCDS_BLOCK260_BYTES];
            b[0] = 3;
            v.extend_from_slice(&b);
        }
        for _ in 0..LMCDS_SECTION4_RECORDS {
            for _ in 0..4 {
                v.extend_from_slice(&LMCDS_OFFSET_F32.to_le_bytes());
            }
            for _ in 0..3 {
                v.extend_from_slice(&LMCDS_OFFSET.to_le_bytes());
            }
        }
        assert_eq!(v.len(), LMCDS_BYTES);
        v
    }

    #[test]
    fn lmcds_reads_4_sections_and_closes_in_end() {
        let data = synthetic_lmcds();
        let d = Lmcds::parse(&data).unwrap();
        assert_eq!(d.blocks1.len(), 2);
        assert_eq!(d.blocks1[0].count(), 10);
        assert_eq!(d.blocks1[0].records().len(), 10);
        assert_eq!(d.groups.len(), 90);
        assert_eq!(d.groups[0].big.len(), 160);
        assert_eq!(d.groups[0].codes.len(), 8);
        assert_eq!(d.groups[0].floats, [0.0; 4]);
        assert_eq!(d.groups[0].ints, [0; 3]);
        assert_eq!(d.blocks3.len(), 18);
        assert_eq!(d.blocks3[0].count(), 3);
        assert_eq!(d.blocks3[0].records().len(), 3);
        assert_eq!(d.blocks3[0].tail().len(), 16);
        assert_eq!(d.records4.len(), 24);
        assert_eq!(d.records4[0].floats, [0.0; 4]);
        assert_eq!(d.records4[0].ints, [0; 3]);
    }

    #[test]
    fn lmcds_discounts_83_and_refuses_that_does_not_close() {
        let mut data = synthetic_lmcds();
        let o = LMCDS_SECTION1_BLOCKS * LMCDS_BLOCK244_BYTES;
        data[o..o + 4].copy_from_slice(&(LMCDS_OFFSET + 5).to_le_bytes());
        let o4 = LMCDS_BYTES - LMCDS_SECTION4_RECORDS * LMCDS_RECORD7_BYTES;
        data[o4..o4 + 4].copy_from_slice(&(LMCDS_OFFSET_F32 + 2.5).to_le_bytes());
        let d = Lmcds::parse(&data).unwrap();
        assert_eq!(d.groups[0].big[0], 5);
        assert_eq!(d.records4[0].floats[0], 2.5);

        let mut remained = data.clone();
        remained.push(0);
        assert!(matches!(
            Lmcds::parse(&remained),
            Err(LmcdsError::TrailingBytes { .. })
        ));
        assert!(matches!(
            Lmcds::parse(&data[..LMCDS_BYTES - 1]),
            Err(LmcdsError::TooShort { .. })
        ));
        let mut bad = data.clone();
        bad[0..4].copy_from_slice(&11u32.to_le_bytes());
        assert!(matches!(
            Lmcds::parse(&bad),
            Err(LmcdsError::BadRecordCount { count: 11, .. })
        ));
    }
}
