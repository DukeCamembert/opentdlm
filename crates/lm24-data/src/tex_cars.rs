//! Parser of the car textures (`Data\lmcars\lmcars.tex`).
//!
//! A variant of the track `.tex` (see [`crate::tex`]): the header has one palette per car, but each
//! texture record has the same layout.
//!
//! ```text
//! +0x000  u32   number of palettes N
//! +0x004  ...   the palettes: N × 0x400 bytes (256 colours × 4 bytes each)
//! +0x...  u32   number of textures, followed by the texture records
//! ```

use std::path::Path;

use crate::tex::{
    self, TexError, TexFormat, Texture, DEFAULT_PALETTE_INDEX, NAME_LEN, TEXTURE_HEADER_SIZE,
};

/// Size of each palette in the file (256 colours × 4 bytes = `0x400`).
pub const PALETTE_BYTES: usize = tex::PALETTE_BYTES;

/// Offset where the palettes start (right after the `u32` with their number).
pub const PALETTES_OFFSET: usize = 4;

/// A parsed car `.tex`. Keeps the whole file in memory.
#[derive(Debug, Clone)]
pub struct CarTexFile {
    bytes: Vec<u8>,
    /// Number of palettes in the header (`+0x000`).
    pub palette_count: u32,
    /// The raw palettes, `0x400` bytes each (256 colours × 4 bytes).
    pub palettes: Vec<Vec<u8>>,
    /// Number of textures (the field after the palettes).
    pub texture_count: u32,
    /// The texture records (same layout as the track `.tex`).
    pub textures: Vec<Texture>,
}

impl CarTexFile {
    /// Parses a car `.tex`. Must close exactly at the end of the file: if bytes are left, returns
    /// [`TexError::TrailingBytes`].
    pub fn parse(bytes: &[u8]) -> Result<Self, TexError> {
        // Minimum: the u32 with the number of palettes + the u32 with the number of textures.
        if bytes.len() < PALETTES_OFFSET + 4 {
            return Err(TexError::TooShort { len: bytes.len() });
        }

        let palette_count = u32::from_le_bytes(bytes[0..4].try_into().unwrap());

        // End of the palettes = 4 + palette_count * 0x400.
        let palettes_end = (palette_count as usize)
            .checked_mul(PALETTE_BYTES)
            .and_then(|n| n.checked_add(PALETTES_OFFSET))
            .ok_or(TexError::Truncated {
                at: PALETTES_OFFSET,
            })?;
        // After the palettes comes the u32 with the number of textures.
        let records_start = palettes_end
            .checked_add(4)
            .ok_or(TexError::Truncated { at: palettes_end })?;
        if records_start > bytes.len() {
            return Err(TexError::TooShort { len: bytes.len() });
        }

        let mut palettes = Vec::with_capacity(palette_count as usize);
        for i in 0..palette_count as usize {
            let o = PALETTES_OFFSET + i * PALETTE_BYTES;
            palettes.push(bytes[o..o + PALETTE_BYTES].to_vec());
        }

        let texture_count =
            u32::from_le_bytes(bytes[palettes_end..palettes_end + 4].try_into().unwrap());

        let mut textures = Vec::with_capacity(texture_count as usize);
        let mut pos = records_start;
        for _ in 0..texture_count {
            if pos + TEXTURE_HEADER_SIZE > bytes.len() {
                return Err(TexError::Truncated { at: pos });
            }
            let h = &bytes[pos..pos + TEXTURE_HEADER_SIZE];

            let mut name_raw = [0u8; NAME_LEN];
            name_raw.copy_from_slice(&h[0x00..NAME_LEN]);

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
            palette_count,
            palettes,
            texture_count,
            textures,
        })
    }

    /// Opens and parses a car `.tex` from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, TexError> {
        Ok(Self::parse(&std::fs::read(path)?)?)
    }

    /// The data bytes of a texture (all the mipmap levels).
    pub fn texture_data(&self, t: &Texture) -> &[u8] {
        &self.bytes[t.data_offset..t.data_offset + t.data_size as usize]
    }

    /// The palette of a texture, if it has one (field `+0x40` ≠ `0xFFFFFFFF`). The index in the
    /// file is 1-based.
    pub fn palette_for(&self, t: &Texture) -> Option<&[u8]> {
        if t.palette_index == DEFAULT_PALETTE_INDEX {
            return None;
        }
        let idx = t.palette_index.checked_sub(1)? as usize;
        self.palettes.get(idx).map(|p| p.as_slice())
    }

    /// True if the first mipmap level has some non-zero byte.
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

    /// Decodes the first mipmap level to `RGBA8`, with the decoder of the track `.tex`
    /// ([`crate::tex`]).
    pub fn decode_base_rgba8(&self, t: &Texture) -> Option<Vec<u8>> {
        let data = self.texture_data(t);
        let palette = self.palette_for(t);
        if t.format == TexFormat::Index8 && palette.is_none() {
            return None;
        }
        let buf = build_synthetic_track_tex(t, palette.unwrap_or(&[]), data);
        let f = tex::TexFile::parse(&buf).ok()?;
        f.decode_base_rgba8(&f.textures[0])
    }

    /// Mean colour (R, G, B) of the first mipmap level, ignoring transparent pixels (alpha 0).
    pub fn average_color(&self, t: &Texture) -> Option<(u8, u8, u8)> {
        let rgba = self.decode_base_rgba8(t)?;
        let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
        for px in rgba.chunks_exact(4) {
            if px[3] == 0 {
                continue;
            }
            r += px[0] as u64;
            g += px[1] as u64;
            b += px[2] as u64;
            n += 1;
        }
        if n == 0 {
            return Some((0, 0, 0));
        }
        Some(((r / n) as u8, (g / n) as u8, (b / n) as u8))
    }
}

