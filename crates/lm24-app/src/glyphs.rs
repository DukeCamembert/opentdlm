//! The pad glyphs (improvement over the original): the button symbols drawn inside the menu text,
//! with the game font around them.
//!
//! A glyph goes into a string as a character of the Unicode private use area (`U+E000…`, see
//! [`Glyph::char`]); [`crate::lmf_text`] draws it in place of a letter. The shapes are drawn here
//! pixel by pixel (no external images).

use lm24_engine::input::{
    Binding, Sense, AXIS_RX, AXIS_RY, AXIS_RZ, AXIS_X, AXIS_Y, AXIS_Z, LOW_POV, POV_TOP,
    RIGHT_POV, LEFT_POV,
};
use lm24_engine::frontend::{
    FOOTER_CHOOSE, FOOTER_ESC_RETURN, FOOTER_LR_INCREASE, FOOTER_LR_CHOOSE, MODE_FOOTER,
    FOOTER_MOVE, FOOTER_CHANGE_KEY, FOOTER_RETURN, ControllerFamily,
};

/// The first character of the private use area used by the glyphs.
const BASE: u32 = 0xE000;

/// The glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// ×
    Cross,
    /// ○
    Circle,
    /// □
    Square,
    /// △
    Triangle,
    /// The d-pad with the arms lit: up, down, left, right.
    Directional([bool; 4]),
    /// A stick (`false` = the left one) pushed in a direction (0 up, 1 down, 2 left, 3 right).
    Stick(bool, u8),
    /// A pill with letters (L1, R2, *Options*…), by its index in [`LABELS`].
    Label(u8),
    /// An Xbox letter button, by its index in [`LETTERS`].
    Letter(u8),
    /// The Xbox *View* button (two overlapping windows).
    View,
    /// The Xbox *Menu* button (three lines).
    Menu,
}

/// The Xbox letter buttons: the letter and the colour.
const LETTERS: [(char, [u8; 3]); 4] = [
    ('A', [0x6c, 0xd0, 0x48]),
    ('B', [0xff, 0x5a, 0x50]),
    ('X', [0x50, 0xa8, 0xff]),
    ('Y', [0xff, 0xd0, 0x30]),
];

/// The letters of the pills: those of the DS4 and, from [`XBOX_LABELS`] on, those of the Xbox.
pub const LABELS: [&str; 16] = [
    "L1", "R1", "L2", "R2", "L3", "R3", "SH", "OPT", "PS", "LB", "RB", "LT", "RT", "LS", "RS", "XB",
];
const XBOX_LABELS: u8 = 9;

impl Glyph {
    /// The character that stands for the glyph in a string.
    pub fn char(self) -> char {
        let n = match self {
            Glyph::Cross => 0,
            Glyph::Circle => 1,
            Glyph::Square => 2,
            Glyph::Triangle => 3,
            Glyph::Letter(i) => 4 + u32::from(i.min(3)),
            Glyph::View => 8,
            Glyph::Menu => 9,
            Glyph::Directional(b) => {
                0x10 + b.iter().enumerate().map(|(i, &v)| (v as u32) << i).sum::<u32>()
            }
            Glyph::Stick(right, d) => 0x20 + (right as u32) * 4 + u32::from(d.min(3)),
            Glyph::Label(i) => 0x30 + u32::from(i),
        };
        char::from_u32(BASE + n).unwrap_or(' ')
    }

    /// The glyph of a character (`None` = a normal letter).
    pub fn from_char(c: char) -> Option<Glyph> {
        let n = u32::from(c).checked_sub(BASE)?;
        Some(match n {
            0 => Glyph::Cross,
            1 => Glyph::Circle,
            2 => Glyph::Square,
            3 => Glyph::Triangle,
            4..=7 => Glyph::Letter((n - 4) as u8),
            8 => Glyph::View,
            9 => Glyph::Menu,
            0x10..=0x1f => {
                let b = n - 0x10;
                Glyph::Directional([b & 1 != 0, b & 2 != 0, b & 4 != 0, b & 8 != 0])
            }
            0x20..=0x27 => Glyph::Stick(n >= 0x24, ((n - 0x20) % 4) as u8),
            0x30..=0x3f => Glyph::Label((n - 0x30) as u8),
            _ => return None,
        })
    }

