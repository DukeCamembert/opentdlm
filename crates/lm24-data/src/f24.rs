//! Parser of the frontend's `.f24` image format.
//!
//! The `.f24` is the game's own uncompressed image format:
//!
//! ```text
//! +0x00   4 bytes   signature "F24\0"
//! +0x04   u32 LE    width in pixels
//! +0x08   u32 LE    height in pixels
//! +0x0C   ...       raw pixels: width * height * 3 bytes (24 bits/pixel)
//! ```
//!
//! The file size is always `12 + width * height * 3`.
//!
//! **The channel order is `R, G, B`** (with `B, G, R` the colours come out swapped). The pixels
//! are kept here as they are in the file; whoever draws them picks the order.

use std::fmt;
use std::path::Path;

/// Signature at the start of every `.f24` file.
pub const MAGIC: [u8; 4] = *b"F24\0";

/// Header size, in bytes: 4 (signature) + 4 (width) + 4 (height).
pub const HEADER_SIZE: usize = 12;

/// Bytes per pixel (24 bits = 3 bytes).
pub const BYTES_PER_PIXEL: u64 = 3;

/// Error opening or parsing a `.f24`.
#[derive(Debug)]
pub enum F24Error {
    /// The file is shorter than the 12-byte header.
    TooShort { len: usize },
    /// The signature is not `"F24\0"`.
    BadMagic([u8; 4]),
    /// The real file size is not `12 + width * height * 3`.
    SizeMismatch {
        width: u32,
        height: u32,
        expected: u64,
        current: usize,
    },
    /// Input/output failure (e.g. missing file).
    Io(std::io::Error),
}

impl fmt::Display for F24Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            F24Error::TooShort { len } => write!(
                f,
                "file too short: {len} bytes, the header needs {HEADER_SIZE}"
            ),
            F24Error::BadMagic(got) => write!(
                f,
                "invalid signature: expected {:?}, read {:?}",
                MAGIC,
                String::from_utf8_lossy(got)
            ),
            F24Error::SizeMismatch {
                width,
                height,
                expected,
                current,
            } => write!(
                f,
                "inconsistent size: {width}x{height} needs {expected} bytes, the file has {current}"
            ),
            F24Error::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for F24Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            F24Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for F24Error {
    fn from(e: std::io::Error) -> Self {
        F24Error::Io(e)
    }
}

/// A parsed `.f24` image. The pixels are in `pixels`, row by row (row 0 first, left to right), 3
/// bytes each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct F24Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl F24Image {
    /// Parses a `.f24` from bytes already in memory.
    pub fn parse(bytes: &[u8]) -> Result<Self, F24Error> {
        if bytes.len() < HEADER_SIZE {
            return Err(F24Error::TooShort { len: bytes.len() });
        }

        let mut magic = [0u8; 4];
        magic.copy_from_slice(&bytes[0..4]);
        if magic != MAGIC {
            return Err(F24Error::BadMagic(magic));
        }

        let width = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let height = u32::from_le_bytes(bytes[8..12].try_into().unwrap());

        let expected = HEADER_SIZE as u64 + width as u64 * height as u64 * BYTES_PER_PIXEL;
        if bytes.len() as u64 != expected {
            return Err(F24Error::SizeMismatch {
                width,
                height,
                expected,
                current: bytes.len(),
            });
        }

        Ok(Self {
            width,
            height,
            pixels: bytes[HEADER_SIZE..].to_vec(),
        })
    }

    /// Opens and parses a `.f24` from a file on disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, F24Error> {
        let bytes = std::fs::read(path)?;
        Self::parse(&bytes)
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Total number of pixels (`width * height`).
    pub fn pixel_count(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// The raw bytes of the pixels (3 per pixel, row by row).
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The 3 bytes of the pixel at `(x, y)`, or `None` if it is out of bounds. In file order,
    /// `R, G, B` (see the top of the module).
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let off = (y as usize * self.width as usize + x as usize) * BYTES_PER_PIXEL as usize;
        Some([self.pixels[off], self.pixels[off + 1], self.pixels[off + 2]])
    }
}

/// Order of the 3 bytes of each pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelOrder {
    /// Bytes in the order `R, G, B`.
    Rgb,
    /// Bytes in the order `B, G, R`.
    Bgr,
}

impl F24Image {
    /// Converts the pixels to `RGBA8` (4 bytes per pixel, opaque alpha = 255), ready to upload as a
    /// GPU texture.
    pub fn to_rgba8(&self, order: ChannelOrder) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() / 3 * 4);
        for px in self.pixels.chunks_exact(3) {
            let (r, g, b) = match order {
                ChannelOrder::Rgb => (px[0], px[1], px[2]),
                ChannelOrder::Bgr => (px[2], px[1], px[0]),
            };
            out.extend_from_slice(&[r, g, b, 255]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth(width: u32, height: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&MAGIC);
        v.extend_from_slice(&width.to_le_bytes());
        v.extend_from_slice(&height.to_le_bytes());
        v.resize(HEADER_SIZE + (width * height * 3) as usize, 0x7F);
        v
    }

    #[test]
    fn parse_valid_image() {
        let bytes = synth(4, 2);
        let img = F24Image::parse(&bytes).unwrap();
        assert_eq!(img.width(), 4);
        assert_eq!(img.height(), 2);
        assert_eq!(img.pixel_count(), 8);
        assert_eq!(img.pixels().len(), 24);
    }

    #[test]
    fn pixel_accessor_matches_offsets() {
        let mut bytes = synth(2, 1);
        bytes[12] = 1;
        bytes[13] = 2;
        bytes[14] = 3;
        bytes[15] = 4;
        bytes[16] = 5;
        bytes[17] = 6;
        let img = F24Image::parse(&bytes).unwrap();
        assert_eq!(img.pixel(0, 0), Some([1, 2, 3]));
        assert_eq!(img.pixel(1, 0), Some([4, 5, 6]));
        assert_eq!(img.pixel(2, 0), None);
        assert_eq!(img.pixel(0, 1), None);
    }

    #[test]
    fn rejects_bad_magic() {
        let mut bytes = synth(1, 1);
        bytes[0] = b'X';
        assert!(matches!(
            F24Image::parse(&bytes),
            Err(F24Error::BadMagic(_))
        ));
    }

    #[test]
    fn rejects_too_short() {
        assert!(matches!(
            F24Image::parse(&[0u8; 5]),
            Err(F24Error::TooShort { len: 5 })
        ));
    }

    #[test]
    fn rejects_size_mismatch() {
        let mut bytes = synth(4, 2);
        bytes.pop();
        match F24Image::parse(&bytes) {
            Err(F24Error::SizeMismatch {
                width,
                height,
                expected,
                current,
            }) => {
                assert_eq!((width, height), (4, 2));
                assert_eq!(expected, 12 + 4 * 2 * 3);
                assert_eq!(current, bytes.len());
            }
            other => panic!("expected SizeMismatch, got {other:?}"),
        }
    }

    #[test]
    fn to_rgba8_respects_channel_order() {
        let mut bytes = synth(1, 1);
        bytes[12] = 10;
        bytes[13] = 20;
        bytes[14] = 30;
        let img = F24Image::parse(&bytes).unwrap();
        assert_eq!(img.to_rgba8(ChannelOrder::Rgb), vec![10, 20, 30, 255]);
        assert_eq!(img.to_rgba8(ChannelOrder::Bgr), vec![30, 20, 10, 255]);
    }
}