/// Builds a synthetic track `.tex` (version 1) with one texture, to use the decoder of
/// [`crate::tex`] without duplicating it.
fn build_synthetic_track_tex(t: &Texture, palette: &[u8], data: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; tex::HEADER_SIZE];
    buf[0..4].copy_from_slice(&tex::VERSION.to_le_bytes());
    let n = palette.len().min(tex::PALETTE_BYTES);
    buf[4..4 + n].copy_from_slice(&palette[..n]);
    buf[0x404..0x408].copy_from_slice(&1u32.to_le_bytes());

    let mut h = [0u8; TEXTURE_HEADER_SIZE];
    h[0x00..NAME_LEN].copy_from_slice(&t.name_raw);
    h[0x20..0x24].copy_from_slice(&t.color_key.to_le_bytes());
    h[0x24..0x28].copy_from_slice(&t.width.to_le_bytes());
    h[0x28..0x2c].copy_from_slice(&t.height.to_le_bytes());
    h[0x2c..0x30].copy_from_slice(&(data.len() as u32).to_le_bytes());
    h[0x30..0x34].copy_from_slice(&t.mip_upper.to_le_bytes());
    h[0x34..0x38].copy_from_slice(&t.mip_lower.to_le_bytes());
    h[0x38..0x3c].copy_from_slice(&t.unknown.to_le_bytes());
    h[0x3c..0x40].copy_from_slice(&t.format_raw.to_le_bytes());
    // The palette goes in the synthetic header, so the record uses the default palette.
    h[0x40..0x44].copy_from_slice(&DEFAULT_PALETTE_INDEX.to_le_bytes());
    h[0x44..0x48].copy_from_slice(&t.data_flag.to_le_bytes());

    buf.extend_from_slice(&h);
    buf.extend_from_slice(data);
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth() -> Vec<u8> {
        let mut v = vec![0u8; PALETTES_OFFSET + 2 * PALETTE_BYTES + 4];
        v[0..4].copy_from_slice(&2u32.to_le_bytes());

        let p0 = PALETTES_OFFSET;
        v[p0 + 4..p0 + 8].copy_from_slice(&[1, 2, 3, 0]);
        let p1 = PALETTES_OFFSET + PALETTE_BYTES;
        v[p1 + 4..p1 + 8].copy_from_slice(&[10, 20, 30, 0]);
        v[p1 + 8..p1 + 12].copy_from_slice(&[40, 50, 60, 0]);

        let count_at = PALETTES_OFFSET + 2 * PALETTE_BYTES;
        v[count_at..count_at + 4].copy_from_slice(&1u32.to_le_bytes());

        let mut h = [0u8; TEXTURE_HEADER_SIZE];
        h[0..8].copy_from_slice(b"CARTEST\0");
        h[0x24..0x28].copy_from_slice(&2u32.to_le_bytes());
        h[0x28..0x2c].copy_from_slice(&1u32.to_le_bytes());
        h[0x2c..0x30].copy_from_slice(&2u32.to_le_bytes());
        h[0x3c..0x40].copy_from_slice(&5u32.to_le_bytes());
        h[0x40..0x44].copy_from_slice(&2u32.to_le_bytes());
        v.extend_from_slice(&h);
        v.extend_from_slice(&[1, 2]);
        v
    }

    #[test]
    fn parses_a_synthetic_file() {
        let f = CarTexFile::parse(&synth()).unwrap();
        assert_eq!(f.palette_count, 2);
        assert_eq!(f.palettes.len(), 2);
        assert_eq!(f.texture_count, 1);
        assert_eq!(f.textures.len(), 1);
        let t = &f.textures[0];
        assert_eq!(t.name(), "CARTEST");
        assert_eq!((t.width, t.height), (2, 1));
        assert_eq!(t.format, TexFormat::Index8);
        assert_eq!(t.palette_index, 2);
        assert_eq!(f.palette_for(t), Some(&f.palettes[1][..]));
    }

    #[test]
    fn decodes_index8_lane_selected_palette() {
        let f = CarTexFile::parse(&synth()).unwrap();
        let rgba = f.decode_base_rgba8(&f.textures[0]).unwrap();
        assert_eq!(rgba, vec![30, 20, 10, 255, 60, 50, 40, 255]);
    }

    #[test]
    fn rejects_trailing_bytes() {
        let mut v = synth();
        v.push(0);
        assert!(matches!(
            CarTexFile::parse(&v),
            Err(TexError::TrailingBytes { .. })
        ));
    }

    #[test]
    fn rejects_absurd_palette_count() {
        let mut v = synth();
        v[0..4].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
        assert!(matches!(
            CarTexFile::parse(&v),
            Err(TexError::TooShort { .. })
        ));
    }

    #[test]
    fn rejects_too_short() {
        assert!(matches!(
            CarTexFile::parse(&[0u8; 4]),
            Err(TexError::TooShort { len: 4 })
        ));
    }
}
