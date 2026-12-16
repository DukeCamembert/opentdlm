//! The colours by weather: the 34 files `Data\Colour\track.co0` … `track.co33` and the index
//! `Data\Colour\colours.txt`.
//!
//! - `colours.txt` is plain text with the name of each weather index; each line is `NAME` or `A-B
//!   NAME`.
//! - Each `track.coN` has exactly 352 bytes = 88 little-endian `u32` values. The meaning of the
//!   slots is in [`crate::colour_map`].

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// How many `u32` values each `track.coN` has.
pub const WORDS_PER_FILE: usize = 88;
/// Size of each `track.coN`, in bytes (`88 × 4`).
pub const FILE_BYTES: usize = WORDS_PER_FILE * 4;

/// The positions (`u32`) the game uses as RGB colours (the trio is `slot`, `slot+1`, `slot+2`),
/// from `FUN_00466310`/`FUN_004669e0`.
pub const COLOUR_SLOTS: [usize; 5] = [1, 7, 28, 31, 49];

/// A colour with 8 bits per component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({:3},{:3},{:3})", self.r, self.g, self.b)
    }
}

/// A loaded `track.coN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackColour {
    /// The index `N` of the file (`track.coN`).
    pub index: u32,
    /// The 88 `u32` values (little-endian), in file order.
    pub words: [u32; WORDS_PER_FILE],
}

impl TrackColour {
    /// Parses the 352 bytes of a `track.coN`.
    pub fn from_bytes(index: u32, bytes: &[u8]) -> Result<Self, ColourError> {
        if bytes.len() != FILE_BYTES {
            return Err(ColourError::BadSize {
                index,
                size: bytes.len(),
            });
        }
        let mut words = [0u32; WORDS_PER_FILE];
        for (i, w) in words.iter_mut().enumerate() {
            let o = i * 4;
            *w = u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        }
        Ok(Self { index, words })
    }

    /// Opens a `track.coN` from disk.
    pub fn open(index: u32, path: impl AsRef<Path>) -> Result<Self, ColourError> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|source| ColourError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_bytes(index, &bytes)
    }

    /// The `u32` value in the given slot.
    pub fn word(&self, slot: usize) -> Option<u32> {
        self.words.get(slot).copied()
    }

    /// Reads slots `(slot, slot+1, slot+2)` as a colour if the three components fit in `u8`;
    /// otherwise `None`.
    pub fn rgb_at(&self, slot: usize) -> Option<Rgb> {
        let r = self.word(slot)?;
        let g = self.word(slot + 1)?;
        let b = self.word(slot + 2)?;
        if r > 255 || g > 255 || b > 255 {
            return None;
        }
        Some(Rgb {
            r: r as u8,
            g: g as u8,
            b: b as u8,
        })
    }

    /// The trios of [`COLOUR_SLOTS`] this file really has as a colour.
    pub fn known_colours(&self) -> Vec<(usize, Rgb)> {
        COLOUR_SLOTS
            .iter()
            .filter_map(|&s| self.rgb_at(s).map(|c| (s, c)))
            .collect()
    }
}

/// The names of the weather/time of day, read from `colours.txt`.
#[derive(Debug, Clone, Default)]
pub struct ColourNames {
    /// `index → name`, by increasing index.
    pub entries: Vec<(u32, String)>,
}

impl ColourNames {
    /// Parses the text of `colours.txt`. Each useful line is `NAME` or `A-B NAME` (the range is
    /// expanded).
    pub fn parse(text: &str) -> Self {
        let mut map: BTreeMap<u32, String> = BTreeMap::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let mut it = line.splitn(2, char::is_whitespace);
            let head = it.next().unwrap_or("");
            let name = it.next().unwrap_or("").trim();
            if name.is_empty() {
                continue;
            }
            let (first, last) = match head.split_once('-') {
                Some((a, b)) => (a, b),
                None => (head, head),
            };
            let (Ok(first), Ok(last)) = (first.trim().parse::<u32>(), last.trim().parse::<u32>())
            else {
                continue;
            };
            for i in first..=last {
                map.insert(i, name.to_string());
            }
        }
        Self {
            entries: map.into_iter().collect(),
        }
    }

    /// The name of the given index.
    pub fn name(&self, index: u32) -> Option<&str> {
        self.entries
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, n)| n.as_str())
    }

    /// How many indices have a name.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there is no name.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The largest index with a name.
    pub fn max_index(&self) -> Option<u32> {
        self.entries.iter().map(|(i, _)| *i).max()
    }
}

/// The set: the `track.coN` files and the names of `colours.txt`.
#[derive(Debug, Clone)]
pub struct ColourSet {
    /// The `track.coN` files, by increasing index.
    pub colours: Vec<TrackColour>,
    /// The names of `colours.txt`.
    pub names: ColourNames,
}

