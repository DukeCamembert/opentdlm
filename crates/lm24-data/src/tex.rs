//! Parser of the `.tex` textures (renderer `d3ddll.dll`).
//!
//! A track `.tex` starts with a `0x408`-byte header and then has `n` texture records of `0x48`
//! bytes, each followed by its data:
//!
//! ```text
//! +0x000  u32       version (1)
//! +0x004  0x400     palette: 256 colours × 4 bytes (used by the 8-bit textures)
//! +0x404  u32       number of textures
//! ```
//!
//! Each record has the name (`char[0x20]`), the colour key (`+0x20`), the width, height and data
//! size, the format (`+0x3c`) and the palette index (`+0x40`).

use std::fmt;
use std::path::Path;

/// Version expected at `+0x000` of the track `.tex`.
pub const VERSION: u32 = 1;
/// Number of colours of the palette.
pub const PALETTE_COLORS: usize = 256;
/// Size of the palette in bytes (256 × 4).
pub const PALETTE_BYTES: usize = PALETTE_COLORS * 4; // 0x400
/// Size of the file header (`0x408`).
pub const HEADER_SIZE: usize = 4 + PALETTE_BYTES + 4;
/// Size of the header of each texture (`0x48`).
pub const TEXTURE_HEADER_SIZE: usize = 0x48;
/// Size of the name field.
pub const NAME_LEN: usize = 0x20;
/// The "default" palette index.
pub const DEFAULT_PALETTE_INDEX: u32 = 0xFFFF_FFFF;
/// Bit 31 of the colour key field = "has a colour key / is paletted".
pub const COLOR_KEY_FLAG: u32 = 0x8000_0000;

/// Error opening/parsing a `.tex`.
#[derive(Debug)]
pub enum TexError {
    /// File too short for the header.
    TooShort { len: usize },
    /// Version other than 1 (e.g. `lmcars.tex`, version 99).
    BadVersion(u32),
    /// A record/its data would go beyond the end of the file.
    Truncated { at: usize },
    /// Bytes were left at the end of the parse (the layout does not match).
    TrailingBytes { consumed: usize, total: usize },
    /// Input/output failure.
    Io(std::io::Error),
}

impl fmt::Display for TexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TexError::TooShort { len } => write!(
                f,
                "file too short: {len} bytes, the header needs {HEADER_SIZE}"
            ),
            TexError::BadVersion(v) => write!(
                f,
                "version {v} not supported (expected {VERSION}); probably the car variant"
            ),
            TexError::Truncated { at } => {
                write!(f, "record/data beyond the end of the file (at {at})")
            }
            TexError::TrailingBytes { consumed, total } => write!(
                f,
                "{total} - {consumed} bytes left at the end (the layout does not close)"
            ),
            TexError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for TexError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TexError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for TexError {
    fn from(e: std::io::Error) -> Self {
        TexError::Io(e)
    }
}

/// Pixel format of a texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexFormat {
    /// 8 bits per pixel (palette index).
    Index8,
    /// 16 bits per pixel (RGB565).
    Rgb565,
    /// 32 bits per pixel.
    Rgba32,
    /// Unknown format (the raw value is kept).
    Unknown(u32),
}

impl TexFormat {
    /// Converts the raw value of field `+0x3c`.
    pub fn from_raw(raw: u32) -> Self {
        match raw {
            5 => TexFormat::Index8,
            10 => TexFormat::Rgb565,
            0x14 => TexFormat::Rgba32,
            other => TexFormat::Unknown(other),
        }
    }

    /// Bits per pixel, if known.
    pub fn bits(self) -> Option<u32> {
        match self {
            TexFormat::Index8 => Some(8),
            TexFormat::Rgb565 => Some(16),
            TexFormat::Rgba32 => Some(32),
            TexFormat::Unknown(_) => None,
        }
    }
}

