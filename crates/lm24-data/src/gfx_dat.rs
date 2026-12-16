//! Parser of the renderer's image containers `.dat` (`Data\Gfx\scars.dat`, `Data\Gfx\sky2.dat`,
//! `Data\Gfx\sky4.dat`).
//!
//! These `.dat` have no header or names: they are a list of complete `.tga` images (Truevision TGA
//! 2.0) one after the other, each with its 18-byte header, its pixels and the 26-byte footer that
//! ends in `"TRUEVISION-XFILE"`. `LoadSky` and `LoadSmallCarTexture` of `d3ddll.dll` read them.

use std::fmt;
use std::ops::Range;
use std::path::Path;

use crate::f24::ChannelOrder;

/// TGA header, in bytes.
pub const HEADER_SIZE: usize = 18;

/// TGA 2.0 footer, in bytes.
pub const FOOTER_SIZE: usize = 26;

/// Signature inside the footer, from byte 8.
pub const FOOTER_SIG: &[u8; 16] = b"TRUEVISION-XFILE";

/// `imageType` of the images of these `.dat`: uncompressed true-color.
pub const IMAGE_TYPE_TRUE_COLOR: u8 = 2;

/// Error parsing a `.dat`.
#[derive(Debug)]
pub enum GfxDatError {
    /// The file (or what is left of it) is shorter than an image.
    TooShort { len: usize },
    /// The record has a colour map (`colorMapType != 0`), which does not happen here.
    ColorMap { offset: usize },
    /// `imageType` other than 2 (uncompressed true-color).
    UnsupportedType { offset: usize, image_type: u8 },
    /// Pixel depth other than 24 or 32 bits.
    UnsupportedDepth { offset: usize, bits: u16 },
    /// Width or height of zero.
    EmptyImage {
        offset: usize,
        width: u16,
        height: u16,
    },
    /// Input/output failure (e.g. missing file).
    Io(std::io::Error),
}

impl fmt::Display for GfxDatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GfxDatError::TooShort { len } => write!(
                f,
                "file (or remainder) too short: {len} bytes, at least {HEADER_SIZE} for the header"
            ),
            GfxDatError::ColorMap { offset } => {
                write!(f, "record at 0x{offset:X} has a colour map")
            }
            GfxDatError::UnsupportedType { offset, image_type } => write!(
                f,
                "record at 0x{offset:X}: imageType {image_type} (only 2 = uncompressed true-color)"
            ),
            GfxDatError::UnsupportedDepth { offset, bits } => write!(
                f,
                "record at 0x{offset:X}: {bits} bits per pixel (only 24 or 32)"
            ),
            GfxDatError::EmptyImage { offset, width, height } => {
                write!(f, "record at 0x{offset:X}: invalid size {width}×{height}")
            }
            GfxDatError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for GfxDatError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GfxDatError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for GfxDatError {
    fn from(e: std::io::Error) -> Self {
        GfxDatError::Io(e)
    }
}

/// An image inside a `.dat` (a `.tga`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxImage {
    /// Position in the list (0 = first image of the file).
    pub index: usize,
    /// Where the header starts, in bytes from the start of the file.
    pub offset: usize,
    pub width: u16,
    pub height: u16,
    /// Bits per pixel: 24 or 32.
    pub bits: u16,
    /// `imageType` of the TGA (2 = uncompressed true-color).
    pub image_type: u8,
    /// `descriptor` byte of the TGA (origin and alpha bits).
    pub descriptor: u8,
    /// Where the pixels are, in bytes from the start of the file.
    pub pixels: Range<usize>,
    /// Total size of the record: header + pixels + footer.
    pub total_size: usize,
}

impl GfxImage {
    /// Bytes per pixel (3 or 4).
    pub fn bytes_per_pixel(&self) -> usize {
        (self.bits / 8) as usize
    }

    /// Number of pixels (`width × height`).
    pub fn pixel_count(&self) -> usize {
        self.width as usize * self.height as usize
    }

    /// Is the first row of the file the top one? (bit `0x20` of `descriptor`)
    pub fn top_origin(&self) -> bool {
        self.descriptor & 0x20 != 0
    }

    /// Is the first column of the file the right one? (bit `0x10` of `descriptor`)
    pub fn right_origin(&self) -> bool {
        self.descriptor & 0x10 != 0
    }

