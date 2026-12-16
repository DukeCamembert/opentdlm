//! The menu text with the game fonts (the 3 `.lmf` of `lemans.pck`).
//!
//! The original does not use system fonts: it draws each character from a pixel glyph. The font
//! number is that of the package: `fontbig` = 0, `fontemail` = 1, `fontlarge` = 2 (tables
//! `0x1024ff60` + n × `0x1800` of `frontend.dll`).

use lm24_data::unknown_dats::LmfFont;
use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::pck::PckFile;

/// The number of `fontbig` (height 16, capitals only).
pub const BIG_FONT: u8 = 0;
/// The number of `fontemail` (height 18).
pub const EMAIL_FONT: u8 = 1;
/// The number of `fontlarge` (height 23), used by the main menu list (style 2).
pub const LARGE_FONT: u8 = 2;
/// The advance of a character without a glyph (the space): `FUN_100126c0`.
pub const ADVANCE_WITHOUT_GLYPH: i32 = 5;
/// The brightness of the items that are not selected (`FUN_1000c9a0`).
pub const GLOW_NOT_SELECTED: u8 = 100;
/// Full brightness.
pub const FULL_GLOW: u8 = 255;

/// The names in the `.pck`, by font number (`FUN_10007700`).
const NAMES: [&str; 3] = ["fontbig.lmf", "fontemail.lmf", "fontlarge.lmf"];

/// A glyph ready to draw (the original's table entry of 6 `u32`).
#[derive(Debug, Clone)]
struct Glyph {
    width: i32,
    /// The grey of each pixel (`R = G = B` in all fonts), row by row.
    gray: Vec<u8>,
    left: Vec<u8>,
    right: Vec<u8>,
}

/// An `.lmf` font with the table of 256 entries (indexed by Latin-1 code).
#[derive(Debug, Clone)]
pub struct MenuFont {
    /// The font number (0, 1 or 2).
    pub number: u8,
    /// The height (the line step).
    pub height: i32,
    table: Vec<Option<Glyph>>,
}

impl MenuFont {
    /// Builds the table from the font read.
    pub fn new(number: u8, font: &LmfFont) -> Self {
        let mut table = vec![None; 256];
        for g in &font.glyphs {
            if let Some(input) = table.get_mut(g.code as usize) {
                *input = Some(Glyph {
                    width: g.width as i32,
                    gray: g.pixels.iter().map(|p| p[0].max(p[1]).max(p[2])).collect(),
                    left: g.left.clone(),
                    right: g.right.clone(),
                });
            }
        }
        MenuFont {
            number,
            height: font.height as i32,
            table,
        }
    }

    /// The code the table uses for a character: Latin-1, and capitals in font 0.
    fn code(&self, c: char) -> u8 {
        let b = u32::from(c).min(255) as u8;
        if self.number == BIG_FONT
            && (b.is_ascii_lowercase() || (b >= 0xE0 && b != 0xF7 && b != 0xFF))
        {
            b - 0x20
        } else {
            b
        }
    }

    fn glyph(&self, code: u8) -> Option<&Glyph> {
        self.table[code as usize].as_ref()
    }

    /// The advance of glyph `c` knowing the next one (`FUN_10010190`).
    fn advance(&self, c: u8, next: u8) -> i32 {
        let Some(g) = self.glyph(c) else {
            return ADVANCE_WITHOUT_GLYPH;
        };
        match self.glyph(next) {
            Some(s) => {
                if self.number == LARGE_FONT && next == b'-' {
                    return g.width + 1;
                }
                let gap = (0..self.height as usize)
                    .map(|y| i32::from(s.left[y]) + i32::from(g.right[y]))
                    .fold(g.width, i32::min);
                g.width - gap + 1
            }
            None => {
                let gap = g
                    .right
                    .iter()
                    .map(|&d| i32::from(d))
                    .fold(g.width, i32::min);
                g.width - gap
            }
        }
    }

    fn codes(&self, text: &str) -> Vec<u8> {
        text.chars().map(|c| self.code(c)).collect()
    }