/// A texture record (header of `0x48` bytes + reference to the data).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texture {
    /// Raw name (`char[0x20]`).
    pub name_raw: [u8; NAME_LEN],
    /// Transparency colour key (bits 0–30) + bit 31 (`COLOR_KEY_FLAG`).
    pub color_key: u32,
    pub width: u32,
    pub height: u32,
    /// Size of the data, with all the mipmap levels.
    pub data_size: u32,
    pub mip_upper: u32,
    pub mip_lower: u32,
    /// Field `+0x38`, not identified (seen 3/4).
    pub unknown: u32,
    pub format: TexFormat,
    /// Raw value of the format (`+0x3c`).
    pub format_raw: u32,
    pub palette_index: u32,
    pub data_flag: u32,
    /// Where the data start in the file.
    pub data_offset: usize,
}

impl Texture {
    /// Name as text (cut at the first NUL).
    pub fn name(&self) -> String {
        let end = self
            .name_raw
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(NAME_LEN);
        String::from_utf8_lossy(&self.name_raw[..end]).into_owned()
    }

    /// True if bit 31 of the colour key is set (texture with transparency/palette).
    pub fn has_color_key(&self) -> bool {
        self.color_key & COLOR_KEY_FLAG != 0
    }

    /// The colour key as `(R, G, B)`, if the texture has one (bit 31 set). The field is a COLORREF
    /// (`0x00BBGGRR`).
    pub fn color_key_rgb(&self) -> Option<(u8, u8, u8)> {
        if !self.has_color_key() {
            return None;
        }
        Some((
            self.color_key as u8,
            (self.color_key >> 8) as u8,
            (self.color_key >> 16) as u8,
        ))
    }

    /// Size of the first mipmap level (the base image), in bytes.
    pub fn base_level_size(&self) -> Option<usize> {
        let bpp = self.format.bits()? as usize;
        Some(self.width as usize * self.height as usize * bpp / 8)
    }
}

/// A parsed track `.tex`. Keeps the whole file in memory.
#[derive(Debug, Clone)]
pub struct TexFile {
    bytes: Vec<u8>,
    /// RGBA8 pixels that replace those of the file in a texture (by index): what `LoadSky` of
    /// `d3ddll.dll` does to `SKY1..SKY5`.
    substitutes: std::collections::HashMap<usize, Vec<u8>>,
    pub version: u32,
    /// Raw palette: 256 colours × 4 bytes.
    pub palette: Vec<u8>,
    pub textures: Vec<Texture>,
}

impl TexFile {
    /// Parses a `.tex` (version 1).
    pub fn parse(bytes: &[u8]) -> Result<Self, TexError> {
        if bytes.len() < HEADER_SIZE {
            return Err(TexError::TooShort { len: bytes.len() });
        }

        let version = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        if version != VERSION {
            return Err(TexError::BadVersion(version));
        }
        let palette = bytes[4..4 + PALETTE_BYTES].to_vec();
        let count = u32::from_le_bytes(bytes[0x404..0x408].try_into().unwrap());

        let mut textures = Vec::with_capacity(count as usize);
        let mut pos = HEADER_SIZE;
        for _ in 0..count {
            if pos + TEXTURE_HEADER_SIZE > bytes.len() {
                return Err(TexError::Truncated { at: pos });
            }
            let h = &bytes[pos..pos + TEXTURE_HEADER_SIZE];

            let mut name_raw = [0u8; NAME_LEN];
            name_raw.copy_from_slice(&h[0x00..0x20]);

            let u32_at = |o: usize| u32::from_le_bytes(h[o..o + 4].try_into().unwrap());
            let data_size = u32_at(0x2c);
            let format_raw = u32_at(0x3c);
            let data_offset = pos + TEXTURE_HEADER_SIZE;

            textures.push(Texture {
                name_raw,
                color_key: u32_at(0x20),
                width: u32_at(0x24),
                height: u32_at(0x28),
                data_size,
                mip_upper: u32_at(0x30),
                mip_lower: u32_at(0x34),
                unknown: u32_at(0x38),
                format: TexFormat::from_raw(format_raw),
                format_raw,
                palette_index: u32_at(0x40),
                data_flag: u32_at(0x44),
                data_offset,
            });

            pos = data_offset + data_size as usize;
            if pos > bytes.len() {
                return Err(TexError::Truncated { at: data_offset });
            }
        }

        if pos != bytes.len() {
            return Err(TexError::TrailingBytes {
                consumed: pos,
                total: bytes.len(),
            });
        }

        Ok(Self {
            bytes: bytes.to_vec(),
            substitutes: std::collections::HashMap::new(),
            version,
            palette,
            textures,
        })
    }