    /// The width of the glyph for a line of height `a` (with 1 pixel of margin on each side).
    pub fn width(self, a: i32) -> i32 {
        let body = match self {
            Glyph::Label(i) => {
                let letters = LABELS[i as usize].len() as i32;
                (letters * 4 + 3).max(a * 4 / 5) * letter_scale(a)
            }
            _ => a,
        };
        body + 2
    }
}

/// The size of each pixel of the 3×5 letters (1 in low lines, 2 from 18 px on).
fn letter_scale(a: i32) -> i32 {
    if a >= 18 {
        2
    } else {
        1
    }
}

/// The classic colours of the four symbols (RGB).
const BLUE: [u8; 3] = [0x7c, 0xb2, 0xe8];
const RED: [u8; 3] = [0xff, 0x66, 0x66];
const PINK: [u8; 3] = [0xff, 0x69, 0xf8];
const GREEN: [u8; 3] = [0x40, 0xe2, 0xa0];
const BACKGROUND: [u8; 3] = [0x26, 0x26, 0x2a];
const GRAY: [u8; 3] = [0x9a, 0x9a, 0xa0];
const LIT: [u8; 3] = [0xff, 0xff, 0xff];

/// Paints the glyph `g` in the RGBA buffer `l`×`a_buf` with its corner at `(x, y)` and the line
/// height `a`.
pub fn paint(buf: &mut [u8], l: i32, a_buf: i32, x: i32, y: i32, a: i32, g: Glyph, alpha: u8) {
    let mut canvas = Canvas { buf, l, a: a_buf, alpha };
    let side = a as f32;
    let (x0, y0) = (x as f32 + 1.0, y as f32);
    let c = (x0 + side / 2.0, y0 + side / 2.0);
    let r = side * 0.46;
    match g {
        Glyph::Cross | Glyph::Circle | Glyph::Square | Glyph::Triangle => {
            canvas.shape(x0, y0, side, side, BACKGROUND, |px, py| disc(px, py, c, r));
            let e = side * 0.075;
            match g {
                Glyph::Cross => {
                    let s = r * 0.5;
                    canvas.shape(x0, y0, side, side, BLUE, |px, py| {
                        segment(px, py, (c.0 - s, c.1 - s), (c.0 + s, c.1 + s), e)
                            || segment(px, py, (c.0 - s, c.1 + s), (c.0 + s, c.1 - s), e)
                    });
                }
                Glyph::Circle => {
                    let rr = r * 0.55;
                    canvas.shape(x0, y0, side, side, RED, |px, py| {
                        let d = ((px - c.0).powi(2) + (py - c.1).powi(2)).sqrt();
                        (d - rr).abs() <= e
                    });
                }
                Glyph::Square => {
                    let s = r * 0.48;
                    canvas.shape(x0, y0, side, side, PINK, |px, py| {
                        let (dx, dy) = ((px - c.0).abs(), (py - c.1).abs());
                        dx.max(dy) <= s + e && dx.max(dy) >= s - e
                    });
                }
                _ => {
                    let s = r * 0.6;
                    let v = [
                        (c.0, c.1 - s),
                        (c.0 + s * 0.866, c.1 + s * 0.5),
                        (c.0 - s * 0.866, c.1 + s * 0.5),
                    ];
                    canvas.shape(x0, y0, side, side, GREEN, |px, py| {
                        segment(px, py, v[0], v[1], e)
                            || segment(px, py, v[1], v[2], e)
                            || segment(px, py, v[2], v[0], e)
                    });
                }
            }
        }
        Glyph::Letter(i) => {
            let (letter, color) = LETTERS[usize::from(i)];
            canvas.shape(x0, y0, side, side, BACKGROUND, |px, py| disc(px, py, c, r));
            let (m, e) = (r * 0.56, side * 0.075);
            let streaks = letter_streaks(letter);
            canvas.shape(x0, y0, side, side, color, |px, py| {
                streaks.iter().any(|&[ax, ay, bx, by]| {
                    segment(px, py, (c.0 + ax * m, c.1 + ay * m), (c.0 + bx * m, c.1 + by * m), e)
                })
            });
        }
        Glyph::View => {
            canvas.shape(x0, y0, side, side, BACKGROUND, |px, py| disc(px, py, c, r));
            let (s, e, d) = (r * 0.32, side * 0.045, r * 0.17);
            // The front window (bottom right) covers the back one.
            let window = |px: f32, py: f32, o: f32| (px - c.0 - o).abs().max((py - c.1 - o).abs());
            canvas.shape(x0, y0, side, side, LIT, |px, py| {
                let front = window(px, py, d);
                (front - s).abs() <= e || (front > s && (window(px, py, -d) - s).abs() <= e)
            });
        }
        Glyph::Menu => {
            canvas.shape(x0, y0, side, side, BACKGROUND, |px, py| disc(px, py, c, r));
            let (m, e) = (r * 0.48, side * 0.045);
            canvas.shape(x0, y0, side, side, LIT, |px, py| {
                [-0.36, 0.0, 0.36].iter().any(|k| {
                    let y = c.1 + k * r;
                    segment(px, py, (c.0 - m, y), (c.0 + m, y), e)
                })
            });
        }
        Glyph::Directional(lit) => {
            let b = side * 0.17;
            let comp = side * 0.47;
            let arm = |px: f32, py: f32, i: usize| -> bool {
                let (dx, dy) = (px - c.0, py - c.1);
                match i {
                    0 => dx.abs() <= b && dy <= -b && dy >= -comp,
                    1 => dx.abs() <= b && dy >= b && dy <= comp,
                    2 => dy.abs() <= b && dx <= -b && dx >= -comp,
                    _ => dy.abs() <= b && dx >= b && dx <= comp,
                }
            };
            canvas.shape(x0, y0, side, side, GRAY, |px, py| {
                let (dx, dy) = (px - c.0, py - c.1);
                (dx.abs() <= b && dy.abs() <= comp) || (dy.abs() <= b && dx.abs() <= comp)
            });
            for (i, &is_lit) in lit.iter().enumerate() {
                if is_lit {
                    canvas.shape(x0, y0, side, side, LIT, |px, py| arm(px, py, i));
                }
            }
        }
        Glyph::Stick(_, d) => {
            let e = side * 0.07;
            canvas.shape(x0, y0, side, side, GRAY, |px, py| {
                let dd = ((px - c.0).powi(2) + (py - c.1).powi(2)).sqrt();
                (dd - r * 0.82).abs() <= e
            });
            let deviation = r * 0.4;
            let p = match d {
                0 => (c.0, c.1 - deviation),
                1 => (c.0, c.1 + deviation),
                2 => (c.0 - deviation, c.1),
                _ => (c.0 + deviation, c.1),
            };
            canvas.shape(x0, y0, side, side, LIT, |px, py| disc(px, py, p, r * 0.34));
        }
        Glyph::Label(i) => {
            let width = (g.width(a) - 2) as f32;
            let radius = side * 0.3;
            let (cx0, cx1) = (x0 + radius, x0 + width - radius);
            canvas.shape(x0, y0, width, side, GRAY, |px, py| {
                let qx = px.clamp(cx0, cx1);
                disc(px, py, (qx, c.1), radius.min(side * 0.46))
                    || (px >= cx0 && px <= cx1 && (py - c.1).abs() <= side * 0.4)
            });
            let text = LABELS[i as usize];
            let k = letter_scale(a);
            let w = (text.len() as i32 * 4 - 1) * k;
            let tx = x + 1 + ((width as i32 - w) / 2);
            let ty = y + (a - 5 * k) / 2;
            for (n, ch) in text.chars().enumerate() {
                canvas.letter(tx + n as i32 * 4 * k, ty, k, ch, BACKGROUND);
            }
        }
    }
}