    /// The width of a line, as the original measures it to centre it (`FUN_10012890`: the last
    /// character counts its width, not its advance).
    pub fn width(&self, text: &str) -> i32 {
        chunks(text)
            .map(|p| match p {
                Chunk::Text(t) => self.simple_width(t),
                Chunk::Glyph(g) => g.width(self.height),
            })
            .sum()
    }

    fn simple_width(&self, text: &str) -> i32 {
        let cs = self.codes(text);
        (0..cs.len())
            .map(|i| self.advance(cs[i], cs.get(i + 1).copied().unwrap_or(0xFF)))
            .sum()
    }

    /// Draws a line in the RGBA buffer (`l` × `a`) from `(x, y)`; the pad glyphs
    /// ([`crate::glyphs`]) are painted in their place.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        buf: &mut [u8],
        l: i32,
        a: i32,
        x: i32,
        y: i32,
        text: &str,
        color: [f32; 3],
        glow: u8,
    ) {
        let mut x = x;
        for p in chunks(text) {
            match p {
                Chunk::Text(t) => {
                    self.draw_simple(buf, l, a, x, y, t, color, glow);
                    x += self.simple_width(t);
                }
                Chunk::Glyph(g) => {
                    crate::glyphs::paint(buf, l, a, x, y, self.height, g, glow);
                    x += g.width(self.height);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_simple(
        &self,
        buf: &mut [u8],
        l: i32,
        a: i32,
        x: i32,
        y: i32,
        text: &str,
        color: [f32; 3],
        glow: u8,
    ) {
        let cs = self.codes(text);
        let mut x = x;
        for (i, &c) in cs.iter().enumerate() {
            let Some(g) = self.glyph(c) else {
                x += ADVANCE_WITHOUT_GLYPH;
                continue;
            };
            for gy in 0..self.height {
                for gx in 0..g.width {
                    let v = g.gray[(gy * g.width + gx) as usize];
                    let (px, py) = (x + gx, y + gy);
                    if v == 0 || px < 0 || py < 0 || px >= l || py >= a {
                        continue;
                    }
                    let o = ((py * l + px) * 4) as usize;
                    // `fontemail` is painted flat (`FUN_10010cc0` style 1 → `FUN_1000f6c0`: every
                    // lit pixel gets the full colour).
                    let v = if self.number == EMAIL_FONT { 255 } else { v };
                    for k in 0..3 {
                        buf[o + k] = (f32::from(v) * color[k]).round().clamp(0.0, 255.0) as u8;
                    }
                    buf[o + 3] = glow;
                }
            }
            if let Some(&s) = cs.get(i + 1) {
                x += self.advance(c, s);
            }
        }
    }
}

/// A piece of a line: letters of the font or a pad glyph.
enum Chunk<'a> {
    Text(&'a str),
    Glyph(crate::glyphs::Glyph),
}

/// Splits the text at the pad glyphs.
fn chunks(text: &str) -> impl Iterator<Item = Chunk<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut chars = rest.char_indices();
        let (_, c) = chars.next()?;
        if let Some(g) = crate::glyphs::Glyph::from_char(c) {
            rest = &rest[c.len_utf8()..];
            return Some(Chunk::Glyph(g));
        }
        let end = rest
            .char_indices()
            .find(|(_, c)| crate::glyphs::Glyph::from_char(*c).is_some())
            .map(|(i, _)| i)
            .unwrap_or(rest.len());
        let (t, r) = rest.split_at(end);
        rest = r;
        Some(Chunk::Text(t))
    })
}

/// A line of a text block: the text, the brightness and, in the volume bars of screen 2, the bar
/// value.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub glow: u8,
    pub bar: Option<f32>,
}

impl Line {
    pub fn full(text: impl Into<String>) -> Self {
        Line {
            text: text.into(),
            glow: FULL_GLOW,
            bar: None,
        }
    }
}