    /// Does the image have an alpha channel? (only the 32-bit ones)
    pub fn has_alpha(&self) -> bool {
        self.bits == 32
    }

    /// Converts the image to RGBA8 (4 bytes per pixel), with the origin at the top left (like
    /// [`crate::tga`]), using the given channel order.
    pub fn to_rgba8(&self, file: &[u8], order: ChannelOrder) -> Vec<u8> {
        let bpp = self.bytes_per_pixel();
        let w = self.width as usize;
        let h = self.height as usize;
        let px = &file[self.pixels.clone()];
        let top = self.top_origin();
        let right = self.right_origin();
        let mut out = vec![0u8; w * h * 4];
        for row in 0..h {
            let src_row = if top { row } else { h - 1 - row };
            for col in 0..w {
                let src_col = if right { w - 1 - col } else { col };
                let s = (src_row * w + src_col) * bpp;
                let d = (row * w + col) * 4;
                let (r, g, b) = match order {
                    ChannelOrder::Rgb => (px[s], px[s + 1], px[s + 2]),
                    ChannelOrder::Bgr => (px[s + 2], px[s + 1], px[s]),
                };
                out[d] = r;
                out[d + 1] = g;
                out[d + 2] = b;
                out[d + 3] = if bpp == 4 { px[s + 3] } else { 255 };
            }
        }
        out
    }
}

impl GfxImage {
    /// The pixels as `LoadSky` puts them in the texture (`d3ddll.dll` `0x10005f30`): in file order,
    /// without flipping the rows.
    pub fn rgba8_how_load_sky(&self, file: &[u8]) -> Vec<u8> {
        let bpp = self.bytes_per_pixel();
        let px = &file[self.pixels.clone()];
        let mut out = Vec::with_capacity(self.pixel_count() * 4);
        for p in px.chunks_exact(bpp).take(self.pixel_count()) {
            out.extend_from_slice(&[p[2] & 0xf8, p[1] & 0xfc, p[0] & 0xf8, 255]);
        }
        out
    }
}

/// A parsed `.dat` file: the list of images inside it.
#[derive(Debug, Clone)]
pub struct GfxDat {
    data: Vec<u8>,
    images: Vec<GfxImage>,
    /// Bytes at the end that belong to no image. `0` means the walk closed exactly.
    pub leftover: usize,
}

impl GfxDat {
    /// Parses a `.dat` from bytes already in memory. Walks from image to image while the next
    /// record is well formed.
    pub fn parse(data: Vec<u8>) -> Result<Self, GfxDatError> {
        let mut images = Vec::new();
        let mut pos = 0usize;
        let mut leftover = 0usize;
        loop {
            if pos >= data.len() {
                break;
            }
            match read_image(&data, pos, images.len()) {
                Ok(img) => {
                    pos = img.offset + img.total_size;
                    images.push(img);
                }
                Err(e) => {
                    if pos == 0 {
                        return Err(e);
                    }
                    leftover = data.len() - pos;
                    break;
                }
            }
        }
        Ok(Self {
            data,
            images,
            leftover,
        })
    }