    /// Replaces the pixels of texture `index` by `rgba` (`width × height × 4` bytes, the same width
    /// and height as the record).
    pub fn replace_rgba(&mut self, index: usize, rgba: Vec<u8>) -> bool {
        let Some(t) = self.textures.get(index) else {
            return false;
        };
        if rgba.len() != t.width as usize * t.height as usize * 4 {
            return false;
        }
        self.substitutes.insert(index, rgba);
        true
    }

    /// Like [`Self::replace_rgba`], but with another size: the texture becomes `width × height`
    /// (*HD Sky*, improvement: the `sky4.dat` images are twice the `.tex` `SKY1..SKY5`). Only the
    /// base texture changes; the file data stays.
    pub fn replace_rgba_with_size(
        &mut self,
        index: usize,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> bool {
        if rgba.len() != width as usize * height as usize * 4 {
            return false;
        }
        let Some(t) = self.textures.get_mut(index) else {
            return false;
        };
        (t.width, t.height) = (width, height);
        self.substitutes.insert(index, rgba);
        true
    }

    /// Opens and parses a `.tex` from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, TexError> {
        Ok(Self::parse(&std::fs::read(path)?)?)
    }

    /// The data bytes of a texture (all the mipmap levels).
    pub fn texture_data(&self, t: &Texture) -> &[u8] {
        &self.bytes[t.data_offset..t.data_offset + t.data_size as usize]
    }

    /// True if the first mipmap level has some non-zero byte. Useful to skip the empty `Composite`
    /// textures.
    pub fn base_level_has_data(&self, t: &Texture) -> bool {
        match t.base_level_size() {
            Some(n) => self
                .texture_data(t)
                .get(..n)
                .map(|s| s.iter().any(|&b| b != 0))
                .unwrap_or(false),
            None => false,
        }
    }

    /// A palette colour as raw `[b, g, r, x]`.
    pub fn palette_color(&self, i: usize) -> [u8; 4] {
        let o = i * 4;
        [
            self.palette[o],
            self.palette[o + 1],
            self.palette[o + 2],
            self.palette[o + 3],
        ]
    }

