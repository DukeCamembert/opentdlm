//! Parser of `.tga` images (Truevision TGA), which the game uses for the loading screens
//! (`Data\Gfx\Loading\N.tga`) and other images in `Data\Gfx\`.
//!
//! Supported: true-color (24 or 32 bits per pixel), uncompressed (`imageType = 2`) and RLE
//! (`imageType = 10`), without a colour map. The pixels are BGR(A); the origin comes in
//! `imageDescriptor`.

use std::fmt;
use std::path::Path;

const HEADER_SIZE: usize = 18;

/// Error reading a `.tga`.
#[derive(Debug)]
pub enum TgaError {
    TooShort {
        len: usize,
    },
    /// Unsupported `imageType` (only 2 = uncompressed and 10 = RLE true-color).
    UnsupportedType(u8),
    /// Unsupported pixel depth (only 24 and 32 bits).
    UnsupportedDepth(u8),
    /// It has a colour map (not supported).
    ColorMap,
    /// The data end too early.
    Truncated,
    Io(std::io::Error),
}

impl fmt::Display for TgaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TgaError::TooShort { len } => write!(f, "file too short: {len} bytes"),
            TgaError::UnsupportedType(t) => write!(f, "imageType {t} not supported (only 2 and 10)"),
            TgaError::UnsupportedDepth(d) => {
                write!(f, "depth {d} bpp not supported (only 24/32)")
            }
            TgaError::ColorMap => write!(f, "TGA with a colour map is not supported"),
            TgaError::Truncated => write!(f, "the pixel data end too early"),
            TgaError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for TgaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TgaError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for TgaError {
    fn from(e: std::io::Error) -> Self {
        TgaError::Io(e)
    }
}

/// A parsed `.tga` image, in `RGBA8` with the origin at the top left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TgaImage {
    pub width: u32,
    pub height: u32,
    /// Pixels in `R,G,B,A` (4 bytes each), row by row from top to bottom.
    pub rgba: Vec<u8>,
}

impl TgaImage {
    /// Parses a `.tga` from its bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, TgaError> {
        if bytes.len() < HEADER_SIZE {
            return Err(TgaError::TooShort { len: bytes.len() });
        }
        let id_len = bytes[0] as usize;
        if bytes[1] != 0 {
            return Err(TgaError::ColorMap);
        }
        let image_type = bytes[2];
        let width = u16::from_le_bytes([bytes[12], bytes[13]]) as usize;
        let height = u16::from_le_bytes([bytes[14], bytes[15]]) as usize;
        let depth = bytes[16];
        let descriptor = bytes[17];
        let bpp = match depth {
            24 => 3usize,
            32 => 4,
            other => return Err(TgaError::UnsupportedDepth(other)),
        };

        let n = width * height;
        let mut pos = HEADER_SIZE + id_len;
        let mut pix: Vec<u8> = Vec::with_capacity(n * bpp);

        match image_type {
            2 => {
                let need = n * bpp;
                if bytes.len() < pos + need {
                    return Err(TgaError::Truncated);
                }
                pix.extend_from_slice(&bytes[pos..pos + need]);
            }
            10 => {
                while pix.len() < n * bpp {
                    if pos >= bytes.len() {
                        return Err(TgaError::Truncated);
                    }
                    let header = bytes[pos];
                    pos += 1;
                    let count = (header & 0x7F) as usize + 1;
                    if header & 0x80 != 0 {
                        // RLE packet: one pixel repeated `count` times.
                        if pos + bpp > bytes.len() {
                            return Err(TgaError::Truncated);
                        }
                        let px = bytes[pos..pos + bpp].to_vec();
                        pos += bpp;
                        for _ in 0..count {
                            pix.extend_from_slice(&px);
                        }
                    } else {
                        // Raw packet: `count` pixels.
                        let need = count * bpp;
                        if pos + need > bytes.len() {
                            return Err(TgaError::Truncated);
                        }
                        pix.extend_from_slice(&bytes[pos..pos + need]);
                        pos += need;
                    }
                }
                pix.truncate(n * bpp);
            }
            other => return Err(TgaError::UnsupportedType(other)),
        }

        // Normalises to RGBA with the origin at the top left.
        let top_origin = descriptor & 0x20 != 0;
        let right_origin = descriptor & 0x10 != 0;
        let mut rgba = vec![0u8; n * 4];
        for row in 0..height {
            let src_row = if top_origin { row } else { height - 1 - row };
            for col in 0..width {
                let src_col = if right_origin { width - 1 - col } else { col };
                let s = (src_row * width + src_col) * bpp;
                let d = (row * width + col) * 4;
                rgba[d] = pix[s + 2]; // R
                rgba[d + 1] = pix[s + 1]; // G
                rgba[d + 2] = pix[s]; // B
                rgba[d + 3] = if bpp == 4 { pix[s + 3] } else { 255 };
            }
        }

        Ok(Self {
            width: width as u32,
            height: height as u32,
            rgba,
        })
    }

    /// Opens and parses a `.tga` from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, TgaError> {
        Ok(Self::parse(&std::fs::read(path)?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth() -> Vec<u8> {
        let mut v = vec![0u8; HEADER_SIZE];
        v[2] = 2;
        v[12..14].copy_from_slice(&2u16.to_le_bytes());
        v[14..16].copy_from_slice(&2u16.to_le_bytes());
        v[16] = 24; // 24 bpp
        v[17] = 0x00;
        v.extend_from_slice(&[10, 20, 30]); // row1,col0 -> R=30,G=20,B=10
        v.extend_from_slice(&[40, 50, 60]); // row1,col1 -> R=60,G=50,B=40
        v.extend_from_slice(&[70, 80, 90]); // row0,col0 -> R=90,G=80,B=70
        v.extend_from_slice(&[100, 110, 120]); // row0,col1
        v
    }

    #[test]
    fn parses_and_flips_vertical() {
        let img = TgaImage::parse(&synth()).unwrap();
        assert_eq!((img.width, img.height), (2, 2));
        assert_eq!(&img.rgba[0..4], &[90, 80, 70, 255]);
        assert_eq!(&img.rgba[4..8], &[120, 110, 100, 255]);
        assert_eq!(&img.rgba[8..12], &[30, 20, 10, 255]);
    }

    #[test]
    fn rejects_unsupported_depth() {
        let mut v = synth();
        v[16] = 16;
        assert!(matches!(
            TgaImage::parse(&v),
            Err(TgaError::UnsupportedDepth(16))
        ));
    }

    #[test]
    fn rejects_truncated() {
        let mut v = synth();
        v.truncate(20);
        assert!(TgaImage::parse(&v).is_err());
    }
}