impl ColourSet {
    /// Reads the folder `Data\Colour` (`colours.txt` and all the `track.coN`).
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, ColourError> {
        let dir = dir.as_ref();

        let names_path = dir.join("colours.txt");
        let text = std::fs::read_to_string(&names_path).map_err(|source| ColourError::Io {
            path: names_path.clone(),
            source,
        })?;
        let names = ColourNames::parse(&text);

        let mut colours = Vec::new();
        let read_dir = std::fs::read_dir(dir).map_err(|source| ColourError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        for entry in read_dir {
            let entry = entry.map_err(|source| ColourError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
            let path = entry.path();
            if let Some(index) = colour_index_from_file_name(&path) {
                colours.push(TrackColour::open(index, &path)?);
            }
        }
        colours.sort_by_key(|c| c.index);

        Ok(Self { colours, names })
    }

    /// The file of the given index.
    pub fn get(&self, index: u32) -> Option<&TrackColour> {
        self.colours.iter().find(|c| c.index == index)
    }

    /// The name of the given index (from `colours.txt`).
    pub fn name(&self, index: u32) -> Option<&str> {
        self.names.name(index)
    }

    /// All the indices present, in order.
    pub fn indices(&self) -> Vec<u32> {
        self.colours.iter().map(|c| c.index).collect()
    }
}

/// Extracts the index from a name `track.coN` (only digits after `track.co`).
fn colour_index_from_file_name(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix("track.co")?;
    rest.parse::<u32>().ok()
}

/// Error reading the colours by weather.
#[derive(Debug)]
pub enum ColourError {
    /// Input/output failure in a file.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// A `track.coN` of the wrong size.
    BadSize { index: u32, size: usize },
}

impl fmt::Display for ColourError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ColourError::Io { path, source } => {
                write!(f, "I/O error in {}: {source}", path.display())
            }
            ColourError::BadSize { index, size } => {
                write!(f, "track.co{index}: {size} bytes (expected {FILE_BYTES})")
            }
        }
    }
}

impl std::error::Error for ColourError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ColourError::Io { source, .. } => Some(source),
            ColourError::BadSize { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_with_ranges_and_singles() {
        let names = ColourNames::parse("0      alone\n\n3-5     a group\n7\tname with spaces\n");
        assert_eq!(names.name(0), Some("alone"));
        assert_eq!(names.name(3), Some("a group"));
        assert_eq!(names.name(5), Some("a group"));
        assert_eq!(names.name(6), None);
        assert_eq!(names.name(7), Some("name with spaces"));
        assert_eq!(names.len(), 5);
        assert_eq!(names.max_index(), Some(7));
    }

    #[test]
    fn reads_88_little_endian_words() {
        let mut bytes = vec![0u8; FILE_BYTES];
        bytes[0..4].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        bytes[FILE_BYTES - 4..].copy_from_slice(&7u32.to_le_bytes());
        let c = TrackColour::from_bytes(9, &bytes).unwrap();
        assert_eq!(c.index, 9);
        assert_eq!(c.word(0), Some(0x1122_3344));
        assert_eq!(c.word(87), Some(7));
        assert_eq!(c.word(88), None);
    }

    #[test]
    fn rejects_a_wrong_size() {
        let err = TrackColour::from_bytes(0, &[0u8; 10]).unwrap_err();
        assert!(matches!(err, ColourError::BadSize { index: 0, size: 10 }));
    }

    #[test]
    fn a_triple_above_255_is_not_a_colour() {
        let mut bytes = vec![0u8; FILE_BYTES];
        bytes[28..32].copy_from_slice(&10u32.to_le_bytes());
        bytes[32..36].copy_from_slice(&20u32.to_le_bytes());
        bytes[36..40].copy_from_slice(&300u32.to_le_bytes());
        let c = TrackColour::from_bytes(0, &bytes).unwrap();
        assert_eq!(c.rgb_at(7), None);
        bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
        bytes[8..12].copy_from_slice(&2u32.to_le_bytes());
        bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
        let c = TrackColour::from_bytes(0, &bytes).unwrap();
        assert_eq!(c.rgb_at(1), Some(Rgb { r: 1, g: 2, b: 3 }));
    }

    #[test]
    fn parses_the_colour_index_from_a_file_name() {
        assert_eq!(
            colour_index_from_file_name(Path::new("x/track.co29")),
            Some(29)
        );
        assert_eq!(
            colour_index_from_file_name(Path::new("x/colours.txt")),
            None
        );
        assert_eq!(colour_index_from_file_name(Path::new("x/track.co")), None);
    }
}