/// The bar item (type 3 of the list, `FUN_1000d010`):
/// the name on the left and the bar on the right.
pub const BAR_NAME_X: i32 = 315;
/// The background (`voldark`, `FUN_1000e6f0`) and the fill (`vollight`, `FUN_1000f250`) at `x =
/// 325`.
pub const BAR_X: i32 = 325;
/// The original screen width: a block with bars is drawn at full width, so that the positions
/// match.
pub const SCREEN_WIDTH: i32 = 640;

/// An RGBA image already converted (a piece of the bar).
#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

/// The two images of the volume bar, from `lemans.pck`: `voldark.f24` (id 22) and `vollight.f24`.
#[derive(Debug, Clone)]
pub struct BarImages {
    pub background: RgbaImage,
    pub full: RgbaImage,
}

/// How many columns of the fill are copied for the value `v` (`FUN_1000f250`).
pub fn full_columns(width: i32, v: f32) -> i32 {
    (f64::from(width) * f64::from(v)) as i32
}

/// Copies `img` (opaque, like `FUN_1000e6f0`) to the buffer at `(x, y)`, only the first `columns`.
fn copy(buf: &mut [u8], l: i32, a: i32, x: i32, y: i32, img: &RgbaImage, columns: i32) {
    for iy in 0..img.height {
        for ix in 0..columns.min(img.width) {
            let (px, py) = (x + ix, y + iy);
            if px < 0 || py < 0 || px >= l || py >= a {
                continue;
            }
            let o = ((py * l + px) * 4) as usize;
            let s = ((iy * img.width + ix) * 4) as usize;
            buf[o..o + 3].copy_from_slice(&img.rgba[s..s + 3]);
            buf[o + 3] = 255;
        }
    }
}