    /// Opens and parses a `.dat` from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, GfxDatError> {
        Ok(Self::parse(std::fs::read(path)?)?)
    }

    /// The images, in file order.
    pub fn images(&self) -> &[GfxImage] {
        &self.images
    }

    /// How many images.
    pub fn len(&self) -> usize {
        self.images.len()
    }

    /// It has no images.
    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    /// Did the walk close (no byte left at the end)?
    pub fn closes(&self) -> bool {
        self.leftover == 0
    }

    /// The bytes of the whole file (for [`GfxImage::to_rgba8`]).
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// An image by its index.
    pub fn image(&self, index: usize) -> Option<&GfxImage> {
        self.images.get(index)
    }

    /// The channel order the game uses when converting to 16 bits: `Bgr`
    /// (`LoadSky`/`LoadSmallCarTexture` of `d3ddll.dll`).
    pub fn game_channel_order() -> ChannelOrder {
        ChannelOrder::Bgr
    }

    /// The sequence of sizes `(width, height)` compressed into runs: `[((128, 64), 4), ((128, 128),
    /// 1), ...]`.
    pub fn size_runs(&self) -> Vec<((u16, u16), usize)> {
        let mut runs: Vec<((u16, u16), usize)> = Vec::new();
        for img in &self.images {
            let key = (img.width, img.height);
            match runs.last_mut() {
                Some((k, n)) if *k == key => *n += 1,
                _ => runs.push((key, 1)),
            }
        }
        runs
    }

    /// How many images of each size `(width, height)`, from the most to the least frequent.
    pub fn size_histogram(&self) -> Vec<((u16, u16), usize)> {
        let mut hist: Vec<((u16, u16), usize)> = Vec::new();
        for img in &self.images {
            let key = (img.width, img.height);
            match hist.iter_mut().find(|(k, _)| *k == key) {
                Some((_, n)) => *n += 1,
                None => hist.push((key, 1)),
            }
        }
        hist.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        hist
    }

    /// The mean of each of the first 3 bytes of all the pixels of image `index`, in file order.
    pub fn mean_bytes(&self, index: usize) -> Option<[f64; 3]> {
        let img = self.images.get(index)?;
        let px = &self.data[img.pixels.clone()];
        let bpp = img.bytes_per_pixel();
        let n = img.pixel_count();
        if n == 0 {
            return None;
        }
        let mut sum = [0f64; 3];
        for p in px.chunks_exact(bpp) {
            sum[0] += p[0] as f64;
            sum[1] += p[1] as f64;
            sum[2] += p[2] as f64;
        }
        Some([sum[0] / n as f64, sum[1] / n as f64, sum[2] / n as f64])
    }
}

/// Reads the image that starts at `offset`, or says why there is no image there.
fn read_image(data: &[u8], offset: usize, index: usize) -> Result<GfxImage, GfxDatError> {
    let remaining = data.len() - offset;
    if remaining < HEADER_SIZE {
        return Err(GfxDatError::TooShort { len: remaining });
    }
    let h = &data[offset..offset + HEADER_SIZE];
    let id_length = h[0] as usize;
    if h[1] != 0 {
        return Err(GfxDatError::ColorMap { offset });
    }
    let image_type = h[2];
    if image_type != IMAGE_TYPE_TRUE_COLOR {
        return Err(GfxDatError::UnsupportedType { offset, image_type });
    }
    let width = u16::from_le_bytes([h[12], h[13]]);
    let height = u16::from_le_bytes([h[14], h[15]]);
    let bits = h[16] as u16;
    let descriptor = h[17];
    let bpp = match bits {
        24 => 3usize,
        32 => 4,
        _ => return Err(GfxDatError::UnsupportedDepth { offset, bits }),
    };
    if width == 0 || height == 0 {
        return Err(GfxDatError::EmptyImage {
            offset,
            width,
            height,
        });
    }
    let pixels_len = width as usize * height as usize * bpp;
    let pixels_start = offset + HEADER_SIZE + id_length;
    let footer_start = pixels_start + pixels_len;
    if footer_start + FOOTER_SIZE > data.len() {
        return Err(GfxDatError::TooShort { len: remaining });
    }
    // The TGA 2.0 footer: 8 bytes (offsets of the extension and developer areas, zero here) +
    // signature + '.' + 0x00.
    let foot = &data[footer_start..footer_start + FOOTER_SIZE];
    if &foot[8..24] != FOOTER_SIG || foot[24] != b'.' || foot[25] != 0 {
        return Err(GfxDatError::TooShort { len: remaining });
    }
    Ok(GfxImage {
        index,
        offset,
        width,
        height,
        bits,
        image_type,
        descriptor,
        pixels: pixels_start..footer_start,
        total_size: HEADER_SIZE + id_length + pixels_len + FOOTER_SIZE,
    })
}

/// `DAT_10016040` of `d3ddll.dll` (83 dwords): the `scars.dat` record of the icon of each car
/// model.
pub const CAR_ICON_RECORD: [i32; 83] = [
    -1, 0, 1, 2, 3, 4, -1, -1, 5, 6, 7, 8, 9, 10, -1, -1, // 0..15
    11, 12, 13, 14, 15, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 16, // 16..31
    17, -1, 18, 19, 20, 21, 22, 23, 24, 25, 26, -1, -1, 27, -1, 28, // 32..47
    29, 30, 31, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 32, 33, 34, // 48..63
    35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, -1, -1, -1, -1, -1, // 64..79
    46, 47, -1, // 80..82
];