/// The buffer to paint on.
struct Canvas<'a> {
    buf: &'a mut [u8],
    l: i32,
    a: i32,
    alpha: u8,
}

impl Canvas<'_> {
    /// Paints with `color` the pixels of the box `(x0, y0, w, h)` covered by the shape, with 4×4
    /// samples per pixel.
    fn shape(&mut self, x0: f32, y0: f32, w: f32, h: f32, color: [u8; 3], inside: impl Fn(f32, f32) -> bool) {
        let (xi, yi) = (x0.floor() as i32, y0.floor() as i32);
        for py in yi..(y0 + h).ceil() as i32 {
            for px in xi..(x0 + w).ceil() as i32 {
                let mut n = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let fx = px as f32 + (sx as f32 + 0.5) / 4.0;
                        let fy = py as f32 + (sy as f32 + 0.5) / 4.0;
                        n += inside(fx, fy) as u32;
                    }
                }
                if n > 0 {
                    self.mix(px, py, color, n as f32 / 16.0);
                }
            }
        }
    }

    /// A letter of the 3×5 font at `(x, y)`, with `k`×`k` pixels.
    fn letter(&mut self, x: i32, y: i32, k: i32, ch: char, color: [u8; 3]) {
        let Some(lines) = letter_3x5(ch) else { return };
        for (ly, bits) in lines.iter().enumerate() {
            for lx in 0..3 {
                if bits & (0b100 >> lx) != 0 {
                    for dy in 0..k {
                        for dx in 0..k {
                            self.mix(x + lx * k + dx, y + ly as i32 * k + dy, color, 1.0);
                        }
                    }
                }
            }
        }
    }

    /// Blends `color` with coverage `t` over what is there.
    fn mix(&mut self, px: i32, py: i32, color: [u8; 3], t: f32) {
        if px < 0 || py < 0 || px >= self.l || py >= self.a {
            return;
        }
        let o = ((py * self.l + px) * 4) as usize;
        let earlier = f32::from(self.buf[o + 3]) / 255.0;
        let new = t * f32::from(self.alpha) / 255.0;
        let end = new + earlier * (1.0 - new);
        if end <= 0.0 {
            return;
        }
        for k in 0..3 {
            let before = f32::from(self.buf[o + k]);
            let v = (f32::from(color[k]) * new + before * earlier * (1.0 - new)) / end;
            self.buf[o + k] = v.round().clamp(0.0, 255.0) as u8;
        }
        self.buf[o + 3] = (end * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

fn disc(px: f32, py: f32, c: (f32, f32), r: f32) -> bool {
    (px - c.0).powi(2) + (py - c.1).powi(2) <= r * r
}

/// Is the point less than `e` away from the segment `a`–`b`?
fn segment(px: f32, py: f32, a: (f32, f32), b: (f32, f32), e: f32) -> bool {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let t = (((px - a.0) * vx + (py - a.1) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    let (qx, qy) = (a.0 + t * vx, a.1 + t * vy);
    (px - qx).powi(2) + (py - qy).powi(2) <= e * e
}

/// The strokes of the Xbox letters, as `[x0, y0, x1, y1]` from `−1` to `1` (Y down).
fn letter_streaks(c: char) -> &'static [[f32; 4]] {
    match c {
        'A' => &[[-0.75, 1.0, 0.0, -1.0], [0.0, -1.0, 0.75, 1.0], [-0.45, 0.35, 0.45, 0.35]],
        'B' => &[
            [-0.6, -1.0, -0.6, 1.0],
            [-0.6, -1.0, 0.25, -1.0],
            [-0.6, 0.0, 0.3, 0.0],
            [-0.6, 1.0, 0.3, 1.0],
            [0.25, -1.0, 0.55, -0.5],
            [0.55, -0.5, 0.3, 0.0],
            [0.3, 0.0, 0.65, 0.5],
            [0.65, 0.5, 0.3, 1.0],
        ],
        'X' => &[[-0.7, -1.0, 0.7, 1.0], [-0.7, 1.0, 0.7, -1.0]],
        'Y' => &[[-0.7, -1.0, 0.0, 0.0], [0.7, -1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
        _ => &[],
    }
}

/// The 3×5 letters of the pills (each row: 3 bits, the left one is `0b100`).
fn letter_3x5(c: char) -> Option<[u8; 5]> {
    Some(match c {
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b110, 0b001, 0b010, 0b100, 0b111],
        '3' => [0b110, 0b001, 0b010, 0b001, 0b110],
        _ => return None,
    })
}


/// The glyph for the key of a footer (the part before `" - "`), in any of the 6 languages: *Enter*
/// → × (A on the Xbox), *Esc* → ○ (B).
fn footer_key_glyph(key: &str, family: ControllerFamily) -> Option<Glyph> {
    let button = |b: usize| binding_glyph(Binding::Button(b as u8), family);
    let prefix = |s: &str| s.split(" - ").next().unwrap_or("").to_string();
    let at = |table: &[&str; 6]| table.iter().any(|t| prefix(t) == key);
    if at(&FOOTER_ESC_RETURN) {
        button(crate::controller::CIRCLE_BUTTON)
    } else if at(&FOOTER_CHOOSE) || at(&FOOTER_CHANGE_KEY) || at(&FOOTER_RETURN) {
        button(crate::controller::CROSS_BUTTON)
    } else if at(&FOOTER_MOVE) {
        Some(Glyph::Directional([true, true, false, false]))
    } else if at(&FOOTER_LR_CHOOSE) || at(&FOOTER_LR_INCREASE) || at(&MODE_FOOTER) {
        Some(Glyph::Directional([false, false, true, true]))
    } else {
        None
    }
}

/// A footer with the glyph: `"Enter - Select"` → `"<×> Select"`. A text that is not `"<key> -
/// <action>"` stays as it is.
pub fn footer_with_glyphs(text: &str, family: ControllerFamily) -> String {
    let Some((key, action)) = text.split_once(" - ") else {
        return text.to_string();
    };
    match footer_key_glyph(key, family) {
        Some(g) => format!("{} {action}", g.char()),
        None => text.to_string(),
    }
}

/// [`footer_with_glyphs`] only with the pad in use.
pub fn footer_if(text: String, glyphs: Option<ControllerFamily>) -> String {
    match glyphs {
        Some(family) => footer_with_glyphs(&text, family),
        None => text,
    }
}

/// The glyph of a pad binding (the DirectInput indices of the DS4, see [`crate::controller`]).
pub fn binding_glyph(l: Binding, family: ControllerFamily) -> Option<Glyph> {
    let xbox = family == ControllerFamily::Xbox;
    Some(match l {
        Binding::Button(b) if xbox => match b {
            0 => Glyph::Letter(2),
            1 => Glyph::Letter(0),
            2 => Glyph::Letter(1),
            3 => Glyph::Letter(3),
            4..=7 => Glyph::Label(XBOX_LABELS + b - 4),
            8 => Glyph::View,
            9 => Glyph::Menu,
            10..=12 => Glyph::Label(XBOX_LABELS + b - 6),
            _ => return None,
        },
        Binding::Button(b) => match b {
            0 => Glyph::Square,
            1 => Glyph::Cross,
            2 => Glyph::Circle,
            3 => Glyph::Triangle,
            // L1 R1 L2 R2, Share Options, L3 R3, PS.
            4..=7 => Glyph::Label(b - 4),
            8 | 9 => Glyph::Label(b - 2),
            10 | 11 => Glyph::Label(b - 6),
            12 => Glyph::Label(8),
            _ => return None,
        },
        Binding::Pov { direction, .. } => {
            let i = match direction {
                POV_TOP => 0,
                LOW_POV => 1,
                LEFT_POV => 2,
                RIGHT_POV => 3,
                _ => return None,
            };
            let mut b = [false; 4];
            b[i] = true;
            Glyph::Directional(b)
        }
        Binding::Axis { axis, sense, .. } => {
            let neg = sense == Sense::Negative;
            match axis as usize {
                AXIS_X => Glyph::Stick(false, if neg { 2 } else { 3 }),
                AXIS_Y => Glyph::Stick(false, if neg { 0 } else { 1 }),
                AXIS_Z => Glyph::Stick(true, if neg { 2 } else { 3 }),
                AXIS_RZ => Glyph::Stick(true, if neg { 0 } else { 1 }),
                AXIS_RX if xbox => Glyph::Label(XBOX_LABELS + 2),
                AXIS_RY if xbox => Glyph::Label(XBOX_LABELS + 3),
                AXIS_RX => Glyph::Label(2),
                AXIS_RY => Glyph::Label(3),
                _ => return None,
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ControllerFamily::{PlayStation, Xbox};

    #[test]
    fn each_glyph_lap_of_its_char() {
        let all = [
            Glyph::Cross,
            Glyph::Circle,
            Glyph::Square,
            Glyph::Triangle,
            Glyph::Directional([true, false, true, false]),
            Glyph::Directional([false; 4]),
            Glyph::Stick(true, 3),
            Glyph::Stick(false, 0),
            Glyph::Label(7),
            Glyph::Label(15),
            Glyph::Letter(3),
            Glyph::View,
            Glyph::Menu,
        ];
        for g in all {
            assert_eq!(Glyph::from_char(g.char()), Some(g), "{g:?}");
        }
        assert_eq!(Glyph::from_char('A'), None);
    }

    #[test]
    fn footers_swap_key_by_glyph_in_6_languages() {
        let cross = Glyph::Cross.char();
        assert_eq!(footer_with_glyphs("Enter - Select", PlayStation), format!("{cross} Select"));
        assert_eq!(footer_with_glyphs("Entrée - Valider", PlayStation), format!("{cross} Valider"));
        assert_eq!(footer_with_glyphs("Entrar - Seleccionar", PlayStation), format!("{cross} Seleccionar"));
        assert_eq!(
            footer_with_glyphs("Esc - Voltar", PlayStation),
            format!("{} Voltar", Glyph::Circle.char())
        );
        let vertical = Glyph::Directional([true, true, false, false]).char();
        for t in FOOTER_MOVE {
            assert!(footer_with_glyphs(t, PlayStation).starts_with(vertical), "{t}");
        }
        let horizontal = Glyph::Directional([false, false, true, true]).char();
        for t in FOOTER_LR_INCREASE {
            assert!(footer_with_glyphs(t, PlayStation).starts_with(horizontal), "{t}");
        }
        assert_eq!(footer_with_glyphs("- Cycle", PlayStation), "- Cycle");
        assert_eq!(footer_with_glyphs("Driver History", PlayStation), "Driver History");
    }

    #[test]
    fn controller_map_bindings_has_all_glyph_in_two_marks() {
        let m = lm24_engine::input::Mapping::controller();
        for (i, l) in m.bindings.iter().enumerate() {
            for f in [PlayStation, Xbox] {
                assert!(binding_glyph(*l, f).is_some(), "action {i}: {l:?} {f:?}");
            }
        }
        assert_eq!(binding_glyph(Binding::Button(1), PlayStation), Some(Glyph::Cross));
        assert_eq!(binding_glyph(Binding::Key(0x1e), Xbox), None);
        let label = |b: u8, f| match binding_glyph(Binding::Button(b), f) {
            Some(Glyph::Label(i)) => LABELS[usize::from(i)],
            _ => "",
        };
        let all = |f| (4..=12).map(|b| label(b, f)).collect::<Vec<_>>();
        assert_eq!(all(PlayStation), ["L1", "R1", "L2", "R2", "SH", "OPT", "L3", "R3", "PS"]);
        assert_eq!(all(Xbox), ["LB", "RB", "LT", "RT", "", "", "LS", "RS", "XB"]);
        for r in LABELS {
            assert!(r.chars().all(|c| letter_3x5(c).is_some()), "{r}");
        }
        assert_eq!(footer_with_glyphs("Enter - Select", Xbox), format!("{} Select", Glyph::Letter(0).char()));
    }

    #[test]
    fn glyph_paints_inside_of_its_box() {
        let a = 16;
        for g in [
            Glyph::Cross,
            Glyph::Triangle,
            Glyph::Label(7),
            Glyph::Stick(false, 2),
            Glyph::Letter(1),
            Glyph::View,
            Glyph::Menu,
        ] {
            let l = g.width(a) + 10;
            let mut buf = vec![0u8; (l * a * 4) as usize];
            paint(&mut buf, l, a, 0, 0, a, g, 255);
            let lit = buf.chunks(4).filter(|p| p[3] > 0).count();
            assert!(lit > 20, "{g:?} painted {lit} pixels");
            for y in 0..a {
                for x in g.width(a)..l {
                    assert_eq!(buf[((y * l + x) * 4 + 3) as usize], 0, "{g:?} at ({x},{y})");
                }
            }
        }
    }

    #[test]
    #[ignore = "writes an image; run by hand"]
    fn glyph_image() {
        let (l, a_buf) = (560, 120);
        let mut buf = vec![0u8; (l * a_buf * 4) as usize];
        for (line, f) in [PlayStation, Xbox].into_iter().enumerate() {
            for (k, a) in [16, 34].into_iter().enumerate() {
                let (mut x, y) = (2, line as i32 * 60 + k as i32 * 20);
                let axes = [AXIS_RX, AXIS_X].map(|e| Binding::Axis {
                    axis: e as u8,
                    sense: Sense::Positive,
                    rule: lm24_engine::input::Rule::Generic,
                });
                for l_ in (0..=12).map(Binding::Button).chain(axes) {
                    let g = binding_glyph(l_, f).unwrap();
                    paint(&mut buf, l, a_buf, x, y, a, g, 255);
                    x += g.width(a) + 2;
                }
            }
        }
        let mut ppm = format!("P6\n{l} {a_buf}\n255\n").into_bytes();
        for p in buf.chunks(4) {
            ppm.extend(p[..3].iter().map(|&c| (u32::from(c) * u32::from(p[3]) / 255) as u8));
        }
        std::fs::write(std::env::temp_dir().join("lm24_glifos.ppm"), ppm).unwrap();
    }
}