/// A drawn block: the width, the height and the RGBA pixels (transparent background).
#[derive(Debug, Clone)]
pub struct Block {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Draws several lines (one per `height` of the font); `centered` = each line in the centre of the
/// block.
pub fn draw_block(
    font: &MenuFont,
    lines: &[Line],
    color: [f32; 3],
    centered: bool,
    bar: Option<&BarImages>,
) -> Block {
    let widths: Vec<i32> = lines.iter().map(|l| font.width(&l.text)).collect();
    let with_bars = lines.iter().any(|l| l.bar.is_some());
    let l = if with_bars {
        SCREEN_WIDTH.max(widths.iter().copied().max().unwrap_or(0))
    } else {
        widths.iter().copied().max().unwrap_or(0).max(1)
    };
    let a = (font.height * lines.len() as i32).max(1);
    let mut rgba = vec![0u8; (l * a * 4) as usize];
    for (i, line) in lines.iter().enumerate() {
        let y = i as i32 * font.height;
        let x = match line.bar {
            Some(_) => BAR_NAME_X - widths[i],
            None if centered => (l - widths[i]) / 2,
            None => 0,
        };
        font.draw(&mut rgba, l, a, x, y, &line.text, color, line.glow);
        if let (Some(v), Some(b)) = (line.bar, bar) {
            copy(&mut rgba, l, a, BAR_X, y, &b.background, b.background.width);
            copy(
                &mut rgba,
                l,
                a,
                BAR_X,
                y,
                &b.full,
                full_columns(b.full.width, v),
            );
        }
    }
    Block {
        width: l as u32,
        height: a as u32,
        rgba,
    }
}

impl MenuFont {
    /// The fixed advance of `FUN_100107a0` (the times of screen 38): the maximum advance over the
    /// pairs of digits.
    pub fn digit_advance(&self) -> i32 {
        let s = b"01234567890\0";
        (0..s.len() - 1)
            .map(|i| self.advance(self.code(char::from(s[i])), s[i + 1]))
            .max()
            .unwrap_or(0)
    }
}

/// Draws a fixed-advance text (`FUN_100107a0`): each character in its own cell.
pub fn draw_monospaced_block(font: &MenuFont, text: &str, color: [f32; 3]) -> Block {
    let adv = font.digit_advance().max(1);
    let n = text.chars().count() as i32;
    let l = (adv * n).max(1);
    let a = font.height.max(1);
    let mut rgba = vec![0u8; (l * a * 4) as usize];
    for (i, c) in text.chars().enumerate() {
        font.draw(
            &mut rgba,
            l,
            a,
            i as i32 * adv,
            0,
            &c.to_string(),
            color,
            FULL_GLOW,
        );
    }
    Block {
        width: l as u32,
        height: a as u32,
        rgba,
    }
}

/// The 3 fonts of `lemans.pck`, by number (`None` where the package lacks one). A Bevy resource.
#[derive(Debug, Clone, Default, bevy::prelude::Resource)]
pub struct MenuFonts {
    pub fonts: [Option<MenuFont>; 3],
    /// The images of the volume bars (screen 2); `None` if the package lacks them.
    pub bar: Option<BarImages>,
}

/// An `.f24` image of the package in RGBA (channel order `Rgb`).
fn package_image(package: &PckFile, name: &str) -> Option<RgbaImage> {
    let img = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
    Some(RgbaImage {
        width: img.width() as i32,
        height: img.height() as i32,
        rgba: img.to_rgba8(ChannelOrder::Rgb),
    })
}

impl MenuFonts {
    /// Reads the 3 of the package (the missing ones stay `None` and are logged).
    pub fn from_package(package: &PckFile) -> Self {
        let mut f = MenuFonts::default();
        for (n, name) in NAMES.iter().enumerate() {
            let read = package
                .entry(name)
                .ok_or_else(|| "not in the .pck".to_string())
                .and_then(|e| LmfFont::parse(package.data_of(e)).map_err(|e| e.to_string()));
            match read {
                Ok(lmf) => {
                    println!("frontend: font {n} = {name} ({lmf})");
                    f.fonts[n] = Some(MenuFont::new(n as u8, &lmf));
                }
                Err(e) => println!("frontend: font {n} ({name}): {e}"),
            }
        }
        let background = package_image(package, "voldark.f24");
        let full = package_image(package, "vollight.f24");
        match (background, full) {
            (Some(background), Some(full)) => {
                println!(
                    "frontend: volume bar voldark {}x{} + vollight {}x{}",
                    background.width, background.height, full.width, full.height
                );
                f.bar = Some(BarImages { background, full });
            }
            _ => println!(
                "frontend: no voldark/vollight in the .pck — the bars show only the name"
            ),
        }
        f
    }