/// The `scars.dat` record of the icon of model `nn`, or `None` (no icon or outside the table).
pub fn icon_record(nn: usize) -> Option<usize> {
    CAR_ICON_RECORD
        .get(nn)
        .and_then(|&r| usize::try_from(r).ok())
}

/// The 16-bit word `LoadSmallCarTexture` (`0x10005e2a..0x10005e5e`) makes of a `B, G, R` pixel of
/// `scars.dat`.
pub fn icon_word(b: u8, g: u8, r: u8) -> u16 {
    let green = (i16::from(g as i8) as u16) & 0x1ffc;
    let high = ((u16::from(r) & 0xf8) << 5).wrapping_add(green);
    let blue = i16::from((b as i8) >> 3) as u16;
    blue.wrapping_add(high.wrapping_mul(8))
}

impl GfxImage {
    /// The pixels as `LoadSmallCarTexture` puts them in the icon bank (`d3ddll.dll` `0x10005d50`),
    /// in file order.
    pub fn rgba8_how_icon(&self, file: &[u8]) -> Vec<u8> {
        let bpp = self.bytes_per_pixel();
        let px = &file[self.pixels.clone()];
        let mut out = Vec::with_capacity(self.pixel_count() * 4);
        for p in px.chunks_exact(bpp).take(self.pixel_count()) {
            let w = icon_word(p[0], p[1], p[2]);
            out.extend_from_slice(&[
                ((w >> 11) as u8) << 3,
                (((w >> 5) & 0x3f) as u8) << 2,
                ((w & 0x1f) as u8) << 3,
                if w == 0 { 0 } else { 255 },
            ]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_word_and_0x80_565_below_and_spoils_if_above() {
        assert_eq!(icon_word(0x7f, 0x7f, 0xff), 0xf800 | (0x7c << 3) | 0x0f);
        assert_eq!(icon_word(0, 0x80, 0), 0xfc00);
        assert_eq!(icon_word(0x80, 0, 0x08), (0x08u16 << 8).wrapping_sub(16));
    }

    #[test]
    fn icon_black_background_is_transparent() {
        let px = [0, 0, 0, 7, 3, 7, 8, 0, 0, 0, 4, 0, 0, 0, 8, 0xff, 0xff, 0xff];
        let d = GfxDat::parse(synth_tga(6, 1, 24, &px)).unwrap();
        let im = d.image(0).unwrap();
        let alphas: Vec<u8> = im.rgba8_how_icon(d.data()).chunks(4).map(|c| c[3]).collect();
        assert_eq!(alphas, [0, 0, 255, 255, 255, 255]);
    }

    #[test]
    fn icon_table_has_48_records_one_time() {
        let mut r: Vec<i32> = CAR_ICON_RECORD.iter().copied().filter(|&v| v >= 0).collect();
        r.sort_unstable();
        assert_eq!(r, (0..48).collect::<Vec<_>>());
        assert_eq!(icon_record(2), Some(1)); // o LMCAR02
        assert_eq!(icon_record(0), None);
        assert_eq!(icon_record(83), None);
    }

    fn synth_tga(width: u16, height: u16, bits: u16, pixels: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.push(0);
        v.push(0);
        v.push(IMAGE_TYPE_TRUE_COLOR);
        v.extend_from_slice(&[0u8; 5]);
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(&width.to_le_bytes());
        v.extend_from_slice(&height.to_le_bytes());
        v.push(bits as u8);
        v.push(0x00);
        v.extend_from_slice(pixels);
        v.extend_from_slice(&[0u8; 8]);
        v.extend_from_slice(FOOTER_SIG);
        v.push(b'.');
        v.push(0);
        assert_eq!(
            v.len(),
            HEADER_SIZE + pixels.len() + FOOTER_SIZE,
            "the made-up .tga must have the size of the format"
        );
        v
    }

    fn two_by_two() -> Vec<u8> {
        synth_tga(
            2,
            2,
            24,
            &[
                10, 20, 30,
                40, 50, 60,
                70, 80, 90,
                100, 110, 120,
            ],
        )
    }

    #[test]
    fn parses_one_image_and_closes() {
        let dat = GfxDat::parse(two_by_two()).unwrap();
        assert_eq!(dat.len(), 1);
        assert!(dat.closes());
        assert_eq!(dat.leftover, 0);
        let img = dat.image(0).unwrap();
        assert_eq!((img.width, img.height), (2, 2));
        assert_eq!(img.bits, 24);
        assert_eq!(img.bytes_per_pixel(), 3);
        assert_eq!(img.total_size, HEADER_SIZE + 12 + FOOTER_SIZE);
        assert!(!img.top_origin());
        assert!(!img.has_alpha());
    }

    #[test]
    fn bgr_is_the_game_order() {
        let dat = GfxDat::parse(two_by_two()).unwrap();
        let img = dat.image(0).unwrap();
        let rgba = img.to_rgba8(dat.data(), ChannelOrder::Bgr);
        assert_eq!(&rgba[0..4], &[90, 80, 70, 255]);
        assert_eq!(&rgba[4..8], &[120, 110, 100, 255]);
        assert_eq!(&rgba[8..12], &[30, 20, 10, 255]);
        assert_eq!(&rgba[12..16], &[60, 50, 40, 255]);
        assert_eq!(
            img.to_rgba8(dat.data(), ChannelOrder::Rgb)[0..4],
            [70, 80, 90, 255]
        );
    }

    #[test]
    fn alpha_of_32_bit_is_kept() {
        let tga = synth_tga(1, 1, 32, &[1, 2, 3, 4]);
        let dat = GfxDat::parse(tga).unwrap();
        let img = dat.image(0).unwrap();
        assert!(img.has_alpha());
        assert_eq!(
            img.to_rgba8(dat.data(), ChannelOrder::Bgr),
            vec![3, 2, 1, 4]
        );
    }

    #[test]
    fn walks_several_images_and_reports_leftover() {
        let mut v = two_by_two();
        let one = synth_tga(1, 2, 24, &[9, 8, 7, 6, 5, 4]);
        v.extend_from_slice(&one);
        v.extend_from_slice(&[0xAA; 5]);
        let dat = GfxDat::parse(v).unwrap();
        assert_eq!(dat.len(), 2);
        assert_eq!(dat.leftover, 5);
        assert!(!dat.closes());
        assert_eq!(
            (dat.image(1).unwrap().width, dat.image(1).unwrap().height),
            (1, 2)
        );
        assert_eq!(dat.size_runs(), vec![((2, 2), 1), ((1, 2), 1)]);
        assert_eq!(dat.size_histogram().len(), 2);
    }

    #[test]
    fn a_plain_text_file_is_rejected() {
        assert!(matches!(
            GfxDat::parse(b"this is not a dat".to_vec()).unwrap_err(),
            GfxDatError::TooShort { .. }
        ));
        let junk = vec![b'x'; 64];
        assert!(matches!(
            GfxDat::parse(junk.clone()).unwrap_err(),
            GfxDatError::ColorMap { .. }
        ));
        let mut header = junk.clone();
        header[1] = 0;
        header[2] = 9;
        assert!(matches!(
            GfxDat::parse(header).unwrap_err(),
            GfxDatError::UnsupportedType { image_type: 9, .. }
        ));
    }

    #[test]
    fn a_truncated_record_is_leftover_not_an_error() {
        let tga = two_by_two();
        let mut v = tga.clone();
        v.extend_from_slice(&tga[..HEADER_SIZE]);
        let dat = GfxDat::parse(v).unwrap();
        assert_eq!(dat.len(), 1);
        assert_eq!(dat.leftover, HEADER_SIZE);
    }

    #[test]
    fn mean_bytes_are_the_raw_channel_means() {
        let dat = GfxDat::parse(two_by_two()).unwrap();
        let m = dat.mean_bytes(0).unwrap();
        // 1.º byte: 10, 40, 70, 100 -> 55
        assert!((m[0] - 55.0).abs() < 1e-9);
        assert!((m[1] - 65.0).abs() < 1e-9);
        assert!((m[2] - 75.0).abs() < 1e-9);
        assert!(dat.mean_bytes(9).is_none());
    }
}
