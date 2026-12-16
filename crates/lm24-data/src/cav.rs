//! `.cav`: the lines of the race commentary (`Data\Commentary\<language>\*.cav`), and the index
//! `Comment.dat`.
//!
//! A `.cav` is raw PCM: signed 16-bit little-endian, mono, without a header, at 22 050 Hz.

use std::fmt;
use std::path::Path;

/// The sample rate of the `.cav` files (and of the game audio): 22 050 Hz.
pub const CAV_RATE: u32 = 22050;

/// Size of the name field in `Comment.dat` (name + `0x00` + `0xCD` padding).
pub const COMMENT_NAME_FIELD: usize = 32;

/// Padding of the unused part of a name field.
pub const COMMENT_FIELD_FILLER: u8 = 0xCD;

/// Error opening/parsing a `.cav` or `Comment.dat`.
#[derive(Debug)]
pub enum CavError {
    /// Input/output failure.
    Io(std::io::Error),
    /// Odd length: it cannot be 16 bits.
    OddLength(usize),
    /// A name field is outside the file.
    BadField { at: usize },
}

impl fmt::Display for CavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CavError::Io(e) => write!(f, "I/O error: {e}"),
            CavError::OddLength(n) => {
                write!(
                    f,
                    "file with {n} bytes (odd): it cannot be 16-bit PCM"
                )
            }
            CavError::BadField { at } => write!(f, "invalid name field at {at:#X}"),
        }
    }
}

impl From<std::io::Error> for CavError {
    fn from(e: std::io::Error) -> Self {
        CavError::Io(e)
    }
}

impl std::error::Error for CavError {}

/// A `.cav`: a commentary line, read as 16-bit samples.
#[derive(Debug, Clone)]
pub struct Cav {
    data: Vec<u8>,
}

impl Cav {
    /// Reads a `.cav` of the installation at run time.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CavError> {
        Ok(Self::from_bytes(std::fs::read(path)?)?)
    }

    /// Parses bytes already in memory.
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, CavError> {
        if data.len() % 2 != 0 {
            return Err(CavError::OddLength(data.len()));
        }
        Ok(Cav { data })
    }

    /// All the samples, in order.
    pub fn samples(&self) -> impl Iterator<Item = i16> + '_ {
        self.data
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
    }
}

/// An entry of the index: the name of a `.cav` and the declared size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentaryEntry {
    /// File name (e.g. `a01.cav`).
    pub name: String,
    /// The `u32` right before the name field.
    pub size: u32,
    /// Where the name field starts, inside `Comment.dat`.
    pub field_offset: usize,
}

/// A name field of `Comment.dat` is valid if it is `name (printable ASCII)` + `0x00` + `0xCD…` up
/// to 32 bytes.
fn parse_name_field(data: &[u8], start: usize) -> Option<CommentaryEntry> {
    let field = data.get(start..start + COMMENT_NAME_FIELD)?;
    let nul = field.iter().position(|&c| c == 0)?;
    if nul == 0 || nul + 1 > COMMENT_NAME_FIELD {
        return None;
    }
    if !field[nul + 1..].iter().all(|&c| c == COMMENT_FIELD_FILLER) {
        return None;
    }
    let name = std::str::from_utf8(&field[..nul]).ok()?;
    if !name
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'.')
    {
        return None;
    }
    if !name.ends_with(".cav") {
        return None;
    }
    let size = data.get(start.checked_sub(4)?..start)?;
    Some(CommentaryEntry {
        name: name.to_string(),
        size: u32::from_le_bytes([size[0], size[1], size[2], size[3]]),
        field_offset: start,
    })
}

/// The index `Comment.dat`, in file order.
#[derive(Debug, Clone)]
pub struct CommentaryIndex {
    entries: Vec<CommentaryEntry>,
}

impl CommentaryIndex {
    /// Reads the `Comment.dat` of the installation.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CavError> {
        Ok(Self::parse(&std::fs::read(path)?))
    }

    /// Extracts the name fields. A field starts where the 32 bytes are `name` + `0x00` + `0xCD…`;
    /// the size comes right before it.
    pub fn parse(data: &[u8]) -> Self {
        let mut entries = Vec::new();
        let mut i = 0usize;
        while i + COMMENT_NAME_FIELD + 4 <= data.len() {
            if let Some(e) = parse_name_field(data, i) {
                entries.push(e);
                i += COMMENT_NAME_FIELD;
            } else {
                i += 1;
            }
        }
        CommentaryIndex { entries }
    }

    /// The fields, in order.
    pub fn entries(&self) -> &[CommentaryEntry] {
        &self.entries
    }

    /// The first field with this name (ignoring case).
    pub fn find(&self, name: &str) -> Option<&CommentaryEntry> {
        self.entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
    }
}