    /// The font `n` (0..2).
    pub fn font(&self, n: u8) -> Option<&MenuFont> {
        self.fonts.get(n as usize)?.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::unknown_dats::LmfGlyph;

    fn test_font(number: u8) -> MenuFont {
        let full = LmfGlyph {
            code: u32::from(b'A'),
            width: 3,
            height: 2,
            pixels: vec![[200, 200, 200]; 6],
            left: vec![0, 0],
            right: vec![0, 0],
        };
        let only_left = LmfGlyph {
            code: u32::from(b'B'),
            width: 3,
            height: 2,
            pixels: vec![[255; 3], [0; 3], [0; 3], [255; 3], [0; 3], [0; 3]],
            left: vec![0, 0],
            right: vec![2, 2],
        };
        MenuFont::new(
            number,
            &LmfFont {
                height: 2,
                glyphs: vec![full, only_left],
            },
        )
    }

    #[test]
    fn advance_follows_original_kerning() {
        let f = test_font(EMAIL_FONT);
        assert_eq!(f.advance(b'A', b'A'), 4);
        assert_eq!(f.advance(b'B', b'A'), 2);
        assert_eq!(f.advance(b'A', b' '), 3);
        assert_eq!(f.advance(b'B', b' '), 1);
        assert_eq!(f.advance(b' ', b'A'), ADVANCE_WITHOUT_GLYPH);
        assert_eq!(f.width("A A"), 11);
    }

    #[test]
    fn font_0_passes_uppercase_and_2_opens_before_hyphen() {
        let big = test_font(BIG_FONT);
        assert_eq!(big.width("a"), big.width("A"));
        assert_eq!(big.code('é'), 0xC9);
        let other = test_font(EMAIL_FONT);
        assert_eq!(other.code('a'), b'a');
        let mut large = test_font(LARGE_FONT);
        large.table[b'-' as usize] = large.table[b'A' as usize].clone();
        assert_eq!(large.advance(b'A', b'-'), 4, "width + 1 before the '-'");
    }

    #[test]
    fn block_centra_lines_and_puts_glow_in_opacity() {
        let f = test_font(LARGE_FONT);
        let b = draw_block(
            &f,
            &[
                Line::full("AA"),
                Line {
                    text: "A".into(),
                    glow: GLOW_NOT_SELECTED,
                    bar: None,
                },
            ],
            [1.0, 1.0, 1.0],
            true,
            None,
        );
        assert_eq!((b.width, b.height), (7, 4));
        let px = |x: u32, y: u32| &b.rgba[((y * b.width + x) * 4) as usize..][..4];
        assert_eq!(px(0, 0), &[200, 200, 200, 255]);
        assert_eq!(
            px(3, 0)[3],
            0,
            "the space pixel between the two As stays transparent"
        );
        assert_eq!(px(1, 2)[3], 0);
        assert_eq!(px(2, 2), &[200, 200, 200, GLOW_NOT_SELECTED]);
    }

    #[test]
    fn fontemail_paints_flat_color_without_glyph_gray() {
        let f = test_font(EMAIL_FONT);
        let b = draw_block(&f, &[Line::full("A")], [1.0, 1.0, 0.0], false, None);
        assert_eq!(
            &b.rgba[..4],
            &[255, 255, 0, 255],
            "the glyph has grey 200, but the full colour comes out"
        );
    }

    #[test]
    fn bar_fill_crops_width_times_value() {
        assert_eq!(full_columns(100, 0.0), 0);
        assert_eq!(full_columns(100, 1.0), 100);
        assert_eq!(full_columns(100, 0.5), 50);
        assert_eq!(full_columns(100, 0.42), 41);
        assert_eq!(full_columns(100, 0.43), 43);
    }

    #[test]
    fn line_bar_puts_right_name_315_and_bar_in_325() {
        let f = test_font(LARGE_FONT);
        let piece = |color: u8| RgbaImage {
            width: 10,
            height: 2,
            rgba: [color, color, color, 255].repeat(20),
        };
        let bar = BarImages {
            background: piece(10),
            full: piece(250),
        };
        let lines = [
            Line::full("A"),
            Line {
                text: "AA".into(),
                glow: FULL_GLOW,
                bar: Some(0.3),
            },
        ];
        let b = draw_block(&f, &lines, [1.0, 1.0, 1.0], true, Some(&bar));
        assert_eq!(
            (b.width, b.height),
            (640, 4),
            "with bars, the block is the whole screen"
        );
        let px = |x: u32, y: u32| &b.rgba[((y * b.width + x) * 4) as usize..][..4];
        assert_eq!(px(318, 0)[3], 255);
        assert_eq!(px(317, 0)[3], 0);
        assert_eq!(px(307, 2)[3], 0);
        assert_eq!(px(308, 2), &[200, 200, 200, 255]);
        assert_eq!(px(314, 2)[3], 255);
        assert_eq!(px(324, 2)[3], 0);
        assert_eq!(px(325, 2), &[250, 250, 250, 255]);
        assert_eq!(px(327, 3), &[250, 250, 250, 255]);
        assert_eq!(px(328, 2), &[10, 10, 10, 255]);
        assert_eq!(px(334, 2), &[10, 10, 10, 255]);
        assert_eq!(px(335, 2)[3], 0);
        let only_name = draw_block(&f, &lines, [1.0, 1.0, 1.0], true, None);
        assert_eq!(only_name.rgba[((2 * 640 + 325) * 4 + 3) as usize], 0);
        assert_eq!(only_name.rgba[((2 * 640 + 308) * 4 + 3) as usize], 255);
    }
}