    /// Decodes the first mipmap level to `RGBA8`. Pixels equal to the colour key (if the texture
    /// has one) become transparent.
    pub fn decode_base_rgba8(&self, t: &Texture) -> Option<Vec<u8>> {
        if let Some(px) = self
            .textures
            .iter()
            .position(|x| std::ptr::eq(x, t))
            .and_then(|i| self.substitutes.get(&i))
        {
            return Some(px.clone());
        }
        let data = self.texture_data(t);
        let n = t.width as usize * t.height as usize;
        let mut out = Vec::with_capacity(n * 4);
        let key = t.color_key_rgb();
        let alpha = |r: u8, g: u8, b: u8| -> u8 {
            if key == Some((r, g, b)) {
                0
            } else {
                255
            }
        };

        match t.format {
            TexFormat::Index8 => {
                if data.len() < n {
                    return None;
                }
                for &idx in &data[..n] {
                    let [b, g, r, _] = self.palette_color(idx as usize);
                    out.extend_from_slice(&[r, g, b, alpha(r, g, b)]);
                }
            }
            TexFormat::Rgb565 => {
                if data.len() < n * 2 {
                    return None;
                }
                for px in data[..n * 2].chunks_exact(2) {
                    let v = u16::from_le_bytes([px[0], px[1]]);
                    let r5 = ((v >> 11) & 0x1F) as u8;
                    let g6 = ((v >> 5) & 0x3F) as u8;
                    let b5 = (v & 0x1F) as u8;
                    // Expands 5/6 bits to 8.
                    let r = (r5 << 3) | (r5 >> 2);
                    let g = (g6 << 2) | (g6 >> 4);
                    let b = (b5 << 3) | (b5 >> 2);
                    out.extend_from_slice(&[r, g, b, alpha(r, g, b)]);
                }
            }
            TexFormat::Rgba32 => {
                if data.len() < n * 4 {
                    return None;
                }
                for px in data[..n * 4].chunks_exact(4) {
                    // B,G,R,X → R,G,B.
                    let (r, g, b) = (px[2], px[1], px[0]);
                    out.extend_from_slice(&[r, g, b, alpha(r, g, b)]);
                }
            }
            TexFormat::Unknown(_) => return None,
        }

        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth() -> Vec<u8> {
        let mut v = vec![0u8; HEADER_SIZE];
        v[0..4].copy_from_slice(&VERSION.to_le_bytes());
        v[4 + 4..4 + 8].copy_from_slice(&[10, 20, 30, 0]);
        v[4 + 8..4 + 12].copy_from_slice(&[40, 50, 60, 0]);
        v[0x404..0x408].copy_from_slice(&1u32.to_le_bytes());

        let mut h = [0u8; TEXTURE_HEADER_SIZE];
        h[0..6].copy_from_slice(b"TEST\0\0");
        h[0x24..0x28].copy_from_slice(&2u32.to_le_bytes());
        h[0x28..0x2c].copy_from_slice(&1u32.to_le_bytes());
        h[0x2c..0x30].copy_from_slice(&2u32.to_le_bytes());
        h[0x3c..0x40].copy_from_slice(&5u32.to_le_bytes());
        h[0x40..0x44].copy_from_slice(&DEFAULT_PALETTE_INDEX.to_le_bytes());
        v.extend_from_slice(&h);
        v.extend_from_slice(&[1, 2]);
        v
    }

    #[test]
    fn parses_a_synthetic_file() {
        let f = TexFile::parse(&synth()).unwrap();
        assert_eq!(f.version, 1);
        assert_eq!(f.textures.len(), 1);
        let t = &f.textures[0];
        assert_eq!(t.name(), "TEST");
        assert_eq!((t.width, t.height), (2, 1));
        assert_eq!(t.format, TexFormat::Index8);
        assert_eq!(t.base_level_size(), Some(2));
    }

    #[test]
    fn decodes_index8_palette_lane() {
        let f = TexFile::parse(&synth()).unwrap();
        let rgba = f.decode_base_rgba8(&f.textures[0]).unwrap();
        assert_eq!(rgba, vec![30, 20, 10, 255, 60, 50, 40, 255]);
    }

    #[test]
    fn color_key_becomes_transparent() {
        let mut v = synth();
        let off = HEADER_SIZE + 0x20;
        v[off..off + 4].copy_from_slice(&0x800A_141Eu32.to_le_bytes());
        let f = TexFile::parse(&v).unwrap();
        assert_eq!(f.textures[0].color_key_rgb(), Some((30, 20, 10)));
        let rgba = f.decode_base_rgba8(&f.textures[0]).unwrap();
        assert_eq!(&rgba[0..4], &[30, 20, 10, 0]);
        assert_eq!(&rgba[4..8], &[60, 50, 40, 255]);
    }

    #[test]
    fn rejects_wrong_version() {
        let mut v = synth();
        v[0..4].copy_from_slice(&99u32.to_le_bytes());
        assert!(matches!(TexFile::parse(&v), Err(TexError::BadVersion(99))));
    }

    #[test]
    fn rejects_trailing_bytes() {
        let mut v = synth();
        v.push(0);
        assert!(matches!(
            TexFile::parse(&v),
            Err(TexError::TrailingBytes { .. })
        ));
    }

    #[test]
    fn rejects_too_short() {
        assert!(matches!(
            TexFile::parse(&[0u8; 10]),
            Err(TexError::TooShort { len: 10 })
        ));
    }
}
