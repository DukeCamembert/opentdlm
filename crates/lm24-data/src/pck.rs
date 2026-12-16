//! Parser of the `.pck`, the frontend's resource package (`Data\Frontend\lemans.pck`), from the
//! reader `FUN_10009ea0` of `frontend.dll`:
//!
//! ```text
//! +0x00  char[4]   "PACK"
//! +0x04  u32       number of resources (n)
//! +0x08  ...       n resources, EACH FOLLOWED BY ITS DATA:
//!                    char[3]    type code (e.g. "f24", "lmf", "wav")
//!                    char[0x20] name (padded with spaces; includes the extension)
//!                    u32        data size
//!                    ...        data
//! ```

use std::fmt;
use std::ops::Range;
use std::path::Path;

/// Signature at the start of the file.
pub const MAGIC: &[u8; 4] = b"PACK";
/// Size of the type code of each resource.
pub const TYPE_LEN: usize = 3;
/// Size of the name field of each resource.
pub const NAME_LEN: usize = 0x20;
/// Size of the file header (`"PACK"` + `u32`).
pub const HEADER_SIZE: usize = 8;
/// Size of the header of each resource (`3 + 0x20 + 4`).
pub const ENTRY_HEADER_SIZE: usize = TYPE_LEN + NAME_LEN + 4;

/// Error opening/parsing a `.pck`.
#[derive(Debug)]
pub enum PckError {
    /// File too short.
    TooShort { len: usize },
    /// Signature other than `PACK`.
    BadMagic([u8; 4]),
    /// A resource would go beyond the end of the file.
    Truncated { at: usize },
    /// Bytes were left at the end of the parse (the layout does not match).
    TrailingBytes { consumed: usize, total: usize },
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for PckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PckError::TooShort { len } => write!(f, "file too short ({len} bytes)"),
            PckError::BadMagic(m) => write!(f, "invalid signature: {m:?} (expected 'PACK')"),
            PckError::Truncated { at } => write!(f, "resource beyond the end of the file ({at:#X})"),
            PckError::TrailingBytes { consumed, total } => {
                write!(
                    f,
                    "{} bytes left (read {consumed} of {total})",
                    total - consumed
                )
            }
            PckError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for PckError {}

impl From<std::io::Error> for PckError {
    fn from(e: std::io::Error) -> Self {
        PckError::Io(e)
    }
}

/// 64-bit FNV-1a, to compare data between tools.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// A resource of the package.
#[derive(Debug, Clone)]
pub struct PckEntry {
    /// Type code (3 characters, e.g. `f24`, `lmf`, `wav`).
    pub type_code: String,
    /// Resource name (without the padding spaces; includes the extension).
    pub name: String,
    /// Data size.
    pub size: u32,
    /// Where the data are in the file.
    pub data: Range<usize>,
}

impl PckEntry {
    /// The extension of the resource (from the name, in lower case).
    pub fn extension(&self) -> Option<String> {
        self.name
            .rsplit_once('.')
            .map(|(_, e)| e.trim().to_ascii_lowercase())
    }
}

/// The parsed `.pck`.
#[derive(Debug)]
pub struct PckFile {
    data: Vec<u8>,
    /// The resources, in file order.
    pub entries: Vec<PckEntry>,
}

impl PckFile {
    /// Opens and parses a `.pck` (reads the file of the installation at run time).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, PckError> {
        let data = std::fs::read(path)?;
        Self::parse(data)
    }

    /// Parses a `.pck` already in memory.
    pub fn parse(data: Vec<u8>) -> Result<Self, PckError> {
        let len = data.len();
        if len < HEADER_SIZE {
            return Err(PckError::TooShort { len });
        }
        if &data[0..4] != MAGIC {
            return Err(PckError::BadMagic([data[0], data[1], data[2], data[3]]));
        }
        let count = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;

        let mut entries = Vec::with_capacity(count.min(4096));
        let mut p = HEADER_SIZE;
        for _ in 0..count {
            if p + ENTRY_HEADER_SIZE > len {
                return Err(PckError::Truncated { at: p });
            }
            let type_code = String::from_utf8_lossy(&data[p..p + TYPE_LEN]).into_owned();
            let raw_name = &data[p + TYPE_LEN..p + TYPE_LEN + NAME_LEN];
            let end = raw_name.iter().position(|&c| c == 0).unwrap_or(NAME_LEN);
            let name = String::from_utf8_lossy(&raw_name[..end])
                .trim_end()
                .to_string();
            let size = u32::from_le_bytes([
                data[p + TYPE_LEN + NAME_LEN],
                data[p + TYPE_LEN + NAME_LEN + 1],
                data[p + TYPE_LEN + NAME_LEN + 2],
                data[p + TYPE_LEN + NAME_LEN + 3],
            ]);
            let start = p + ENTRY_HEADER_SIZE;
            let stop = start + size as usize;
            if stop > len {
                return Err(PckError::Truncated { at: stop });
            }
            entries.push(PckEntry {
                type_code,
                name,
                size,
                data: start..stop,
            });
            p = stop;
        }
        if p != len {
            return Err(PckError::TrailingBytes {
                consumed: p,
                total: len,
            });
        }
        Ok(PckFile { data, entries })
    }

    /// The bytes of the file.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The data of a resource.
    pub fn data_of(&self, e: &PckEntry) -> &[u8] {
        &self.data[e.data.clone()]
    }

    /// Finds a resource by name (ignoring case).
    pub fn entry(&self, name: &str) -> Option<&PckEntry> {
        self.entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
    }
}
