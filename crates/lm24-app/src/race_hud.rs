//! The race HUD (`FUN_00406f00`, instruments of mode 0 in `FUN_004195f0`).
//!
//! This module is pure (no Bevy): it reads the sprite records of the final table of the `.trk` and
//! turns the state of the car into a list of [`HudController`] in pixels of the original (640x480).
//! [`crate::race_hud_bevy`] scales and draws them.

use lm24_data::trk::{TrkFile, TABLE_RECORDS, TABLE_RECORD_SIZE};

/// `texture id of the engine = TEX_ID_BASE + index in the .tex`.
pub const TEX_ID_BASE: u16 = 99;

/// Numbers of the records of the table used by mode 0 (`(address - 0x6f43d0) / 0x28`).
pub mod record {
    /// Panel 174x74 (`0x6f4dd0`).
    pub const PANEL: usize = 64;
    /// Overlay of the temperature indicator (`0x6f4e20`).
    pub const OVERLAY_TEMPERATURE: usize = 66;
    /// Rpm lights `0x6f4e48` (#67), `0x6f4e70` (#68), `0x6f4e98` (#69).
    pub const RPM_LIGHTS: [usize; 3] = [67, 68, 69];
    /// Temperature warning (`0x6f4d80`).
    pub const TEMPERATURE_NOTICE: usize = 62;
    /// Fuel warning (`0x6f4da8`).
    pub const FUEL_NOTICE: usize = 63;
    /// Icon of the car lights (`0x6f4880`).
    pub const LIGHTS_ICON: usize = 30;
}

/// A sprite record of the HUD (one of the 128 of the final table of the `.trk`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudRecord {
    /// `+0`: texture id of the engine (`99 + index in the .tex`); `0` = empty record.
    pub handle: u16,
    /// `+2`.
    pub field_2: u16,
    /// `+4`: width as the game stores it. (The 16x16 icons store 15, the panel 174 and the lights
    /// 10.)
    pub width: u8,
    /// `+5`: height as the game stores it (same note as the width).
    pub height: u8,
    /// `(u0, v0, u1, v1)` normalised in the 256x256 atlas (file `+0xc, +0x10, +0x14, +0x18`).
    pub uv: [f32; 4],
}

impl HudRecord {
    /// Reads a record of `0x28` bytes; `None` if `b` has fewer than 40 bytes.
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        let b = b.get(..TABLE_RECORD_SIZE)?;
        let u16_in = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let f32_in = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        Some(Self {
            handle: u16_in(0),
            field_2: u16_in(2),
            width: b[4],
            height: b[5],
            uv: [f32_in(0xc), f32_in(0x10), f32_in(0x14), f32_in(0x18)],
        })
    }

    /// The index of the texture in the `.tex` of the track (`handle - 99`); `None` if it is not
    /// from the `.tex`.
    pub fn index_in_tex(&self) -> Option<usize> {
        self.handle.checked_sub(TEX_ID_BASE).map(usize::from)
    }
}

/// The records of a table given as bytes (`TABLE_RECORDS x TABLE_RECORD_SIZE`).
pub fn parse_table(bytes: &[u8]) -> Vec<HudRecord> {
    bytes
        .chunks_exact(TABLE_RECORD_SIZE)
        .take(TABLE_RECORDS)
        .filter_map(HudRecord::from_bytes)
        .collect()
}

/// The final table of an open `.trk` (`table_start..table_end`).
pub fn track_table(trk: &TrkFile) -> Vec<HudRecord> {
    trk.bytes()
        .get(trk.table_start..trk.table_end)
        .map(parse_table)
        .unwrap_or_default()
}

//
// A. Black band at the top
//

/// One of the 33 lines of 1 px of the top band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripLine {
    pub y: i32,
    pub width: i32,
    /// `i*4 + 0x7f` (translucent, more opaque at the bottom).
    pub alpha: u8,
}

/// Number of lines of the band (`i = 0..=0x20`).
pub const STRIP_LINES: u32 = 0x21;

/// The alpha of line `i` (`i*4 + 0x7f`).
pub fn strip_alpha(i: u32) -> u8 {
    (i * 4 + 0x7f).min(255) as u8
}

/// The 33 lines of the band for a window of width `w` (`DAT_006c9f98`).
pub fn top_strip(w: i32) -> Vec<StripLine> {
    (0..STRIP_LINES)
        .map(|i| StripLine {
            y: i as i32,
            width: w,
            alpha: strip_alpha(i),
        })
        .collect()
}

/// The band only appears in the normal state: `DAT_009fe42c == 0`, `DAT_004bc80c == 0`,
/// `DAT_004bc81c == 0`. Before these, the replay (`DAT_004bc816 != 0`) sends branches 1, 2, 3, 9,
/// 10 and 11 of `FUN_00406f00` to `FUN_0040c310` (only the blinking symbol), without the band; the
/// replay is only recorded in kinds 1 and 2.
pub fn visible_strip(
    end_009fe42c: bool,
    transition_004bc80c: bool,
    menu_004bc81c: bool,
    replay_004bc816: bool,
) -> bool {
    !replay_004bc816 && !end_009fe42c && !transition_004bc80c && !menu_004bc81c
}

//
// B. Lap panel (the difference of the timer)
//

/// The lap panel is armed with `0xC6` when crossing the line.
pub const LAP_PANEL_STEPS: i32 = 0xC6;

/// `DAT_009fd6d4`: goes down by 1 per step, only with `DAT_00706255 == 0` (outside the pause).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LapPanel {
    pub timer: i32,
}

impl LapPanel {
    /// When crossing the finish line.
    pub fn arm(&mut self) {
        self.timer = LAP_PANEL_STEPS;
    }

    /// One step; `pause` = `DAT_00706255 != 0`.
    pub fn run_step(&mut self, pause: bool) {
        if !pause && self.timer > 0 {
            self.timer -= 1;
        }
    }

    /// The lap panel is shown (`DAT_009fd6d4 > 0`).
    #[cfg(test)]
    pub fn active(&self) -> bool {
        self.timer > 0
    }
}

/// The difference `DAT_004bd994 - DAT_004bc614` blinks: visible if `timer % 20 < 10` or `timer <
/// 100`.
pub fn visible_difference(timer: i32) -> bool {
    timer % 20 < 10 || timer < 100
}

//
// E. Instruments
//

/// Size of the instrument panel.
pub const WIDTH_PANEL: i32 = 174;
pub const HEIGHT_PANEL: i32 = 74;

/// `(X, Y)` of the panel: `(W - 174 - 10, H - 74 - 10)`.
pub fn instrument_origin(w: i32, h: i32) -> (i32, i32) {
    (w - WIDTH_PANEL - 10, h - HEIGHT_PANEL - 10)
}

/// `km/h = trunc(|+0x4ac| * 30 * 0x4FBA3D0B >> 42)`; in mph (`DAT_006eae28 == 1`) `v / 8.0 * 5.0`.
pub fn game_speed(raw: i32, mph: bool) -> i32 {
    let kmh = ((i64::from(raw).abs() * 30 * 0x4FBA_3D0B_i64) >> 42) as i32;
    if mph {
        (f64::from(kmh) / 8.0 * 5.0) as i32
    } else {
        kmh
    }
}

/// The speed shown: mean of 4 readings `(v + a + b + c) >> 2`, with the previous 3.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SpeedSmoother {
    previous: [i32; 3],
}

impl SpeedSmoother {
    /// Takes the reading `v` (already in km/h or mph) and returns the one shown.
    pub fn run_step(&mut self, v: i32) -> i32 {
        let [a, b, c] = self.previous;
        self.previous = [v, a, b];
        (v + a + b + c) >> 2
    }
}

/// The gear in 1 character: `R` if `+0x2520 == 0`, otherwise the digit.
pub fn gear_glyph(gear: i32) -> char {
    if gear == 0 {
        'R'
    } else {
        char::from_digit(gear.clamp(0, 9) as u32, 10).unwrap_or('?')
    }
}

/// The 3 glyphs of the speed in the panel font `DAT_006fb748`: `'A' + digit` (hundreds, tens,
/// units).
pub fn speed_glyphs(v: i32) -> String {
    let u = v.unsigned_abs();
    let glyph = |d: u32| if d > 0 { (0x41u8.wrapping_add(d as u8)) as char } else { 'A' };
    let c = u / 100;
    let rest = if c > 0 { u % 100 } else { u };
    let d = rest / 10;
    let unit = if d > 0 { rest % 10 } else { rest };
    [glyph(c), glyph(d), glyph(unit)].iter().collect()
}

/// Which of the 3 rpm lights are on: rpm above `0.90 / 0.93 / 0.96 * redline`.
pub fn rpm_lights(rpm: i32, redline: i32) -> [bool; 3] {
    let above = |f: f64| redline > 0 && f64::from(rpm) > f64::from(redline) * f;
    [above(0.90), above(0.93), above(0.96)]
}

/// The bars of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    Rpm,
    Fuel,
    Temperature,
    /// The red line of the limiter `+0x209c` (only with `DAT_006eac28 == 1`).
    Limiter,
}

/// The line of the limiter (`FUN_004195f0` `0x419922..0x41996d`): `Tile(X + 7 + ftol(209c/20e0 *
/// 123), ...)`.
pub const HEIGHT_LIMITER: i32 = 0x16;
/// The colour of the limiter line (`0xff, 0, 0`).
pub const COLOR_LIMITER: (u8, u8, u8) = (0xff, 0, 0);

/// The `x` of the limiter line relative to the `X` of the instruments: `7 + ftol(209c/20e0 * 123)`.
pub fn limiter_x(c209c: i32, c20e0: i32) -> i32 {
    if c20e0 == 0 {
        return 7;
    }
    7 + (f64::from(c209c) / f64::from(c20e0) * f64::from(RPM_MAX_WIDTH)) as i32
}

/// Maximum width of the bars (pixels), from `FUN_004195f0`: rpm 123x49 (fraction
/// `+0x2524/+0x20e0`).
pub const RPM_MAX_WIDTH: f32 = 123.0;
pub const RPM_HEIGHT: i32 = 49;
pub const WIDTH_FUEL_MAX: f32 = 110.0;
pub const HEIGHT_FUEL: i32 = 8;
pub const WIDTH_TEMPERATURE_MAX: f32 = 35.0;
pub const HEIGHT_TEMPERATURE: i32 = 62;
/// Fill colour of the bars `RGB(9,237,251)`.
pub const FULL_BAR: (u8, u8, u8) = (9, 237, 251);
/// `+0x2090` / `+0x2094` go from 0 to `1 << 24`.
const FUEL_SCALE_TEMPERATURE: f32 = 16_777_216.0;
/// Threshold of the fuel warning (`+0x2090 < 0x333333`).
const FUEL_THRESHOLD: i32 = 0x0033_3333;
/// Threshold of the temperature warning (`+0x2094 >> 12 > 0xbff`).
const TEMPERATURE_THRESHOLD: i32 = 0xbff;

/// Background colour of the bars `RGB(23,65,67)` (`FUN_004195f0`).
pub const BACKGROUND_FUEL: (u8, u8, u8) = (0x17, 0x41, 0x43);

/// Width of the rpm bar: `rpm / redline * 123`. The `redline` (`+0x20e0`) comes from the `.car`.
pub fn rpm_width(rpm: i32, redline: i32) -> f32 {
    if redline > 0 {
        rpm as f32 / redline as f32 * RPM_MAX_WIDTH
    } else {
        0.0
    }
}

/// Width of the fuel bar: `+0x2090 / 0x1000000 * 110`.
pub fn fuel_width(t: i32) -> f32 {
    t as f32 / FUEL_SCALE_TEMPERATURE * WIDTH_FUEL_MAX
}

/// Warning #63 (`FUEL_NOTICE`): `+0x2090 < 0x333333`. The argument is `+0x2090`.
pub fn fuel_notice(c: i32) -> bool {
    c < FUEL_THRESHOLD
}

/// Warning #62 (`TEMPERATURE_NOTICE`): `+0x2094 >> 12 > 0xbff`. The argument is `+0x2094`.
pub fn temperature_notice(t: i32) -> bool {
    (t >> 12) > TEMPERATURE_THRESHOLD
}

/// Blinking of the warnings: `tick % 30 < 15`.
pub fn blink_from_notices(tick: u32) -> bool {
    tick % 30 < 15
}

/// A drawing command of the HUD (pixels of the original; origin at the top left corner).
#[derive(Debug, Clone, PartialEq)]
pub enum HudController {
    /// A sprite of the table of the `.trk` (index of the record) with the top left corner at `(x,
    /// y)`.
    Sprite { record: usize, x: i32, y: i32 },
    /// `SetViewport` (`FUN_0044ffb0(0, 0, w, height, 512.0)`): with `Some(height)` what follows is
    /// only drawn inside it.
    Crop { height: Option<i32> },
    /// `FUN_00403860`/`FUN_00403090`: the `DrawPrimT(4, ..)` of the given record at `(x, y)..(x +
    /// 0x28, y + 0x28)`.
    Sprite40 { record: usize, x: i32, y: i32 },
    /// A fill bar starting at `(x, y)`.
    Bar {
        bar: Bar,
        x: i32,
        y: i32,
        width: f32,
        height: Option<i32>,
    },
    /// Text in one of the fonts of the `.trk` ([`HudFont`]); `(x, y)` is the alignment point.
    Text {
        x: i32,
        y: i32,
        text: String,
        font: HudFont,
        alignment: Align,
        /// RGB (multiplies the glyph; 255,255,255 = white).
        color: (u8, u8, u8),
        /// Alfa 0..255.
        alpha: u8,
    },
    /// The icon of model `nn` (`FUN_004133e0(x, y, nn)` with `UseIcons(1)`): 128x32 of `scars.dat`.
    Icon { nn: i32, x: i32, y: i32 },
    /// `Tile` (`0x6c9c84`) with the given colour; `alpha` is that of the `SetAlpha(1, a)` around it
    /// (255 without it).
    Rectangle {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        color: (u8, u8, u8),
        alpha: u8,
    },
    /// `DrawLine` (`0x6c9bac`, `D3DPT_LINELIST`), horizontal, from `(x, y)` to `(x + width, y)`
    /// with the colour of the two ends.
    Gradient {
        x: i32,
        y: i32,
        width: i32,
        left: (u8, u8, u8),
        right: (u8, u8, u8),
    },
    /// `DrawLine2` (`0x6c9bb0`) from `from` to `until`.
    Line {
        from: (i32, i32),
        until: (i32, i32),
        color: (u8, u8, u8),
    },
    /// The quad of `DrawClipPrimT` (`0x6c9ba8`) with the given record at `(x0, y0)..(x1, y1)`, with
    /// `v` inverted.
    Glow {
        record: usize,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: (u8, u8, u8),
        alpha: u8,
    },
    /// A quad of `FUN_00417cf0` (the car drawing of Professional): the part `(rx, ry, rw, rh)` of
    /// the record, with a colour.
    SpriteChunk {
        record: usize,
        x: i32,
        y: i32,
        rx: i32,
        ry: i32,
        rw: i32,
        rh: i32,
        color: (u8, u8, u8),
    },
}

/// The state of the car that the instruments read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstrumentInput {
    /// `+0x2524`.
    pub rpm: i32,
    /// `+0x20e0`.
    pub redline: i32,
    /// `+0x2520` (0 = reverse).
    pub gear: i32,
    /// `+0x25d0` (gear change in progress if != 0).
    pub swap: i32,
    /// The smoothed speed ([`SpeedSmoother`]).
    pub shown_speed: i32,
    /// `+0x2094` (fraction of the temperature bar); `None` = no reading.
    pub temperature: Option<i32>,
    /// `+0x2090` (fraction of the fuel bar); `None` = no reading.
    pub fuel: Option<i32>,
    /// `*(+0x554) + 0x1c3 != 0` (car lights).
    pub car_lights: bool,
    /// `+0x209c` (the rpm limiter) when `DAT_006eac28 == 1`; `None` with Pits Off (no line).
    pub limiter: Option<i32>,
}

/// The commands of the instruments of mode 0 for a `w x h` window and the counter `tick`.
pub fn instruments(e: &InstrumentInput, w: i32, h: i32, tick: u32) -> Vec<HudController> {
    let (x, y) = instrument_origin(w, h);
    let mut v = Vec::new();

    // Bars (`FUN_004195f0` `0x419600..0x419800`): drawn BEFORE the panel, which goes over them.
    let rpm = rpm_width(e.rpm, e.redline);
    v.push(HudController::Bar {
        bar: Bar::Rpm,
        x: x + 10,
        y: y + 2,
        width: rpm,
        height: Some(RPM_HEIGHT),
    });
    let fuel = e.fuel.map_or(0.0, fuel_width);
    v.push(HudController::Bar {
        bar: Bar::Fuel,
        x: x + 0x19,
        y: y + 0x39,
        width: fuel,
        height: Some(HEIGHT_FUEL),
    });
    // Temperature (`0x41970b..0x41978a`): sprite #66 (`0x6f4e20`) at `(X+0x85, Y+2)` and, over it,
    // the background that covers the empty part.
    v.push(HudController::Sprite {
        record: record::OVERLAY_TEMPERATURE,
        x: x + 0x85,
        y: y + 2,
    });
    if let Some(t) = e.temperature {
        let f = t as f32 / FUEL_SCALE_TEMPERATURE;
        let full = (f * WIDTH_TEMPERATURE_MAX) as i32;
        v.push(HudController::Bar {
            bar: Bar::Temperature,
            x: x + 0x85 + full,
            y: y + 2,
            width: ((1.0 - f) * WIDTH_TEMPERATURE_MAX) as i32 as f32,
            height: Some(HEIGHT_TEMPERATURE),
        });
    }

    // The 174x74 panel over the bars (`0x419800`).
    v.push(HudController::Sprite {
        record: record::PANEL,
        x,
        y,
    });

    // The red line of the limiter `+0x209c` (only with `DAT_006eac28 == 1`).
    if let Some(c209c) = e.limiter {
        v.push(HudController::Bar {
            bar: Bar::Limiter,
            x: x + limiter_x(c209c, e.redline),
            y: y + 2,
            width: 1.0,
            height: Some(HEIGHT_LIMITER),
        });
    }

    // Rpm lights: the 1st at X+0x30 (#67), the 2nd at X+0x3e (#69), the 3rd at X+0x4c (#68).
    let lights = rpm_lights(e.rpm, e.redline);
    let place = [
        (0x30, record::RPM_LIGHTS[0]),
        (0x3e, record::RPM_LIGHTS[2]),
        (0x4c, record::RPM_LIGHTS[1]),
    ];
    for (lit, (dx, reg)) in lights.iter().zip(place) {
        if *lit {
            v.push(HudController::Sprite {
                record: reg,
                x: x + dx,
                y: y + 0x2c,
            });
        }
    }

    // Warnings (they blink: tick % 30 < 15).
    let blink = blink_from_notices(tick);
    if blink && e.fuel.is_some_and(fuel_notice) {
        v.push(HudController::Sprite {
            record: record::FUEL_NOTICE,
            x: x + 0x94,
            y: y + 0x32,
        });
    }
    if blink && e.temperature.is_some_and(temperature_notice) {
        v.push(HudController::Sprite {
            record: record::TEMPERATURE_NOTICE,
            x: x + 0x94,
            y: y + 0x1c,
        });
    }
    if e.car_lights {
        v.push(HudController::Sprite {
            record: record::LIGHTS_ICON,
            x: x + 0x38,
            y: y + 0x1c,
        });
    }

    // Text: gear (only without a gear change in progress) and speed.
    if e.swap == 0 {
        v.push(HudController::Text {
            x: x - 1,
            y: y + 1,
            text: gear_glyph(e.gear).to_string(),
            font: HudFont::Panel,
            alignment: Align::Left,
            color: WHITE,
            alpha: 255,
        });
    }
    v.push(HudController::Text {
        x: x + 0x5c,
        y: y + 0xf,
        text: speed_glyphs(e.shown_speed),
        font: HudFont::Panel,
        alignment: Align::Left,
        color: WHITE,
        alpha: 255,
    });
    v
}

//
// Panels 1 and 2 of the car (`FUN_00419ec0`: `DAT_006eadf4` 0 -> `FUN_004195f0`, 1 ->
// `FUN_00418400`, others -> `FUN_00418bd0`).

/// Records of panels 1 and 2 (`(address - 0x6f43d0) / 0x28`).
pub mod panel_record {
    /// Panel of mode 1 (`0x6f4d58`).
    pub const PANEL_1: usize = 61;
    /// Car lights in mode 1 (`0x6f48a8`).
    pub const LIGHTS_1: usize = 31;
    /// Panel of mode 2 (`0x6f4cb8`).
    pub const PANEL_2: usize = 57;
    /// Temperature warning of mode 2 (`0x6f4ce0`).
    pub const TEMPERATURE_NOTICE_2: usize = 58;
    /// Fuel warning of mode 2 (`0x6f4d08`).
    pub const FUEL_NOTICE_2: usize = 59;
    /// Car lights in mode 2 (`0x6f4d30`).
    pub const LIGHTS_2: usize = 60;
    /// The rpm glow of mode 2 (`0x6f5348`, the quad of `DrawClipPrimT`).
    pub const GLOW_2: usize = 99;
}

/// The pixels of a line from `from` to `until` (Bresenham, both ends included), like `DrawLine2`.
pub fn line_pixels(from: (i32, i32), until: (i32, i32)) -> Vec<(i32, i32)> {
    let (mut x, mut y) = from;
    let (dx, dy) = ((until.0 - x).abs(), -(until.1 - y).abs());
    let (sx, sy) = ((until.0 - x).signum(), (until.1 - y).signum());
    let mut error = dx + dy;
    let mut v = vec![(x, y)];
    while (x, y) != until {
        let e2 = 2 * error;
        if e2 >= dy {
            error += dy;
            x += sx;
        }
        if e2 <= dx {
            error += dx;
            y += sy;
        }
        v.push((x, y));
    }
    v
}

/// `ftol` of `FUN_00494d90` (truncates towards zero).
fn ftol(v: f64) -> i32 {
    v as i32
}

/// `v / 2^24` like `FLD [0x49a728]; FIDIVR` (`0x49a728` = `16777216.0`).
fn fraction_24(v: i32) -> f64 {
    f64::from(v) / 16_777_216.0
}

/// `rpm / redline` (`FILD; FILD; FSTP float; FDIV`): `(extended, kept as float)`; 0 without a
/// redline.
fn regime_fraction(rpm: i32, redline: i32) -> (f64, f32) {
    if redline == 0 {
        return (0.0, 0.0);
    }
    let f = f64::from(rpm) / f64::from(redline as f32);
    (f, f as f32)
}

/// A needle of mode 2 (`0x419078..0x41912c`): the angle `(v/2^24 * 0.505 + 0.375) * 2pi`.
fn pointer(x: i32, y: i32, v: i32) -> HudController {
    let a = (fraction_24(v) * f64::from(0.505f32) + 0.375) * f64::from(std::f32::consts::TAU);
    let cos = a.cos() as f32;
    let sin = (a as f32).sin();
    HudController::Line {
        from: (x, y),
        until: (
            ftol(f64::from(cos) * 10.0 + f64::from(x as f32)),
            ftol(f64::from(y) + f64::from(sin) * 10.0),
        ),
        color: (200, 200, 200),
    }
}

fn rectangle(x: i32, y: i32, width: i32, height: i32, color: (u8, u8, u8)) -> HudController {
    HudController::Rectangle {
        x,
        y,
        width,
        height,
        color,
        alpha: 255,
    }
}

fn panel_text(x: i32, y: i32, text: String, font: HudFont) -> HudController {
    HudController::Text {
        x,
        y,
        text,
        font,
        alignment: Align::Left,
        color: WHITE,
        alpha: 255,
    }
}

/// Panel 1 (`FUN_00418400`). `size` gives the width and the height stored in the record of the
/// panel.
pub fn panel_1(
    e: &InstrumentInput,
    w: i32,
    h: i32,
    tick: u32,
    size: &dyn Fn(usize) -> (i32, i32),
) -> Vec<HudController> {
    use panel_record as r;
    let (pl, pa) = size(r::PANEL_1);
    let (x, y) = (w - pl - 10, h - pa - 10);
    let mut v = Vec::new();
    // The rpm (`0x41844a..0x4184d8`): black up to `f*123`, RGB(100,199,149) in the rest.
    let (f, f32_) = regime_fraction(e.rpm, e.redline);
    let w1 = ftol(f * 123.0);
    v.push(rectangle(x + 10, y + 2, w1, 0x3e, (0, 0, 0)));
    v.push(rectangle(x + 10 + w1, y + 2, ftol((1.0 - f64::from(f32_)) * 123.0), 0x3e, (100, 199, 149)));
    // The temperature (`0x4184e9..0x41856e`): RGB(0x80,0,0) up to `t*32`, RGB(0x46,0xa9,0x77) in
    // the rest.
    if let Some(t) = e.temperature {
        let ft = fraction_24(t);
        let w3 = ftol(ft * 32.0);
        v.push(rectangle(x + 0x85, y + 2, w3, 0x3e, (0x80, 0, 0)));
        v.push(rectangle(x + 0x85 + w3, y + 2, ftol((1.0 - f64::from(ft as f32)) * 32.0), 0x3e, (0x46, 0xa9, 0x77)));
    }
    // The panel (`0x4185bb`).
    v.push(HudController::Sprite { record: r::PANEL_1, x, y });
    // The limiter (`0x418668..0x4186ad`), only with `DAT_006eac28 == 1`.
    if let Some(c209c) = e.limiter {
        v.push(HudController::Bar {
            bar: Bar::Limiter,
            x: x + limiter_x(c209c, e.redline),
            y: y + 2,
            width: 1.0,
            height: Some(HEIGHT_LIMITER),
        });
    }
    // The gear (`0x4186da..0x41871f`, without a gear change) and the speed (`0x418869..0x418881`),
    // in table 4.
    if e.swap == 0 {
        v.push(panel_text(x, y, gear_glyph(e.gear).to_string(), HudFont::Panel4));
    }
    v.push(panel_text(x + 0x57, y + 0x13, speed_glyphs(e.shown_speed), HudFont::Panel4));
    // The fuel (`0x418886..0x4188ee`): `SetAlpha(1, 0x80)`, red up to `c*110`, `SetAlpha(0, 0)`.
    if let Some(c) = e.fuel {
        v.push(HudController::Rectangle {
            x: x + 0x19,
            y: y + 0x39,
            width: ftol(f64::from(fraction_24(c) as f32) * 110.0),
            height: 8,
            color: (0xff, 0, 0),
            alpha: 0x80,
        });
    }
    // The three rpm lights (`0x4188f4..0x4189c9`): 8x8, red above 0.7/0.8/0.9 of the redline.
    let redline = e.redline as f32;
    for (k, dx) in [(0.7f32, 0x2d), (0.8f32, 0x3b), (0.9f32, 0x49)] {
        if f64::from(redline) * f64::from(k) < f64::from(e.rpm) {
            v.push(rectangle(x + dx, y + 0x2b, 8, 8, (0xff, 0, 0)));
        }
    }
    // The warnings (`0x4189cc..0x418b1c`, blinking with `DAT_006fd860 % 30 < 15`) and the car
    // lights.
    let blink = blink_from_notices(tick);
    if blink && e.fuel.is_some_and(fuel_notice) {
        v.push(HudController::Sprite { record: record::FUEL_NOTICE, x: x + 0x94, y: y + 0x32 });
    }
    if blink && e.temperature.is_some_and(temperature_notice) {
        v.push(HudController::Sprite { record: record::TEMPERATURE_NOTICE, x: x + 0x94, y: y + 0x1c });
    }
    if e.car_lights {
        v.push(HudController::Sprite { record: r::LIGHTS_1, x: x + 0x38, y: y + 0x1c });
    }
    v
}

/// Panel 2 (`FUN_00418bd0`): the two dials with their needles.
pub fn panel_2(
    e: &InstrumentInput,
    w: i32,
    h: i32,
    tick: u32,
    size: &dyn Fn(usize) -> (i32, i32),
) -> Vec<HudController> {
    use panel_record as r;
    let (pl, pa) = size(r::PANEL_2);
    let (x, y) = (w - pl - 10, h - pa - 10);
    let mut v = Vec::new();
    // The rpm (`0x418c11..0x418c97`): black up to `f*120`, RGB(0x87,0x89,0x40) in the rest.
    let (f, f32_) = regime_fraction(e.rpm, e.redline);
    let w1 = ftol(f * 120.0);
    v.push(rectangle(x + 0xf, y + 0x11, w1, 0x3e, (0, 0, 0)));
    v.push(rectangle(x + 0xf + w1, y + 0x11, ftol((1.0 - f64::from(f32_)) * 120.0), 0x3e, (0x87, 0x89, 0x40)));
    v.push(HudController::Sprite { record: r::PANEL_2, x, y });
    // The limiter (`0x418d98..0x418def`): the glyph "a" (`0x49a6d0`) of table 5.
    if let Some(c209c) = e.limiter {
        let k = if e.redline == 0 { 0 } else { ftol(f64::from(c209c) / f64::from(e.redline) * 120.0) };
        v.push(panel_text(x + 0xa + k, y + 0xd, "a".to_string(), HudFont::Panel5));
    }
    if e.swap == 0 {
        v.push(panel_text(x + 0xc, y + 0xd, gear_glyph(e.gear).to_string(), HudFont::Panel5));
    }
    v.push(panel_text(x + 0x32, y + 6, speed_glyphs(e.shown_speed), HudFont::Panel5));
    let blink = blink_from_notices(tick);
    // The fuel: the warning (`0x418fd0..0x419069`) and the needle (`0x419078..0x41912c`).
    if blink && e.fuel.is_some_and(fuel_notice) {
        v.push(HudController::Sprite { record: r::FUEL_NOTICE_2, x: x + 0xb1, y: y + 0x17 });
    }
    if let Some(c) = e.fuel {
        v.push(pointer(x + 0xaf, y + 0x16, c));
    }
    // The temperature: the warning (`0x419138..0x4191d7`) and the needle (`0x4191e6..0x419284`).
    if blink && e.temperature.is_some_and(temperature_notice) {
        v.push(HudController::Sprite { record: r::TEMPERATURE_NOTICE_2, x: x + 0xb0, y: y + 0x46 });
    }
    if let Some(t) = e.temperature {
        v.push(pointer(x + 0xaf, y + 0x45, t));
    }
    // The rpm light (`0x4192c9..0x4193b8`): red above 0.9*R; between 0.7*R and 0.9*R the red grows.
    let rpm = e.rpm as f32;
    let redline = e.redline as f32;
    let t = if f64::from(redline) * f64::from(0.9f32) < f64::from(rpm) {
        v.push(rectangle(x + 0x99, y + 0x2c, 3, 4, (0xff, 0, 0)));
        1.0f32
    } else {
        let r07 = (f64::from(redline) * f64::from(0.7f32)) as f32;
        if r07 < rpm {
            let t = ((f64::from(rpm) - f64::from(r07)) / (f64::from(redline) * f64::from(0.2f32))) as f32;
            let red = (0xad + ftol(f64::from(t) * 82.0)) as i16 as u8;
            v.push(rectangle(x + 0x99, y + 0x2c, 3, 4, (red, 0x1a, 0x1a)));
            t
        } else {
            0.0
        }
    };
    // The glow (`0x4193be..0x419557`) above 0.5*R: record 99 at `(X+0x8c, Y+0x20)..(X+0xaa,
    // Y+0x3e)`.
    if f64::from(redline) * 0.5 < f64::from(rpm) {
        v.push(HudController::Glow {
            record: r::GLOW_2,
            x0: x + 0x8c,
            y0: y + 0x20,
            x1: x + 0xaa,
            y1: y + 0x3e,
            color: (ftol(f64::from(t) * 255.0) as u8, 0, 0),
            alpha: 0x80,
        });
    }
    if e.car_lights {
        v.push(HudController::Sprite { record: r::LIGHTS_2, x: x + 0x6f, y: y + 0x10 });
    }
    v
}

/// `FUN_00419ec0`: the car panel by `DAT_006eadf4` (the `speedo` of the codes).
pub fn car_panel(
    mode_6eadf4: u8,
    e: &InstrumentInput,
    w: i32,
    h: i32,
    tick: u32,
    size: &dyn Fn(usize) -> (i32, i32),
) -> Vec<HudController> {
    match mode_6eadf4 {
        0 => instruments(e, w, h, tick),
        1 => panel_1(e, w, h, tick, size),
        _ => panel_2(e, w, h, tick, size),
    }
}

/// The record of the car drawing of Professional (`0x6f4ba0 = 0x6f43d0 + 50*0x28`).
pub const PROFESSIONAL_CAR_RECORD: usize = 50;

/// The 12 rectangles `(x, y, w, h)` of the car drawing (`0x4ad6a8`, step `0x14`).
pub const CAR_RECTANGLES: [[i32; 4]; 12] = [
    [0, 0, 10, 35],
    [10, 0, 28, 7],
    [38, 0, 10, 35],
    [10, 7, 28, 26],
    [0, 35, 10, 22],
    [38, 35, 10, 22],
    [10, 42, 28, 19],
    [0, 57, 10, 35],
    [38, 57, 10, 35],
    [10, 61, 28, 9],
    [10, 70, 28, 22],
    [10, 33, 28, 9],
];

/// The colours of `FUN_00417b00` (`0x4b0588..0x4b05c0`, written by `FUN_0041e570` at `0x4203b0..`).
mod tire_colors {
    /// `0x4b0588`: the puncture passed 3/4 of the limit.
    pub const PIERCED: [i32; 3] = [0, 0, 0];
    /// `0x4b0594`: the slack `[5]`.
    pub const GAP: [i32; 3] = [0, 0x20, 0x40];
    /// `0x4b05a0`: the worn tyre.
    pub const USAGE: [i32; 3] = [0, 0x20, 0xff];
    /// `0x4b05ac`: the new tyre.
    pub const NEW: [i32; 3] = [0x40, 0x80, 0x40];
    /// `0x4b05b8`: the load/temperature `[4]` below `0x1000`.
    pub const COLD: [i32; 3] = [0xff, 0x40, 0];
}

/// What `FUN_00417f00` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfessionalInput {
    /// The 4 tyre blocks of the camera car (`DAT_004bc634 + 0x26e8/2708/2728/2748`).
    pub tires: [[i32; 8]; 4],
    /// `DAT_006fb76c` (the puncture limit).
    pub limit_6fb76c: i32,
    /// The 12 damage zones of the body of the camera car (`*(+0x554) + 0x1fc..0x228`).
    pub zones: [i32; 12],
    /// `DAT_004bd988 + 0x1ed0` (the sum of the damage of the player's car).
    pub damage_1ed0: i32,
    /// `DAT_004bc828` (the physics step; bit 8 makes the punctured tyre blink).
    pub step_4bc828: i32,
    /// `DAT_006fd860` (the drawing frames; high damage makes the car blink).
    pub frame_6fd860: i32,
}

/// The colour of a tyre (`FUN_00417b00`), in the order of `GfxTile` (R, G, B), and whether the tyre
/// is drawn at 3/4 (punctured).
pub fn tire_color(b: &[i32; 8], limit: i32, step_4bc828: i32) -> (u8, u8, u8) {
    use tire_colors as k;
    // `local_1c/18/14` = the components `[+0, +4, +8]`.
    let mix = |a: [i32; 3], pa: i32, c: [i32; 3], pc: i32| -> [i32; 3] {
        std::array::from_fn(|i| a[i].wrapping_mul(pa).wrapping_add(c[i].wrapping_mul(pc)) >> 12)
    };
    let i1 = ((0x1000i32.wrapping_sub(limit)).wrapping_mul(b[3] >> 12) >> 12)
        .wrapping_add(limit)
        .wrapping_sub(b[6] >> 12);
    let mut c = mix(k::NEW, i1, k::USAGE, 0x1000i32.wrapping_sub(i1));
    if b[4] < 0x1000 {
        let p = 0x1000i32.wrapping_sub(b[4]);
        c = mix(k::COLD, p, c, 0x1000i32.wrapping_sub(p));
    }
    if 0 < b[5] {
        c = mix(k::GAP, b[5], c, 0x1000i32.wrapping_sub(b[5]));
    }
    if limit.wrapping_mul(0xc00) < b[6] {
        c = k::PIERCED;
    }
    // Two opaque `GfxTile` at the same place: the 3/4 one with `(this_step & 8) == 0 || puncture
    // == 0`.
    if (step_4bc828 & 8) == 0 && b[6] != 0 {
        c = c.map(|v| v.wrapping_mul(3) >> 2);
    }
    (c[2] as u8, c[1] as u8, c[0] as u8)
}

/// The colours of the 12 rectangles of the car drawing (`FUN_00417f00`): `a` = `0x80` + the zones.
pub fn car_colors(e: &ProfessionalInput) -> [(u8, u8, u8); 12] {
    let f = e.frame_6fd860;
    // `0x49a704 = 30` e `0x49a700 = 20`.
    let lit = (e.damage_1ed0 < 0xc9 || f.rem_euclid(30) < 0x10) && (e.damage_1ed0 < 0xfb || f.rem_euclid(20) < 0xb);
    let z = &e.zones;
    let mut a = [0x80i32; 12];
    if lit {
        let s2 = |p: i32, q: i32| p.wrapping_add(q).wrapping_add(0x80);
        let s4 = |p: i32, q: i32, r: i32, s: i32| (p.wrapping_add(q).wrapping_add(r).wrapping_add(s) >> 1) + 0x80;
        a[0] = s2(z[8], z[10]);
        a[1] = s4(z[10], z[8], z[9], z[11]);
        a[2] = s2(z[9], z[11]);
        a[4] = s2(z[4], z[6]);
        a[5] = s2(z[5], z[7]);
        a[6] = s4(z[7], z[5], z[4], z[6]);
        a[7] = s2(z[0], z[2]);
        a[8] = s2(z[1], z[3]);
        a[10] = s4(z[2], z[0], z[1], z[3]);
    }
    a.map(|v| (v as u8, 0x100i32.wrapping_sub(v) as u8, 0x100i32.wrapping_sub(v) as u8))
}

/// The panel of Professional (`FUN_00417f00`), called by the 3 panels.
pub fn professional_panel(e: &ProfessionalInput, h: i32) -> Vec<HudController> {
    let (x, y) = (0x14, h - 0x64);
    let mut v = Vec::with_capacity(16);
    let corners = [(x - 3, y + 8), (x + 0x29, y + 8), (x - 3, y + 0x3a), (x + 0x29, y + 0x3a)];
    for (b, (px, py)) in e.tires.iter().zip(corners) {
        v.push(HudController::Rectangle {
            x: px,
            y: py,
            width: 10,
            height: 0x14,
            color: tire_color(b, e.limit_6fb76c, e.step_4bc828),
            alpha: 255,
        });
    }
    for (r, color) in CAR_RECTANGLES.iter().zip(car_colors(e)) {
        v.push(HudController::SpriteChunk {
            record: PROFESSIONAL_CAR_RECORD,
            x,
            y,
            rx: r[0],
            ry: r[1],
            rw: r[2],
            rh: r[3],
            color,
        });
    }
    v
}

#[cfg(test)]
mod professional_tests {
    use super::*;

    fn new() -> [i32; 8] {
        [0, 0, 0, 0x100_0000, 0x1000, 0, 0, 2]
    }

    #[test]
    fn new_tire_is_green_and_red_usage() {
        assert_eq!(tire_color(&new(), 0x400, 0), (0x40, 0x80, 0x40));
        let mut b = new();
        b[3] = 0;
        assert_eq!(tire_color(&b, 0x400, 0), (0xcf, 0x38, 0x10));
    }

    #[test]
    fn cold_gap_and_puncture() {
        let mut b = new();
        b[4] = 0;
        assert_eq!(tire_color(&b, 0x400, 0), (0, 0x40, 0xff));
        let mut b = new();
        b[5] = 0x1000;
        assert_eq!(tire_color(&b, 0x400, 0), (0x40, 0x20, 0));
        let mut b = new();
        b[6] = 0x400 * 0xc00 + 1;
        assert_eq!(tire_color(&b, 0x400, 8), (0, 0, 0));
        let mut b = new();
        b[6] = 0x1000;
        let whole = tire_color(&b, 0x400, 8);
        let quarter_three = tire_color(&b, 0x400, 0);
        assert_eq!(quarter_three, ((whole.0 as i32 * 3 >> 2) as u8, (whole.1 as i32 * 3 >> 2) as u8, (whole.2 as i32 * 3 >> 2) as u8));
    }

    fn input() -> ProfessionalInput {
        ProfessionalInput {
            tires: [new(); 4],
            limit_6fb76c: 0x400,
            zones: [0; 12],
            damage_1ed0: 0,
            step_4bc828: 0,
            frame_6fd860: 0,
        }
    }

    #[test]
    fn zones_redden_car_and_high_damage_blinks() {
        let mut e = input();
        e.zones[8] = 0x20;
        e.zones[10] = 0x10;
        let c = car_colors(&e);
        assert_eq!(c[0], (0xb0, 0x50, 0x50));
        assert_eq!(c[1], (0x98, 0x68, 0x68)); // (0x10 + 0x20) >> 1 + 0x80
        assert_eq!(c[3], (0x80, 0x80, 0x80));
        e.damage_1ed0 = 201;
        e.frame_6fd860 = 16;
        assert_eq!(car_colors(&e)[0], (0x80, 0x80, 0x80));
        e.frame_6fd860 = 15;
        assert_eq!(car_colors(&e)[0], (0xb0, 0x50, 0x50));
        e.damage_1ed0 = 251;
        e.frame_6fd860 = 11;
        assert_eq!(car_colors(&e)[0], (0x80, 0x80, 0x80));
    }

    #[test]
    fn panel_has_4_tires_and_12_chunks_in_20_and_h_minus_100() {
        let v = professional_panel(&input(), 480);
        assert_eq!(v.len(), 16);
        assert!(matches!(v[0], HudController::Rectangle { x: 17, y: 388, width: 10, height: 20, .. }));
        assert!(matches!(v[3], HudController::Rectangle { x: 61, y: 438, .. }));
        assert!(matches!(
            v[15],
            HudController::SpriteChunk { record: 50, x: 20, y: 380, rx: 10, ry: 33, rw: 28, rh: 9, .. }
        ));
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    fn input() -> InstrumentInput {
        InstrumentInput {
            rpm: 8000,
            redline: 10000,
            gear: 3,
            swap: 0,
            shown_speed: 178,
            temperature: Some(0x80_0000),
            fuel: Some(0x20_0000),
            car_lights: true,
            limiter: Some(9000),
        }
    }

    fn size(_: usize) -> (i32, i32) {
        (174, 74)
    }

    #[test]
    fn mode_0_and_of_always_and_other_are_read_panels() {
        let e = input();
        assert_eq!(car_panel(0, &e, 640, 480, 0, &size), instruments(&e, 640, 480, 0));
        assert!(car_panel(1, &e, 640, 480, 0, &size)
            .contains(&HudController::Sprite { record: 61, x: 640 - 184, y: 480 - 84 }));
        assert!(car_panel(2, &e, 640, 480, 0, &size)
            .contains(&HudController::Sprite { record: 57, x: 640 - 184, y: 480 - 84 }));
    }

    #[test]
    fn panel_1_has_bars_lights_and_translucent_fuel() {
        let (x, y) = (640 - 184, 480 - 84);
        let v = panel_1(&input(), 640, 480, 0, &size);
        assert_eq!(v[0], rectangle(x + 10, y + 2, 98, 0x3e, (0, 0, 0)));
        assert_eq!(v[1], rectangle(x + 108, y + 2, 24, 0x3e, (100, 199, 149)));
        assert_eq!(v[2], rectangle(x + 0x85, y + 2, 16, 0x3e, (0x80, 0, 0)));
        assert!(v.contains(&HudController::Rectangle { x: x + 0x19, y: y + 0x39, width: 13, height: 8, color: (0xff, 0, 0), alpha: 0x80 }));
        assert!(v.contains(&rectangle(x + 0x2d, y + 0x2b, 8, 8, (0xff, 0, 0))));
        assert!(!v.contains(&rectangle(x + 0x3b, y + 0x2b, 8, 8, (0xff, 0, 0))));
        assert!(v.contains(&panel_text(x, y, "3".into(), HudFont::Panel4)));
        assert!(v.contains(&HudController::Sprite { record: 31, x: x + 0x38, y: y + 0x1c }));
    }

    #[test]
    fn panel_2_has_pointers_light_and_glow() {
        let (x, y) = (640 - 184, 480 - 84);
        let v = panel_2(&input(), 640, 480, 0, &size);
        assert!(v.contains(&rectangle(x + 0x99, y + 0x2c, 3, 4, (0xad + 41, 0x1a, 0x1a))));
        assert!(v.iter().any(|c| matches!(c, HudController::Glow { record: 99, color: (127, 0, 0), alpha: 0x80, .. })));
        let lines: Vec<_> = v.iter().filter(|c| matches!(c, HudController::Line { .. })).collect();
        assert_eq!(lines.len(), 2);
        let HudController::Line { from, until, color } = lines[0] else { panic!() };
        assert_eq!((*from, *color), ((x + 0xaf, y + 0x16), (200, 200, 200)));
        let a = (0.125f64 * 0.505 + 0.375) * std::f64::consts::TAU;
        assert_eq!(*until, ((a.cos() * 10.0 + f64::from(x + 0xaf)) as i32, (f64::from(y + 0x16) + a.sin() * 10.0) as i32));
        assert!(v.contains(&panel_text(x + 0xa + 108, y + 0xd, "a".into(), HudFont::Panel5)));
        let mut e = input();
        e.rpm = 4000;
        assert!(!panel_2(&e, 640, 480, 0, &size).iter().any(|c| matches!(c, HudController::Glow { .. })));
    }
}

//
// B/C/D. Times

/// Lap times read from [`crate::laps::Laps`] (unit: steps of the engine, 30/s).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LapHistory {
    /// Time of each finished lap, in order (`[0]` = lap 1 = slot `+0x2544`).
    pub times: Vec<u32>,
    seen_laps: u32,
    seen_steps: u64,
}

impl LapHistory {
    /// Called once per step, after `Laps::run_step`. Records the new laps.
    pub fn observe(&mut self, v: &crate::laps::Laps) {
        let laps = v.progress.lap_started.max(0) as u32;
        if laps < self.seen_laps || v.counted_steps < self.seen_steps {
            // `Laps::restart`: starts again.
            *self = Self::default();
        }
        self.seen_steps = v.counted_steps;
        if laps > self.seen_laps {
            // The 1st crossing (gate 0) only starts the clock: it is not a timed lap.
            if self.seen_laps > 0 {
                // `+0x207c`: the `+0x2078` at the end of the lap.
                self.times.push(v.progress.last_lap.max(0) as u32);
            }
            self.seen_laps = laps;
        }
    }

    /// The previous lap (`DAT_004bd994`): the last one finished.
    pub fn previous_lap(&self) -> Option<u32> {
        self.times.last().copied()
    }
}

/// Splits of the record (`DAT_004bc628/62c`) and those of the current lap (`car+0x2084/0x2088`).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecordSplits {
    /// `DAT_004bc628` (gate 1) and `DAT_004bc62c` (gate 2).
    pub record: [Option<u32>; 2],
    /// `car+0x2084` and `car+0x2088` of the current lap.
    pub lap: [Option<u32>; 2],
}

impl RecordSplits {
    /// Gate `k` (1 or 2) crossed with the lap time. Returns the split of the record at that gate.
    pub fn gate(&mut self, k: usize, time: u32) -> Option<u32> {
        if !(1..=2).contains(&k) || self.lap[k - 1].is_some() {
            return None;
        }
        self.lap[k - 1] = Some(time);
        self.record[k - 1]
    }

    /// Finish line: `time` of the finished lap and the previous record (`bc624`). Returns whether
    /// it is a record.
    pub fn meta(&mut self, time: u32, previous_record: Option<u32>) -> bool {
        let new = previous_record.map_or(true, |r| time < r);
        if new {
            self.record = self.lap;
        }
        self.lap = [None; 2];
        new
    }
}

/// Signed difference `last - reference` (`DAT_004bd994 - DAT_004bc614`). `reference == -1` (no
/// reference) gives `None`.
pub fn difference_with_sign(last: i32, reference: i32) -> Option<i32> {
    if reference == -1 {
        None
    } else {
        Some(last - reference)
    }
}

/// Colour of the icons (`FUN_0041b330/b470`): 1 if `last < reference`, otherwise 0.
pub fn icon_color(last: i32, reference: i32) -> u8 {
    u8::from(last < reference)
}

/// The modes in which gate 1/2 arms the comparison panel (`CarGateHit`): 0, 9 and 10, with an
/// existing record.
pub fn arm_in_gate(mode: i32, has_record: bool) -> bool {
    matches!(mode, 0 | 9 | 10) && has_record
}

/// At the finish line the panel is armed only in mode 0 (in the others `DAT_00a18c58 = 1`).
pub fn arm_in_meta(mode: i32) -> bool {
    mode == 0
}

/// D. Lines of the "last times" panel (`FUN_00406f00` `0x408428..0x408493`): `i` (0,1), drawn if
/// `laps - 2 >= i`.
pub fn last_time_lines(
    laps: u32,
    race_laps: i32,
    times: &[u32],
) -> Vec<(u32, u32)> {
    let finished = i64::from(laps) - 1;
    let rotations = (finished.min(i64::from(race_laps) - 1) - 2).max(0) as usize;
    (0..2u32)
        .filter(|i| laps >= 2 + i)
        .filter_map(|i| times.get(rotations + i as usize).map(|t| (i, *t)))
        .collect()
}

/// Block of the `.rec` that `LoadTrackRecords` (`0x42be80`) reads: `base` (0/1 by the flags
/// `0x6eac28`/`0x6eae10`).
pub fn record_class(base: usize, car_number: u32) -> Option<usize> {
    let extra = match car_number {
        0..=30 => 0,
        31..=60 => 2,
        61..=90 => 4,
        _ => return None,
    };
    Some(base + extra)
}

#[cfg(test)]
mod record_class_test {
    use super::*;
    #[test]
    fn block_exits_from_car_number() {
        assert_eq!(record_class(1, 30), Some(1));
        assert_eq!(record_class(1, 31), Some(3));
        assert_eq!(record_class(0, 61), Some(4));
        assert_eq!(record_class(1, 91), None);
    }

    #[test]
    fn base_exits_from_pits_and_from_mode_le_mans() {
        let mut j = lm24_engine::frontend::Game::default();
        j.session_kind = 0;
        for (players, mode, base) in [(0, 0, 0), (1, 0, 0), (1, 1, 1), (0, 1, 0)] {
            j.players = players;
            j.mode_le_mans = mode;
            j.fields.e54 = 77;
            assert_eq!(j.record_base(), base);
        }
        j.session_kind = 5;
        j.fields.e54 = 77;
        j.mode_le_mans = 1;
        assert_eq!(j.record_base(), 1);
        j.mode_le_mans = 0;
        assert_eq!(j.record_base(), 0);
    }
}

/// Defaults of Practice for `DAT_004bc624/628/62c` (`FUN_00425b50`): 2:00 / 0:45 / 1:15.
pub const PRACTICE_OMISSO_RECORD: (u32, [u32; 2]) = (0xe10, [0x546, 0x8ca]);

/// `DAT_004bc624` (lap record) and `DAT_004bc628/62c` (its splits) at the start, from the values
/// left by the previous race, the `.rec` and the session type.
pub fn record_in_start(
    mode: i32,
    block: Option<&lm24_data::rec::RecordBlock>,
    pole: Option<(i32, Option<[Option<i32>; 2]>)>,
    previous: [i32; 3],
) -> [i32; 3] {
    let mut r = previous;
    match mode {
        0 => {
            let (v, [a, b]) = PRACTICE_OMISSO_RECORD;
            r = [v as i32, a as i32, b as i32];
        }
        9..=11 => {
            r = [-1; 3];
            if let Some((p, partial)) = pole {
                r[0] = p;
                for (k, v) in partial.unwrap_or_default().into_iter().enumerate() {
                    if let Some(v) = v {
                        r[1 + k] = v;
                    }
                }
            }
        }
        _ => {}
    }
    if let Some(b) = block.filter(|_| (0..=5).contains(&mode)) {
        r = [b.times[0] as i32, b.extra[0] as i32, b.extra[1] as i32];
    }
    r
}

/// A raw time of the game (`-1` = no time) as the HUD keeps it.
pub fn time_or_nothing(v: i32) -> Option<u32> {
    u32::try_from(v).ok()
}

#[cfg(test)]
mod record_test_in_start {
    use super::*;

    #[test]
    fn rec_overlaps_practice_defaults() {
        let mut b = lm24_data::rec::parse_track(&[0u8; 768]).unwrap();
        b[1].times[0] = 2164;
        b[1].extra = [800, 1400];
        assert_eq!(record_in_start(0, b.get(1), None, [0; 3]), [2164, 800, 1400]);
        assert_eq!(record_in_start(0, None, None, [7; 3]), [0xe10, 0x546, 0x8ca]);
    }

    #[test]
    fn without_writer_stays_from_previous_session() {
        let b = lm24_data::rec::parse_track(&[0u8; 768]).unwrap();
        assert_eq!(record_in_start(1, None, None, [5, 6, 7]), [5, 6, 7]);
        assert_eq!(record_in_start(6, b.get(1), None, [5, 6, 7]), [5, 6, 7]);
        assert_eq!(record_in_start(8, None, None, [0; 3]), [0; 3]);
    }

    #[test]
    fn the_9_10_11_use_qualifying_pole() {
        let b = lm24_data::rec::parse_track(&[0u8; 768]).unwrap();
        let pole = Some((2200, Some([Some(800), None])));
        assert_eq!(record_in_start(9, b.get(1), pole, [5, 6, 7]), [2200, 800, -1]);
        assert_eq!(record_in_start(11, None, None, [5, 6, 7]), [-1; 3]);
        assert_eq!(time_or_nothing(-1), None);
        assert_eq!(time_or_nothing(2200), Some(2200));
    }
}

//
// C/D. Geometry of the left and right panels (`FUN_00406f00`, Practice).

/// Labels of the panels in the 6 languages, in the order of `language` (EN, FR, DE, ES, IT, PT).
pub const LAP_LABEL_RECORD: [&str; 6] = [
    "LAP RECORD",
    "RECORD",
    "RUNDENREKORD",
    "RÉCORD DE VUELTA",
    "RECORD GIRO",
    "RECORDE DA VOLTA",
]; // 0x70ba10 ← 0x4a1eb4
pub const BEST_LABEL: [&str; 6] = [
    "BEST", "MEILLEUR", "BESTZEIT", "MEJOR", "MIGLIORE", "MELHOR",
]; // 0x708d10 ← 0x4a1c34
pub const LAST_LABEL_TIMES: [&str; 6] = [
    "LAST TIMES",
    "DERNIERS TEMPS",
    "LETZTE ZEITEN",
    "ÚLTIMOS TIEMPOS",
    "ULTIMI TEMPI",
    "ÚLTIMOS TEMPOS",
]; // 0x70bd10 ← 0x4a1f04

/// Arrival banner (`FUN_0041b5b0`), literals `#EN|FR|DE|ES|IT|PT` of `lemans.exe`.
pub const WINNER_TEXT: [&str; 6] = [
    "WINNER",
    "VAINQUEUR",
    "GEWINNER",
    "GANADOR",
    "VINCITORE",
    "VENCEDOR",
]; // 0x70f310 ← 0x4a1d10
pub const RETIRED_TEXT: [&str; 6] = [
    "RETIRED",
    "ABANDON DU PILOTE",
    "AUSGESCHIEDEN",
    "RETIRADO",
    "RITIRATO",
    "RETIROU-SE",
]; // 0x70da10 ← 0x4a1d48
pub const END_TEXT_QUALIFYING: [&str; 6] = [
    "END OF QUALIFYING",
    "FIN DES QUALIFICATIONS",
    "ENDE DER QUALIFIKATION",
    "FIN DEL ELIMINATORIO",
    "FINE QUALIFIC.",
    "FIM DA QUALIFICAÇÃO",
]; // 0x70a410 ← 0x4a1d90

/// The label of `table` in `language` (0..5; anything else falls back to EN).
pub fn label(table: &'static [&'static str; 6], language: u8) -> &'static str {
    table[(language as usize).min(5)]
}

/// Rectangle `g_dwGfxTile(x, y, w, h)` in pixels of the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelTile {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Position of a text (label or value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PosText {
    pub x: i32,
    pub y: i32,
}

/// A line of the left panel: tile, position of the label and of the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeftPanelLine {
    pub tile: PanelTile,
    pub label: PosText,
    pub value: PosText,
}

/// Left panel: "lap record" (`DAT_004bc624`) and "best" (`DAT_004bc630`).
pub fn left_panel() -> [LeftPanelLine; 2] {
    [
        LeftPanelLine {
            tile: PanelTile {
                x: 0,
                y: 0x46,
                w: 0xb5,
                h: 0xb,
            },
            label: PosText { x: 0x5a, y: 0x44 },
            value: PosText { x: 0x91, y: 0x4a },
        },
        LeftPanelLine {
            tile: PanelTile {
                x: 0,
                y: 0x69,
                w: 0xb5,
                h: 0xb,
            },
            label: PosText { x: 0x5a, y: 0x67 },
            value: PosText { x: 0x91, y: 0x6d },
        },
    ]
}

/// A line of the right panel, "last times".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RightPanelLine {
    /// Index `i` (0 or 1); the value is the slot `+0x2544 + i*4`.
    pub i: u32,
    /// Corner of the tile `(W-0xb4, 0x46)`, `0xb5 x 0xb`, the same for both lines.
    pub tile: PosText,
    /// Label centred at `W-0x5a`, fixed `y = 0x44`.
    pub label: PosText,
    /// Value right aligned at `(W-0xf, 0x4a + 0x11*i)`: only the value goes down.
    pub value: PosText,
}

/// Lines of the right panel for a window of width `w` and `laps` (`+0x253c`).
pub fn right_panel(w: i32, laps: u32) -> Vec<RightPanelLine> {
    (0..2u32)
        .filter(|i| laps >= 2 + i)
        .map(|i| {
            let d = 0x11 * i as i32;
            RightPanelLine {
                i,
                tile: PosText {
                    x: w - 0xb4,
                    y: 0x46,
                },
                label: PosText {
                    x: w - 0x5a,
                    y: 0x44,
                },
                value: PosText {
                    x: w - 0xf,
                    y: 0x4a + d,
                },
            }
        })
        .collect()
}

//
// B. Fonts of the .trk, timer, split and arrows (`FUN_0041b8b0`, `FUN_0041b330/b470`).

pub const WHITE: (u8, u8, u8) = (0xff, 0xff, 0xff);

/// The fonts of the `.trk` used by the HUD: `DAT_006f57d0[n]` -> `0x6fb734, 738, 73c, 74c, 740,
/// 744, 748`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HudFont {
    /// `DAT_006fb734` (table 0): the arrows `<` `>`.
    Arrows,
    /// `DAT_006fb738` (table 1): timer.
    Stopwatch,
    /// `DAT_006fb73c` (table 2): split / difference.
    Split,
    /// `DAT_006fb748` (table 6): gear and speed (digits `'A' + d`).
    Panel,
    /// `DAT_006fb74c` (table 3, `FUN_00420940` `0x4209c1`): the labels of the Practice panels.
    Label,
    /// `DAT_006fb740` (table 4): the gear and the speed of panel 1 (`FUN_00418400`).
    Panel4,
    /// `DAT_006fb744` (table 5): the gear, the speed and the "a" of the limiter of panel 2
    /// (`FUN_00418bd0`).
    Panel5,
}

impl HudFont {
    /// The index of the table in the `.trk` (`TrkFile::light_block`).
    pub fn table(self) -> usize {
        match self {
            HudFont::Arrows => 0,
            HudFont::Stopwatch => 1,
            HudFont::Split => 2,
            HudFont::Panel => 6,
            HudFont::Label => 3,
            HudFont::Panel4 => 4,
            HudFont::Panel5 => 5,
        }
    }
}

/// Alignment of `FUN_0041a060`: 0 left, 1 right (`x - width`), 2 centre (`(2x - width)/2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Center,
}

/// The 1st `x` of a text of width `width` with the point `x` and the alignment `a`.
pub fn x_aligned(x: i32, width: i32, a: Align) -> i32 {
    match a {
        Align::Left => x,
        Align::Right => x - width,
        Align::Center => (2 * x - width) / 2,
    }
}

/// A glyph of a table of the `.trk` (record of 24 B, `FUN_0048f1a0`): `+0` `i16` texture page, then
/// the size and the uv.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrkGlyph {
    pub page: i16,
    pub width: u8,
    pub height: u8,
    pub uv: [f32; 4],
}

impl TrkGlyph {
    /// The glyph of character `c` in the block; `None` if there is no record or it is empty (width
    /// 0).
    pub fn from_block(block: &[u8], c: u8) -> Option<Self> {
        let i = usize::from(c.checked_sub(0x20)?) * 0x18;
        let b = block.get(i..i + 0x18)?;
        let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let g = Self {
            page: i16::from_le_bytes([b[0], b[1]]),
            width: b[4],
            height: b[5],
            uv: [f(8), f(0xc), f(0x10), f(0x14)],
        };
        (g.width != 0 && g.height != 0).then_some(g)
    }

    /// The index in the `.tex` of the track (`page - 99`; pages < 99 belong to the DLL -> `None`).
    pub fn index_in_tex(&self) -> Option<usize> {
        usize::try_from(i32::from(self.page) - i32::from(TEX_ID_BASE)).ok()
    }
}

/// Spacing between glyphs (`FUN_0048ee70`: advance = width + spacing). 1 in every call of the HUD.
pub const SPACING: i32 = 1;
/// Advance of a character without a glyph: `spacing + 6`.
pub const ADVANCE_WITHOUT_EXTRA_GLYPH: i32 = 6;

/// Lays out a text with the given spacing: the 4th argument of `FUN_0048ee70`.
pub fn compose_text_with(block: &[u8], text: &str, spacing: i32) -> (Vec<(i32, TrkGlyph)>, i32) {
    let mut x = 0;
    let mut v = Vec::new();
    for ch in text.chars() {
        let c = u32::from(ch).min(255) as u8;
        match TrkGlyph::from_block(block, c) {
            Some(g) => {
                v.push((x, g));
                x += i32::from(g.width) + spacing;
            }
            None => x += spacing + ADVANCE_WITHOUT_EXTRA_GLYPH,
        }
    }
    (v, x)
}

/// Which split is shown (`FUN_0041b8b0`, normal mode) by the flags `+0x208c/d/e` of the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    /// No gate passed: split 1 of the record (`DAT_004bc628`).
    Inter1,
    /// `+0x208d` and not `+0x208e`: split 2 of the record (`DAT_004bc62c`).
    Inter2,
    /// `+0x208e`: the lap record (`DAT_004bc624`).
    Arrival,
}

/// Choice of the split by the flags `[+0x208c, +0x208d, +0x208e]`; `None` = only `+0x208c` (nothing
/// is drawn).
pub fn choose_split(flags: [bool; 3]) -> Option<Split> {
    match flags {
        [false, false, false] => Some(Split::Inter1),
        [_, _, true] => Some(Split::Arrival),
        [_, true, false] => Some(Split::Inter2),
        [true, false, false] => None,
    }
}

/// Labels of the splits (`FUN_00463600`): literals `0x4a1cd0` (split 1), `0x4a1c90` (split 2).
pub const INTER_LABEL_1: [&str; 6] = [
    "SPLIT 1",
    "INTER 1",
    "SPLITZEIT 1",
    "PARCIAL 1",
    "PARZIALE 1",
    "INTERMED. 1",
];
pub const INTER_LABEL_2: [&str; 6] = [
    "SPLIT 2",
    "INTER 2",
    "SPLITZEIT 2",
    "PARCIAL 2",
    "PARZIALE 2",
    " INTERMED. 2",
];
pub const ARRIVEE_LABEL: [&str; 6] = ["FINISH", "ARRIVEE", "ENDZEIT", "META", "ARRIVO", "CHEGADA"];
/// Label of the lap time (`DAT_0070e910`), by language EN|FR|DE|ES|IT|PT.
pub const TIME_LABEL: [&str; 6] = ["TIME", "TEMPS", "ZEIT", "TIEMPO", "TEMPO", "TEMPO"];

impl Split {
    pub fn label_table(self) -> &'static [&'static str; 6] {
        match self {
            Split::Inter1 => &INTER_LABEL_1,
            Split::Inter2 => &INTER_LABEL_2,
            Split::Arrival => &ARRIVEE_LABEL,
        }
    }
}

/// `FUN_0041a060` ([`time_41a060`]) with `None` = no value (< 0). `track_6eac30` is `DAT_006eac30`.
pub fn time_text(t: Option<u32>, track_6eac30: i32) -> String {
    time_41a060(t.map_or(-1, |v| v as i32), track_6eac30)
}

/// `FUN_0041a2a0` ([`difference_41a2a0`]) with `None` = no value (the `-1` of the original).
pub fn difference_text(d: Option<i32>, track_6eac30: i32) -> String {
    difference_41a2a0(d.unwrap_or(-1), track_6eac30)
}

/// `FUN_00494cd0` of `v * 1.9f` on track 7 (`0x41a2cc..0x41a2ea`, the same as in `FUN_0041a060`).
fn in_track(v: i32, track_6eac30: i32) -> i32 {
    let mut p = track_6eac30;
    while p > 10 {
        p -= 10;
    }
    if p == 7 {
        let f = f64::from(crate::pit_menu_layout::TIME_FACTOR_IN_LE_MANS);
        crate::qualifying::floor_494cd0(f64::from(v) * f).unwrap_or(v)
    } else {
        v
    }
}

/// The hundredths (`v*100*0x88888889 >> 36`) and the digits `M:SS.cc`.
fn digits(c: i32) -> String {
    let s = c >> 31;
    let a = u64::from((c ^ s) as u32);
    let d = |m: u64, k: u32, r: i32| {
        let v = (((a * m) >> k) as u32 as i32 ^ s) % r;
        char::from((v + ((v >> 31) & r) + 0x30) as u8)
    };
    let u = {
        let v = c % 10;
        char::from((v + ((v >> 31) & 10) + 0x30) as u8)
    };
    [
        d(0x0576_19f1, 0x27, 10),
        ':',
        d(0x1062_4dd3, 0x26, 6),
        d(0x51eb_851f, 0x25, 10),
        '.',
        d(0x6666_6667, 0x22, 10),
        u,
    ]
    .iter()
    .collect()
}

fn hundredths(v: i32) -> i32 {
    let x = v.wrapping_mul(100);
    let s = x >> 31;
    (((u64::from((x ^ s) as u32) * 0x8888_8889) >> 36) as i32) ^ s
}

/// `FUN_0041a060`: the time `M:SS.cc` (with the tens of minutes from 60000 hundredths on).
pub fn time_41a060(v: i32, track_6eac30: i32) -> String {
    let v = in_track(v, track_6eac30);
    if v < 0 {
        return "-:--.--".to_string();
    }
    let c = hundredths(v);
    let mut t = String::new();
    if c > 59999 {
        let r = (((u64::from(c as u32) * 0x45e7_b273) >> 0x2e) as i32) % 10;
        t.push(char::from((r + ((r >> 31) & 10) + 0x30) as u8));
    }
    t.push_str(&digits(c));
    t
}

/// `FUN_0041a2a0`: the signed difference; "-:--.--" only with `v == -1`; `-` with a negative value.
pub fn difference_41a2a0(v: i32, track_6eac30: i32) -> String {
    let v = in_track(v, track_6eac30);
    if v == -1 {
        return "-:--.--".to_string();
    }
    let mut c = hundredths(v);
    let mut t = String::new();
    if c < 0 {
        t.push('-');
        c = (c ^ (c >> 31)) - (c >> 31);
    } else if c < 60000 {
        t.push('+');
    } else {
        t.push('+');
        let r = (((u64::from(c as u32) * 0x45e7_b273) >> 0x2e) as i32) % 10;
        t.push(char::from((r + ((r >> 31) & 10) + 0x30) as u8));
    }
    t.push_str(&digits(c));
    t
}

/// Alpha per glyph of the arrows (`FUN_0041b330/b470`).
pub const ARROW_ALPHA: [u8; 6] = [0xfc, 0xd2, 0xa8, 0x7e, 0x54, 0x2a];
/// Colour of the arrows: 1st argument 0 -> orange, 1 -> green.
pub const ORANGE_ARROW: (u8, u8, u8) = (0xff, 0x80, 0x00);
pub const GREEN_ARROW: (u8, u8, u8) = (0x20, 0xff, 0x20);

/// The 6 arrows. `right == false` -> `<` (`FUN_0041b330`), `true` -> `>` (`FUN_0041b470`, alpha
/// order reversed).
pub fn arrows(x: i32, y: i32, right: bool, green: bool, phase: usize) -> Vec<HudController> {
    (0..6usize)
        .map(|i| {
            let k = if right { 5 - (i + 6 - phase % 6) % 6 } else { (phase + i) % 6 };
            HudController::Text {
                x: x + 16 * i as i32,
                y: y - 3,
                text: if right { ">" } else { "<" }.to_string(),
                font: HudFont::Arrows,
                alignment: Align::Left,
                color: if green { GREEN_ARROW } else { ORANGE_ARROW },
                alpha: ARROW_ALPHA[k],
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// C. O HUD do Time Attack (`DAT_006ea98c == 1`, `FUN_00406f00` `0x407bd9..0x407edb`)
// ---------------------------------------------------------------------------

/// `0x4a15c4` -> `0x709d10` (`Lang` `0x463b31`): the bonus of a gate.
pub const CHECKPOINT_TEXT: &str =
    "#CHECKPOINT|POINT DE CONTROLE|CHECKPOINT|CONTROL|CONTROLLO TEMPO|PONTO DE CONTROLO";
/// `0x4a1bf4` -> `0x70b810` (`0x4638d8`): the notice with less than 6 s.
pub const HURRY_TEXT: &str = "#HURRY|DEPECHEZ-VOUS|SCHNELLER|\u{a1}DE PRISA!|AFFRETTATI!|DEPRESSA";
/// `0x4a1f98` -> `0x70cd10` (`0x463786`): the label of the position (`FUN_0041afe0`).
pub const POSITION_TEXT: &str =
    "#POSITION|POSITION|POSITION|POSICI\u{d3}N|POSIZIONE|POSI\u{c7}\u{c3}O";
/// `0x4a1fd0` -> `0x70bc10` (`0x46376c`): the label of the laps (`FUN_0041adc0`).
pub const LAP_TEXT: &str = "#LAP|TOUR|RUNDE|VUELTA|GIRO|VOLTA";
/// `0x49a648/644/640/63c`: the suffixes of the position (only with `DAT_006c9fc8 == 0`, English).
pub const POSITION_SUFFIXES: [&str; 4] = ["ST", "ND", "RD", "TH"];
/// The orange of the numbers (`FUN_0048ee70(.., -1, -0x38, 0)`).
pub const NUMBER_ORANGE: (u8, u8, u8) = (0xff, 0xc8, 0x00);

/// What the HUD of Time Attack reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeAttackInput {
    /// `DAT_006c1aa0`: the clock (steps of 30 Hz).
    pub clock_6c1aa0: i32,
    /// `DAT_009fd6d4`: the time of the bonus notice (`0x60` in `CarGateHit`).
    pub bonus_9fd6d4: i32,
    /// `*(DAT_004bc634 + 0x2558)`: the position of the camera car (the player).
    pub position_2558: i32,
    /// `*(DAT_004bc634 + 0x253c)`: the lap started.
    pub lap_253c: i32,
    /// `DAT_004bd96c`: the laps of the event.
    pub laps_4bd96c: i32,
    /// `DAT_006c9fc8`: the language (0 = English).
    pub language: u8,
    /// The phase of the animated arrows (`DAT_004b06b4`; the same sum as in [`stopwatch`]).
    pub arrow_phase: usize,
}

/// The pieces of the HUD of Time Attack: `(before, after)` the car panel (`FUN_00419ec0`), in the
/// order of the original.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TimeAttackHud {
    pub before: Vec<HudController>,
    pub after: Vec<HudController>,
    /// The `com_Play` of `0x407e66` in this frame ([`N5_SECONDS_LINE`] with the clock at 500
    /// hundredths).
    pub line: Option<u32>,
}

/// The line of the clock at 5.00 s (`0x407e5e..0x407e68`: `CMP EBX, 0x1f4` / `PUSH 0x5e` / `CALL
/// [0x4b20bc]`).
pub const N5_SECONDS_LINE: u32 = 0x5e;

/// `|x*100|*0x88888889 >> 36` (`0x407d8e..0x407db1`): the clock in hundredths.
pub fn clock_hundredths(t: i32) -> i32 {
    let x = t.wrapping_mul(100);
    let s = x >> 31;
    let m = ((u64::from((x ^ s) as u32) * 0x8888_8889) >> 36) as i32;
    m ^ s
}

/// The two digits of the clock (`0x407db3..0x407e16`): the tens and the units of the seconds.
pub fn clock_text(c: i32) -> String {
    let edi = c >> 31;
    let a = (edi ^ c) as u32;
    let digit = |q: i32| {
        let r = (q ^ edi) % 10;
        char::from((r + ((r >> 31) & 10) + 0x30) as u8)
    };
    let tens = ((u64::from(a) * 0x1062_4dd3) >> 38) as i32;
    let units = ((u64::from(a) * 0x51eb_851f) >> 37) as i32;
    [digit(tens), digit(units)].iter().collect()
}

/// The suffix of the position (`FUN_0041afe0`): 1/21/31/41 "ST", 2/22/32/42 "ND", 3/23/33/43 "RD".
pub fn position_suffix(p: i32) -> &'static str {
    match p {
        1 | 0x15 | 0x1f | 0x29 => POSITION_SUFFIXES[0],
        2 | 0x16 | 0x20 | 0x2a => POSITION_SUFFIXES[1],
        3 | 0x17 | 0x21 | 0x2b => POSITION_SUFFIXES[2],
        _ => POSITION_SUFFIXES[3],
    }
}

pub fn in_hud_language(text: &str, language: u8) -> String {
    crate::pause_menu::language_section(text, language).replace('#', "")
}

/// The position and the laps of types 1, 2 and 7 (`FUN_0041afe0(10, 0x14)` and `FUN_0041adc0(w -
/// 0x8c, 0x10)`).
pub fn position_and_laps(
    position_2558: i32,
    lap_253c: i32,
    laps_4bd96c: i32,
    language: u8,
    w: i32,
    width: &dyn Fn(HudFont, &str) -> i32,
) -> Vec<HudController> {
    let text = |x, y, text: String, font, color| HudController::Text {
        x,
        y,
        text,
        font,
        alignment: Align::Left,
        color,
        alpha: 0xff,
    };
    let mut cmds = Vec::new();
    // The position (`FUN_0041afe0(10, 0x14)`).
    let p = position_2558.to_string();
    let wp = width(HudFont::Arrows, &p);
    cmds.push(text(10, 0x14, p, HudFont::Arrows, NUMBER_ORANGE));
    if language == 0 {
        let s = position_suffix(position_2558).to_string();
        cmds.push(text(10 + 2 + wp, 0x14, s, HudFont::Split, HUD_WHITE));
    }
    cmds.push(text(
        13,
        0x14 - 8,
        in_hud_language(POSITION_TEXT, language),
        HudFont::Label,
        HUD_WHITE,
    ));
    // The laps (`FUN_0041adc0(w - 0x8c, 0x10)`; the 1st argument is not used).
    if lap_253c > 0 {
        let v = lap_253c.min(laps_4bd96c);
        let label = in_hud_language(LAP_TEXT, language);
        let i1 = width(HudFont::Split, &label);
        let i2 = width(HudFont::Arrows, &v.to_string());
        let i3 = width(HudFont::Stopwatch, "/");
        let i4 = width(HudFont::Stopwatch, &laps_4bd96c.to_string());
        let x0 = w - i4 - i1 - i2 - i3 - 10;
        let y0 = 0x10 - 3;
        cmds.push(text(x0, y0, label, HudFont::Split, HUD_WHITE));
        let x1 = x0 + 4 + i1;
        cmds.push(text(x1, y0, v.to_string(), HudFont::Arrows, NUMBER_ORANGE));
        let x2 = x1 + 2 + i2;
        cmds.push(text(x2, 0x10 - 8, "/".into(), HudFont::Stopwatch, NUMBER_ORANGE));
        cmds.push(text(
            x2 + 2 + i3,
            0x10 - 8,
            laps_4bd96c.to_string(),
            HudFont::Stopwatch,
            NUMBER_ORANGE,
        ));
    }
    cmds
}

/// `0x4a1f5c` → `0x70bb10` (`FUN_00463600` `0x4637a0`): «LAP TIME» (o Challenge).
pub const LAP_LABEL_TIME: &str = "#LAP TIME|TEMPS|RUNDENZEIT|TIEMPO|TEMPO GIRO|TEMPO DA VOLTA";
/// `0x4a1e70` → `0x70ea10` (`0x4637ee`): «TOTAL TIME» (o Challenge).
pub const TOTAL_TIME_LABEL: &str =
    "#TOTAL TIME|TOTAL|GESAMTZEIT|TIEMPO TOTAL|TEMPO TOTALE|TEMPO TOTAL";

/// The three panels of the Challenge (`FUN_00406f00` `0x407a5f..0x407bc4`, the same as in
/// Practice).
pub fn challenge_panels(
    time_bd40: i32,
    dat_4bcc40: i32,
    clock_2540: i32,
    language: u8,
    track_6eac30: i32,
) -> Vec<HudController> {
    let mut v = Vec::new();
    let labels = [
        in_hud_language(LAP_LABEL_TIME, language),
        label(&LAP_LABEL_RECORD, language).to_string(),
        in_hud_language(TOTAL_TIME_LABEL, language),
    ];
    for ((y, r), t) in [0x46, 0x69, 0x8c].into_iter().zip(labels).zip([time_bd40, dat_4bcc40, clock_2540]) {
        v.push(HudController::Rectangle { x: 0, y, width: 0xb5, height: 0xb, color: (0, 0, 0x40), alpha: 0xff });
        v.push(HudController::Text {
            x: 0x5a,
            y: y - 2,
            text: r,
            font: HudFont::Label,
            alignment: Align::Center,
            color: HUD_WHITE,
            alpha: 0xff,
        });
        v.push(HudController::Text {
            x: 0x91,
            y: y + 4,
            text: time_41a060(t, track_6eac30),
            font: HudFont::Stopwatch,
            alignment: Align::Right,
            color: HUD_WHITE,
            alpha: 0xff,
        });
    }
    v
}

/// The type 1 branch of `FUN_00406f00` (`0x407c44..0x407edb`).
pub fn time_attack_hud(
    e: &TimeAttackInput,
    cx: i32,
    w: i32,
    width: &dyn Fn(HudFont, &str) -> i32,
) -> TimeAttackHud {
    let text = |x, y, text: String, font, color| HudController::Text {
        x,
        y,
        text,
        font,
        alignment: Align::Left,
        color,
        alpha: 0xff,
    };
    let mut before = Vec::new();
    // The bonus (`0x407c80..0x407d5d`): with `9fd6d4 > 0` the CHECKPOINT blinks (`% 20 < 10`).
    let animate = e.bonus_9fd6d4 > 0;
    if animate {
        let r = e.bonus_9fd6d4 % 20;
        if r + ((r >> 31) & 0x14) < 10 {
            let t = in_hud_language(CHECKPOINT_TEXT, e.language);
            let x = cx - (width(HudFont::Stopwatch, &t) >> 1);
            before.push(text(x, 0xc3, t, HudFont::Stopwatch, (0xff, 0xff, 0)));
        }
    }
    let phase = if animate { e.arrow_phase } else { 0 };
    before.extend(arrows(cx + 0x32, 0xd, false, false, phase));
    before.extend(arrows(cx - 0x9b, 0xd, true, false, phase));
    before.extend(position_and_laps(e.position_2558, e.lap_253c, e.laps_4bd96c, e.language, w, width));
    // The clock (`0x407d82..0x407edb`), after the car panel.
    let mut after = Vec::new();
    let c = clock_hundredths(e.clock_6c1aa0);
    let t = clock_text(c);
    let x = (w - width(HudFont::Arrows, &t)) >> 1;
    let mut line = None;
    if c < 600 {
        after.push(text(x, 10, t, HudFont::Arrows, (0xff, 0, 0)));
        let r = c % 20;
        if r + ((r >> 31) & 0x14) < 10 && c != 0 {
            after.push(HudController::Text {
                x: cx,
                y: 0x73,
                text: in_hud_language(HURRY_TEXT, e.language),
                font: HudFont::Stopwatch,
                alignment: Align::Center,
                color: (0xff, 0, 0),
                alpha: 0xff,
            });
        }
        if c == 0x1f4 {
            line = Some(N5_SECONDS_LINE);
        }
    } else {
        after.push(text(x, 10, t, HudFont::Arrows, HUD_WHITE));
    }
    TimeAttackHud {
        before,
        after,
        line,
    }
}

/// `0x4a1b8c` -> `0x70cc10` (`FUN_00463600` `0x46390c`): the label of the position of the 24 Hours
/// (`FUN_0041bbf0`).
pub const POS_TEXT: &str = "#POS|POS|PLATZ|POS|POS|POS";
/// `0x4a1794` -> `0x70c010` (`0x463a7b`): the label of the remaining time (`FUN_0041d5e0`).
pub const LEFT_TEXT: &str = "#LEFT|RESTE|RESTZEIT|QUEDA|RIMASTO|RESTANTE";
/// `0x4a1914` -> `0x70c410` (`0x4639f6`): the title of the fastest lap (`FUN_0041a510`).
pub const NEW_TEXT_FASTEST_LAP: &str = "#NEW FASTEST LAP|MEILLEUR TEMPS AU TOUR|SCHNELLSTE RUNDE|\
MEJOR TIEMPO DE VUELTA|GIRO PI\u{d9} VELOCE|VOLTA MAIS R\u{c1}PIDA";
/// The colour of the labels of the 24 Hours boxes (`FUN_0048ee70(.., -1, 0x32, 0)`) and of the left
/// end of the line.
pub const BOX_ORANGE: (u8, u8, u8) = (0xff, 0x32, 0x00);

/// The box of the 24 Hours (`FUN_0041bb40(x, y)`): `SetAlpha(1, 0xc8)`, `Tile(x, y, 200, 0x11, 0,
/// 0, 0)` and the lines.
pub fn n24_hours_box(x: i32, y: i32) -> [HudController; 2] {
    [
        HudController::Rectangle {
            x,
            y,
            width: 200,
            height: 0x11,
            color: (0, 0, 0),
            alpha: 0xc8,
        },
        HudController::Gradient {
            x,
            y: y + 0x11,
            width: 200,
            left: BOX_ORANGE,
            right: (0, 0, 0),
        },
    ]
}

/// The suffix of `FUN_0041bbf0`: the formats `0x49a604` "%dST" (1/21/31/41), `0x49a5fc` "%dND"
/// (2/22/32/42) and the others.
pub fn n24_hours_position_text(p: i32) -> String {
    format!("{p}{}", position_suffix(p))
}

/// The remaining time (`FUN_0041d5e0` `0x41d6da..0x41d7b0`), never below zero.
pub fn time_text_that_lack(limit_4bdb20: i32, count_4bcf64: i32) -> String {
    let d = limit_4bdb20.wrapping_sub(count_4bcf64);
    if d < 0 {
        return "-:--.--".to_string();
    }
    let u = ((u64::from(d as u32) * 0x8888_8889) >> 0x24) as u32;
    let q = |c: u64, s: u32| ((u64::from(u) * c) >> s) as u32;
    let digit = |v: u32| char::from((v as u8).wrapping_add(b'0'));
    [
        digit(q(0x7482_296b, 0x2e)),
        digit(q(0x91a2_b3c5, 0x2b) % 10),
        ':',
        digit(q(0x1b4e_81b5, 0x26) % 6),
        digit(q(0x8888_8889, 0x25) % 10),
        ':',
        digit(q(0x6666_6667, 0x22) % 6),
        digit(u % 10),
    ]
    .iter()
    .collect()
}

/// `0x4a17c0` -> `0x70eb10` (`FUN_00463600` `0x463a61`): the label of the total time (types 3/4).
pub const TOTAL_TEXT: &str = "#TOTAL|TOTAL|GESAMT|TOTAL|TOTALE|TOTAL";
/// `0x4a1750` -> `0x70cb10` (`0x463aaf`): the label of the pole (types 10/11).
pub const POLE_TEXT: &str = "#POLE|POLE|POLE|POLE|POLE|POLE";
/// O sprite do `FUN_00403860` (`0x6f5528 = 0x6f43d0 + 111·0x28`) e o do `FUN_00403090` (110).
pub const SPRITE_403860: usize = 111;
pub const SPRITE_403090: usize = 110;

/// What the boxes of the HUD (`FUN_0041bb40` and the others) read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxInput {
    /// `DAT_006ea98c`: the session type (3, 4, 5, 9, 10 or 11).
    pub kind_6ea98c: i32,
    /// `*(DAT_004bc634 + 0x2558)`: the position of the camera car.
    pub position_2558: i32,
    /// `*(DAT_004bc634 + 0x253c)`: the lap started.
    pub lap_253c: i32,
    /// `DAT_004bd96c`: the laps of the event.
    pub laps_4bd96c: i32,
    /// The time of `FUN_0041bd40`: 0 with `+0x253c < 1`, `+0x2540 + 253c*4` up to 3, `+0x254c`
    /// after that.
    pub time_bd40: i32,
    /// `*(DAT_004bc634 + 0x2540)`: the race clock of the car (the TOTAL of types 3/4).
    pub clock_2540: i32,
    /// `*(DAT_004bd988 + 0x24f0)`: the best time of the player (the BEST of types 9/10/11).
    pub best_24f0: i32,
    /// `DAT_004bc624`: the track record (the POLE of types 10/11).
    pub record_4bc624: i32,
    /// `DAT_004bdb20`: the length of the event (frames).
    pub limit_4bdb20: i32,
    /// `DAT_004bcf64`: the frames of the event.
    pub count_4bcf64: i32,
    /// `DAT_006c9fc8`: the language.
    pub language: u8,
    /// `DAT_006eac30`: the track (for `FUN_0041a060`).
    pub track_6eac30: i32,
    /// `DAT_006c9f98`: the width of the screen.
    pub w: i32,
}

/// "%d/%d" (`0x49a13c`) with `+0x253c` and the laps; never more than the laps of the event.
pub fn lap_text(lap_253c: i32, laps_4bd96c: i32) -> String {
    let v = if laps_4bd96c < lap_253c { laps_4bd96c } else { lap_253c };
    format!("{v}/{laps_4bd96c}")
}

/// The HUD of opening 1 (`FUN_00406f00` `0x406f23..0x407007`, with `4a92c5` on and `4a939c == 1`):
/// the position, the icon and the name of the car that the camera shows.
pub fn opening_1_hud(w: i32, position_2558: i32, name_5f8: &str, nn_5b4: i32) -> Vec<HudController> {
    let text = |x, y, text: String, font, color| HudController::Text {
        x,
        y,
        text,
        font,
        alignment: Align::Left,
        color,
        alpha: 0xff,
    };
    vec![
        HudController::Rectangle { x: 0, y: 0, width: w, height: 0x3c, color: (0, 0, 0), alpha: 0xc8 },
        text(10, 8, position_2558.to_string(), HudFont::Arrows, NUMBER_ORANGE),
        text(0x6e, 0xc, name_5f8.to_string(), HudFont::Stopwatch, HUD_WHITE),
        HudController::Icon { nn: nn_5b4, x: w - 0x86, y: 10 },
    ]
}

#[cfg(test)]
mod opening_1_tests {
    use super::*;

    #[test]
    fn opening_hud_has_strip_position_name_and_icon() {
        let v = opening_1_hud(640, 3, "PANOZ", 2);
        assert_eq!(v[0], HudController::Rectangle { x: 0, y: 0, width: 640, height: 0x3c, color: (0, 0, 0), alpha: 0xc8 });
        assert!(matches!(&v[1], HudController::Text { x: 10, y: 8, text, font: HudFont::Arrows, color: (0xff, 0xc8, 0), alpha: 0xff, .. } if text == "3"));
        assert!(matches!(&v[2], HudController::Text { x: 0x6e, y: 0xc, text, font: HudFont::Stopwatch, color: (0xff, 0xff, 0xff), .. } if text == "PANOZ"));
        assert_eq!(v[3], HudController::Icon { nn: 2, x: 640 - 0x86, y: 10 });
    }
}

/// The boxes of the HUD by session type, in the order of the branches of `FUN_00406f00`.
pub fn hud_boxes(e: &BoxInput, width: &dyn Fn(HudFont, &str) -> i32) -> Vec<HudController> {
    let text = |x, y, text: String, alignment, color| HudController::Text {
        x,
        y,
        text,
        font: HudFont::Split,
        alignment,
        color,
        alpha: 0xff,
    };
    let label = |y, t: &str| text(0xf, y, in_hud_language(t, e.language), Align::Left, BOX_ORANGE);
    let mut v = Vec::new();
    // A box with the label at `0xf` and a time of `FUN_0041a060(.., 0xcf, .., 1)`.
    let time_box = |v: &mut Vec<HudController>, y, r: String, t: i32| {
        v.extend(n24_hours_box(10, y));
        v.push(text(0xf, y, r, Align::Left, BOX_ORANGE));
        v.push(text(0xcf, y, time_41a060(t, e.track_6eac30), Align::Right, HUD_WHITE));
    };
    let time_label_text = time_label(e.language).to_string();
    let qualifying = matches!(e.kind_6ea98c, 9..=11);
    if qualifying {
        v.push(HudController::Rectangle { x: 0, y: 0, width: e.w, height: 0x2e, color: (0, 0, 0), alpha: 0xc8 });
        v.push(HudController::Sprite40 { record: SPRITE_403860, x: 5, y: 3 });
        v.push(HudController::Sprite40 { record: SPRITE_403090, x: e.w - 0x2d, y: 3 });
    } else {
        // `FUN_0041bbf0(10, 0x46)`: the text at `x + 0xc5 - FUN_0048edd0(..)`, left aligned.
        v.extend(n24_hours_box(10, 0x46));
        v.push(label(0x46, POS_TEXT));
        let p = n24_hours_position_text(e.position_2558);
        let x = 10 + 0xc5 - width(HudFont::Split, &p);
        v.push(text(x, 0x46, p, Align::Left, HUD_WHITE));
    }
    // The laps, `FUN_0048f100` (right aligned) at `0xcf`.
    let y_laps = if qualifying { 0x38 } else { 0x5a };
    v.extend(n24_hours_box(10, y_laps));
    v.push(label(y_laps, LAP_TEXT));
    let t = if e.kind_6ea98c == 5 {
        // «%d» (`0x49a584`).
        e.lap_253c.to_string()
    } else {
        lap_text(e.lap_253c, e.laps_4bd96c)
    };
    v.push(text(0xcf, y_laps, t, Align::Right, HUD_WHITE));
    match e.kind_6ea98c {
        5 => {
            // The remaining time and `FUN_0041bd40(10, 0x82)`.
            v.extend(n24_hours_box(10, 0x6e));
            v.push(label(0x6e, LEFT_TEXT));
            let t = time_text_that_lack(e.limit_4bdb20, e.count_4bcf64);
            v.push(text(0xcf, 0x6e, t, Align::Right, HUD_WHITE));
            time_box(&mut v, 0x82, time_label_text, e.time_bd40);
        }
        3 | 4 => {
            time_box(&mut v, 0x6e, time_label_text, e.time_bd40);
            time_box(&mut v, 0x82, in_hud_language(TOTAL_TEXT, e.language), e.clock_2540);
        }
        _ => {
            time_box(&mut v, 0x4c, time_label_text, e.time_bd40);
            time_box(&mut v, 0x60, self::label(&BEST_LABEL, e.language).to_string(), e.best_24f0);
            if e.kind_6ea98c != 9 {
                time_box(&mut v, 0x74, in_hud_language(POLE_TEXT, e.language), e.record_4bc624);
            }
        }
    }
    v
}

fn time_label(language: u8) -> &'static str {
    label(&TIME_LABEL, language)
}

/// The white of the pieces (`-1, -1, -1`).
pub const HUD_WHITE: (u8, u8, u8) = (0xff, 0xff, 0xff);

/// Times that the timer reads (steps of 30 Hz; `None` = no value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopwatchInput {
    /// Time of the current lap (`+0x2540 + n*4`).
    pub lap_in_travel: u32,
    /// `+0x208c/d/e` (`ProgressCar::sector_done`).
    pub gates: [bool; 3],
    /// Lap record `DAT_004bc624`.
    pub record: Option<u32>,
    /// Splits of the record `DAT_004bc628` / `DAT_004bc62c`.
    pub record_splits: [Option<u32>; 2],
    /// `DAT_009fd6d4` (comparison panel: 198 -> 0).
    pub timer_panel: i32,
    /// `DAT_009fe410`: `FUN_0041b8b0` only shows the comparison with it on (`0x41b8c3`).
    pub dat_9fe410: bool,
    /// `DAT_004bd994` (time at the gate) and `DAT_004bc614` (reference).
    pub last_in_gate: Option<u32>,
    pub reference: Option<u32>,
    /// Language of the menu (0..5).
    pub language: u8,
    /// Frame counter (animation of the arrows: the phase advances 1 every 3).
    pub tick: u32,
    /// `DAT_006eac30`: the track (`FUN_0041a060`/`FUN_0041a2a0` multiply by 1.9 on track 7).
    pub track_6eac30: i32,
}

/// `Cx` (`DAT_006c9f8c = trunc(DAT_006c9f58)`) at 640x480.
pub const CX_640X480: i32 = 320;

/// The `x` of the timer arrows in Practice, from `Cx` (`FUN_0041b8b0` `0x41b96b`/`0x41b97f`).
pub const RIGHT_ARROW_DX: i32 = 0x46;
/// `Cx − 0xaf` (`0xffffff51`).
pub const LEFT_ARROW_DX: i32 = 0xaf;

/// The commands of the timer and of the split for the centre `cx` (`DAT_006c9f8c`).
pub fn stopwatch(e: &StopwatchInput, cx: i32) -> Vec<HudController> {
    let text = |x, y, text: String, font| HudController::Text {
        x,
        y,
        text,
        font,
        alignment: Align::Center,
        color: WHITE,
        alpha: 255,
    };
    let mut v = Vec::new();
    // `0x41b8b5..0x41b8cb`: `9fd6d4 < 1 || 9fe410 == 0` -> the normal timer.
    let comparison = e.timer_panel > 0 && e.dat_9fe410;
    if !comparison {
        v.extend(arrows(cx + RIGHT_ARROW_DX, 0xd, false, false, 0));
        v.extend(arrows(cx - LEFT_ARROW_DX, 0xd, true, false, 0));
        v.push(text(
            cx,
            0xf,
            time_text(Some(e.lap_in_travel), e.track_6eac30),
            HudFont::Stopwatch,
        ));
        if let Some(s) = choose_split(e.gates) {
            let value = match s {
                Split::Inter1 => e.record_splits[0],
                Split::Inter2 => e.record_splits[1],
                Split::Arrival => e.record,
            };
            v.push(text(
                cx,
                0x2a,
                label(s.label_table(), e.language).to_string(),
                HudFont::Split,
            ));
            v.push(text(cx, 0x39, time_text(value, e.track_6eac30), HudFont::Split));
        }
    } else if let (Some(last), Some(ref_)) = (e.last_in_gate, e.reference) {
        let (last, ref_) = (last as i32, ref_ as i32);
        v.push(text(
            cx,
            0xf,
            time_text(Some(last as u32), e.track_6eac30),
            HudFont::Stopwatch,
        ));
        if visible_difference(e.timer_panel) {
            v.push(text(
                cx,
                0x2a,
                difference_text(difference_with_sign(last, ref_), e.track_6eac30),
                HudFont::Split,
            ));
        }
        let green = icon_color(last, ref_) == 1;
        let phase = (e.tick / 3) as usize;
        v.extend(arrows(cx + RIGHT_ARROW_DX, 0xd, false, green, phase));
        v.extend(arrows(cx - LEFT_ARROW_DX, 0xd, true, green, phase));
    }
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_that_24_hours_lack_is_hh_mm_ss() {
        assert_eq!(super::time_text_that_lack(300_000, 0), "02:46:40");
        assert_eq!(super::time_text_that_lack(30 * 3661 + 29, 0), "01:01:01");
        assert_eq!(super::time_text_that_lack(0, 0), "00:00:00");
        assert_eq!(super::time_text_that_lack(1, 2), "-:--.--");
        assert_eq!(super::n24_hours_position_text(22), "22ND");
        assert_eq!(super::n24_hours_position_text(11), "11TH");
        assert_eq!(super::n24_hours_position_text(41), "41ST");
    }

    #[test]
    fn the_24_hours_boxes_exit_by_fun_0041d5e0_order() {
        use super::{Align, HudController as C};
        let width = |_f: super::HudFont, t: &str| 10 * t.chars().count() as i32;
        let e = super::BoxInput {
            kind_6ea98c: 5,
            position_2558: 3,
            lap_253c: 7,
            laps_4bd96c: 0,
            clock_2540: 0,
            best_24f0: 0,
            record_4bc624: 0,
            w: 640,
            time_bd40: 30 * 65,
            limit_4bdb20: 300_000,
            count_4bcf64: 0,
            language: 0,
            track_6eac30: 1,
        };
        let v = super::hud_boxes(&e, &width);
        let boxes: Vec<i32> = v
            .iter()
            .filter_map(|c| match c {
                C::Rectangle { x: 10, y, width: 200, height: 0x11, color: (0, 0, 0), alpha: 0xc8 } => Some(*y),
                _ => None,
            })
            .collect();
        assert_eq!(boxes, vec![0x46, 0x5a, 0x6e, 0x82]);
        assert!(v.iter().any(|c| matches!(c, C::Gradient { x: 10, y: 0x57, width: 200, left: (0xff, 0x32, 0), right: (0, 0, 0) })));
        let texts: Vec<(i32, i32, &str, Align)> = v
            .iter()
            .filter_map(|c| match c {
                C::Text { x, y, text, alignment, .. } => Some((*x, *y, text.as_str(), *alignment)),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                (0xf, 0x46, "POS", Align::Left),
                (10 + 0xc5 - 30, 0x46, "3RD", Align::Left),
                (0xf, 0x5a, "LAP", Align::Left),
                (0xcf, 0x5a, "7", Align::Right),
                (0xf, 0x6e, "LEFT", Align::Left),
                (0xcf, 0x6e, "02:46:40", Align::Right),
                (0xf, 0x82, "TIME", Align::Left),
                (0xcf, 0x82, "1:05.00", Align::Right),
            ]
        );
    }

    #[test]
    fn championship_boxes_and_from_qualifying_follow_fun_00406f00() {
        use super::{HudController as C, BoxInput};
        let width = |_f: super::HudFont, t: &str| 10 * t.chars().count() as i32;
        let base = BoxInput {
            kind_6ea98c: 3,
            position_2558: 2,
            lap_253c: 9,
            laps_4bd96c: 8,
            time_bd40: 30,
            clock_2540: 1800,
            best_24f0: -1,
            record_4bc624: 2164,
            limit_4bdb20: -1,
            count_4bcf64: 0,
            language: 0,
            track_6eac30: 1,
            w: 640,
        };
        let texts = |v: &[C]| -> Vec<(i32, i32, String)> {
            v.iter()
                .filter_map(|c| match c {
                    C::Text { x, y, text, .. } => Some((*x, *y, text.clone())),
                    _ => None,
                })
                .collect()
        };
        let t = texts(&super::hud_boxes(&base, &width));
        assert_eq!(t[2..], [
            (0xf, 0x5a, "LAP".to_string()),
            (0xcf, 0x5a, "8/8".to_string()),
            (0xf, 0x6e, "TIME".to_string()),
            (0xcf, 0x6e, "0:01.00".to_string()),
            (0xf, 0x82, "TOTAL".to_string()),
            (0xcf, 0x82, "1:00.00".to_string()),
        ]);
        let v = super::hud_boxes(&BoxInput { kind_6ea98c: 10, lap_253c: 3, ..base }, &width);
        assert_eq!(v[0], C::Rectangle { x: 0, y: 0, width: 640, height: 0x2e, color: (0, 0, 0), alpha: 0xc8 });
        assert_eq!(v[1], C::Sprite40 { record: 111, x: 5, y: 3 });
        assert_eq!(v[2], C::Sprite40 { record: 110, x: 640 - 0x2d, y: 3 });
        let t = texts(&v);
        assert_eq!(
            t.iter().map(|(_, y, s)| (*y, s.as_str())).collect::<Vec<_>>(),
            vec![
                (0x38, "LAP"),
                (0x38, "3/8"),
                (0x4c, "TIME"),
                (0x4c, "0:01.00"),
                (0x60, "BEST"),
                (0x60, "-:--.--"),
                (0x74, "POLE"),
                (0x74, "1:12.13"),
            ]
        );
        let v = super::hud_boxes(&BoxInput { kind_6ea98c: 9, ..base }, &width);
        assert!(!texts(&v).iter().any(|(_, _, s)| s == "POLE"));
    }

    #[test]
    fn time_attack_clock_shows_seconds() {
        assert_eq!(super::clock_hundredths(150), 500);
        assert_eq!(super::clock_text(500), "05");
        assert_eq!(super::clock_hundredths(0x708), 6000);
        assert_eq!(super::clock_text(6000), "60");
        assert_eq!(super::clock_text(599), "05");
        assert_eq!(super::position_suffix(22), "ND");
        assert_eq!(super::position_suffix(11), "TH");
        let width = |_f: super::HudFont, t: &str| 10 * t.chars().count() as i32;
        let e = super::TimeAttackInput {
            clock_6c1aa0: 150,
            bonus_9fd6d4: 0x5f,
            position_2558: 1,
            lap_253c: 2,
            laps_4bd96c: 3,
            language: 0,
            arrow_phase: 4,
        };
        let h = super::time_attack_hud(&e, 320, 640, &width);
        let texts: Vec<&str> = h
            .before
            .iter()
            .chain(&h.after)
            .filter_map(|c| match c {
                super::HudController::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(!texts.contains(&"CHECKPOINT"));
        assert!(texts.contains(&"1") && texts.contains(&"ST") && texts.contains(&"POSITION"));
        assert!(texts.contains(&"LAP") && texts.contains(&"/"));
        assert_eq!(&texts[texts.len() - 2..], &["05", "HURRY"]);
        assert_eq!(h.line, Some(0x5e));
        for t in [149, 151, 0x708] {
            let e = super::TimeAttackInput { clock_6c1aa0: t, ..e };
            assert_eq!(super::time_attack_hud(&e, 320, 640, &width).line, None, "{t}");
        }
        match &h.after[0] {
            super::HudController::Text { x, y, color, .. } => {
                assert_eq!((*x, *y, *color), ((640 - 20) >> 1, 10, (0xff, 0, 0)))
            }
            _ => panic!(),
        }
    }

    use super::*;

    #[test]
    fn record_splits_only_change_in_a_lap_record() {
        let mut s = RecordSplits::default();
        assert_eq!(s.gate(1, 100), None);
        assert_eq!(s.gate(1, 999), None);
        assert_eq!(s.gate(0, 5), None);
        assert_eq!(s.gate(2, 220), None);
        assert!(s.meta(300, None));
        assert_eq!(s.record, [Some(100), Some(220)]);
        assert_eq!(s.lap, [None, None]);
        assert_eq!(s.gate(1, 120), Some(100));
        assert_eq!(s.gate(2, 250), Some(220));
        assert!(!s.meta(310, Some(300)));
        assert_eq!(s.record, [Some(100), Some(220)]);
        s.gate(1, 90);
        s.gate(2, 200);
        assert!(s.meta(290, Some(300)));
        assert_eq!(s.record, [Some(90), Some(200)]);
    }

    #[test]
    fn left_panel_has_geometry_measure() {
        let p = left_panel();
        assert_eq!(
            p[0].tile,
            PanelTile {
                x: 0,
                y: 0x46,
                w: 0xb5,
                h: 0xb
            }
        );
        assert_eq!(
            p[1].tile,
            PanelTile {
                x: 0,
                y: 0x69,
                w: 0xb5,
                h: 0xb
            }
        );
        assert_eq!(p[0].value, PosText { x: 0x91, y: 0x4a });
        assert_eq!(p[1].value, PosText { x: 0x91, y: 0x6d });
        assert_eq!(p[0].label, PosText { x: 0x5a, y: 0x44 });
        assert_eq!(p[1].label, PosText { x: 0x5a, y: 0x67 });
        let expected = [
            (
                &LAP_LABEL_RECORD,
                [
                    "LAP RECORD",
                    "RECORD",
                    "RUNDENREKORD",
                    "RÉCORD DE VUELTA",
                    "RECORD GIRO",
                    "RECORDE DA VOLTA",
                ],
            ),
            (
                &BEST_LABEL,
                [
                    "BEST", "MEILLEUR", "BESTZEIT", "MEJOR", "MIGLIORE", "MELHOR",
                ],
            ),
            (
                &LAST_LABEL_TIMES,
                [
                    "LAST TIMES",
                    "DERNIERS TEMPS",
                    "LETZTE ZEITEN",
                    "ÚLTIMOS TIEMPOS",
                    "ULTIMI TEMPI",
                    "ÚLTIMOS TEMPOS",
                ],
            ),
            (
                &WINNER_TEXT,
                [
                    "WINNER",
                    "VAINQUEUR",
                    "GEWINNER",
                    "GANADOR",
                    "VINCITORE",
                    "VENCEDOR",
                ],
            ),
        ];
        for (table, v) in expected {
            for (i, t) in v.iter().enumerate() {
                assert_eq!(label(table, i as u8), *t);
            }
        }
        assert_eq!(label(&RETIRED_TEXT, 1), "ABANDON DU PILOTE");
        assert_eq!(label(&RETIRED_TEXT, 5), "RETIROU-SE");
        assert_eq!(label(&END_TEXT_QUALIFYING, 4), "FINE QUALIFIC.");
        assert_eq!(label(&END_TEXT_QUALIFYING, 5), "FIM DA QUALIFICAÇÃO");
        assert_eq!(label(&LAP_LABEL_RECORD, 1), "RECORD");
        assert_eq!(label(&BEST_LABEL, 1), "MEILLEUR");
        assert_eq!(label(&BEST_LABEL, 0), "BEST");
        assert_eq!(label(&BEST_LABEL, 9), "MELHOR");
    }

    #[test]
    fn right_panel_has_until_2_lines_and_geometry_measure() {
        assert!(right_panel(640, 0).is_empty());
        assert!(right_panel(640, 1).is_empty());
        let a = right_panel(640, 2);
        assert_eq!(a.len(), 1);
        assert_eq!(
            a[0].tile,
            PosText {
                x: 640 - 0xb4,
                y: 0x46
            }
        );
        assert_eq!(
            a[0].value,
            PosText {
                x: 640 - 0xf,
                y: 0x4a
            }
        );
        assert_eq!(
            a[0].label,
            PosText {
                x: 640 - 0x5a,
                y: 0x44
            }
        );
        let b = right_panel(800, 3);
        assert_eq!(b.len(), 2);
        assert_eq!(
            b[1].tile,
            PosText {
                x: 800 - 0xb4,
                y: 0x46
            }
        );
        assert_eq!(b[1].label, PosText { x: 800 - 0x5a, y: 0x44 });
        assert_eq!(b[1].value, PosText { x: 800 - 0xf, y: 0x4a + 0x11 });
        assert_eq!(right_panel(640, 9).len(), 2);
        assert_eq!(label(&LAST_LABEL_TIMES, 1), "DERNIERS TEMPS");
    }

    #[test]
    fn previous_lap_and_last_finished() {
        let mut v = crate::laps::Laps::without_gates(&lm24_data::car_sim::CarState::at_rest());
        let mut h = LapHistory::default();
        h.observe(&v);
        assert_eq!(h.previous_lap(), None);
        v.progress.lap_started = 1;
        h.observe(&v);
        assert_eq!(h.previous_lap(), None);
        v.progress.lap_started = 2;
        v.progress.last_lap = 900;
        h.observe(&v);
        h.observe(&v);
        assert_eq!(h.times, vec![900]);
        assert_eq!(h.previous_lap(), Some(900));
    }

    #[test]
    fn stopwatch_only_runs_after_of_cross_line() {
        let mut v = crate::laps::Laps::without_gates(&lm24_data::car_sim::CarState::at_rest());
        v.progress.sector_time = [30, 40, 50];
        for (lap, t) in [(0, 0), (1, 30), (2, 40), (3, 50), (7, 50)] {
            v.progress.lap_started = lap;
            assert_eq!(v.time_in_travel(), t);
        }
    }

    #[test]
    fn difference_has_sign_and_without_reference_does_not_exist() {
        assert_eq!(difference_with_sign(900, 1000), Some(-100));
        assert_eq!(difference_with_sign(1100, 1000), Some(100));
        assert_eq!(difference_with_sign(900, -1), None);
        assert_eq!(icon_color(900, 1000), 1);
        assert_eq!(icon_color(1000, 1000), 0);
        assert_eq!(icon_color(1100, 1000), 0);
    }

    #[test]
    fn last_time_lines_check() {
        let t = [1000, 900];
        assert!(last_time_lines(1, 999, &t).is_empty());
        assert_eq!(last_time_lines(2, 999, &t), vec![(0, 1000)]);
        assert_eq!(last_time_lines(3, 999, &t), vec![(0, 1000), (1, 900)]);
        let t = [1000, 900, 800, 700, 600];
        assert_eq!(last_time_lines(4, 999, &t), vec![(0, 900), (1, 800)]);
        assert_eq!(last_time_lines(6, 999, &t), vec![(0, 700), (1, 600)]);
        assert_eq!(last_time_lines(6, 5, &t), vec![(0, 800), (1, 700)]);
    }

    const BYTE_PANEL: [u8; 40] = [
        0xDB, 0x00, 0x00, 0x00, 0xAE, 0x4A, 0x00, 0x80, 0x00, 0x5E, 0x00, 0x5E, 0x00, 0x00, 0x00,
        0x3B, 0x00, 0x00, 0xBD, 0x3E, 0x00, 0x80, 0x2E, 0x3F, 0x00, 0x80, 0x28, 0x3F, 0x00, 0x00,
        0x00, 0xE2, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    fn input() -> InstrumentInput {
        InstrumentInput {
            rpm: 5000,
            redline: 10000,
            gear: 3,
            swap: 0,
            shown_speed: 178,
            temperature: Some(0x00C0_0000),
            fuel: Some(0x0010_0000),
            car_lights: true,
            limiter: None,
        }
    }

    #[test]
    fn limiter_streak_only_exits_with_pits_and_in_place_209c() {
        let limiter = |v: &[HudController]| {
            v.iter()
                .filter_map(|c| match c {
                    HudController::Bar { bar: Bar::Limiter, x, y, width, height } => {
                        Some((*x, *y, *width, *height))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(limiter(&instruments(&input(), 640, 480, 0)).is_empty());
        assert_eq!(limiter_x(8100, 8600), 122);
        let e = InstrumentInput { limiter: Some(8100), redline: 8600, ..input() };
        let (x, y) = instrument_origin(640, 480);
        assert_eq!(
            limiter(&instruments(&e, 640, 480, 0)),
            vec![(x + 122, y + 2, 1.0, Some(HEIGHT_LIMITER))]
        );
    }

    fn sprites(v: &[HudController]) -> Vec<(usize, i32, i32)> {
        v.iter()
            .filter_map(|c| match c {
                HudController::Sprite { record, x, y } => Some((*record, *x, *y)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn speed_matches_with_game_formula() {
        assert_eq!(game_speed(19564, false), 178);
        assert_eq!(game_speed(19564, true), 111);
        assert_eq!(game_speed(0, false), 0);
    }

    #[test]
    fn shown_speed_and_4_reading_mean() {
        let mut s = SpeedSmoother::default();
        assert_eq!(s.run_step(100), 25); // (100+0+0+0)>>2
        assert_eq!(s.run_step(100), 50);
        assert_eq!(s.run_step(100), 75);
        assert_eq!(s.run_step(100), 100);
        assert_eq!(s.run_step(100), 100);
    }

    #[test]
    fn top_strip_has_33_lines_with_alpha_4i_more_7f() {
        let f = top_strip(640);
        assert_eq!(f.len(), 33);
        for (i, l) in f.iter().enumerate() {
            assert_eq!(l.y, i as i32);
            assert_eq!(l.width, 640);
            assert_eq!(l.alpha as usize, i * 4 + 0x7f);
        }
        assert_eq!(f[0].alpha, 0x7f);
        assert_eq!(f[32].alpha, 255);
    }

    #[test]
    fn strip_only_appears_in_state_normal() {
        assert!(visible_strip(false, false, false, false));
        assert!(!visible_strip(true, false, false, false)); // 009fe42c
        assert!(!visible_strip(false, true, false, false)); // 004bc80c
        assert!(!visible_strip(false, false, true, false)); // 004bc81c
        assert!(!visible_strip(false, false, false, true)); // 004bc816: the replay
    }

    #[test]
    fn gear_is_r_in_zero_and_digit_in_other() {
        assert_eq!(gear_glyph(0), 'R');
        assert_eq!(gear_glyph(1), '1');
        assert_eq!(gear_glyph(6), '6');
    }

    #[test]
    fn lap_panel_lasts_198_steps_and_only_runs_outside_pause() {
        let mut p = LapPanel::default();
        assert_eq!(p.timer, 0);
        p.arm();
        assert_eq!(p.timer, 198);
        for _ in 0..50 {
            p.run_step(true);
        }
        assert_eq!(p.timer, 198);
        for _ in 0..197 {
            p.run_step(false);
        }
        assert_eq!(p.timer, 1);
        assert!(p.active());
        p.run_step(false);
        assert_eq!(p.timer, 0);
        assert!(!p.active());
        p.run_step(false);
        assert_eq!(p.timer, 0, "does not go below 0");
    }

    #[test]
    fn lf10_panel_arms_in_gates_1_2_in_modes_0_9_10_with_record() {
        for m in [0, 9, 10] {
            assert!(arm_in_gate(m, true));
            assert!(!arm_in_gate(m, false), "without a record (-1) it is not armed");
        }
        for m in [1, 2, 5, 11] {
            assert!(!arm_in_gate(m, true));
        }
        let mut p = LapPanel::default();
        if arm_in_gate(0, true) {
            p.arm();
        }
        assert_eq!(p.timer, 0xC6);
    }

    #[test]
    fn lf10_in_meta_panel_only_arms_in_mode_0() {
        assert!(arm_in_meta(0));
        for m in [1, 9, 10] {
            assert!(!arm_in_meta(m));
        }
    }

    #[test]
    fn difference_blinks_20_10_or_below_100() {
        assert!(!visible_difference(198)); // 198 % 20 = 18
        assert!(!visible_difference(190)); // 190 % 20 = 10
        assert!(visible_difference(185)); // 185 % 20 = 5
        assert!(visible_difference(180)); // 180 % 20 = 0
        assert!(!visible_difference(119)); // 119 % 20 = 19
        assert!(visible_difference(100));
        assert!(visible_difference(99));
        assert!(visible_difference(19));
        assert!(visible_difference(1));
    }

    #[test]
    fn rpm_lights_light_090_093_096() {
        assert_eq!(rpm_lights(899, 1000), [false, false, false]);
        assert_eq!(rpm_lights(905, 1000), [true, false, false]);
        assert_eq!(rpm_lights(935, 1000), [true, true, false]);
        assert_eq!(rpm_lights(965, 1000), [true, true, true]);
        assert_eq!(rpm_lights(965, 0), [false, false, false]);
    }

    #[test]
    fn record_64_reads_if_from_file() {
        let r = HudRecord::from_bytes(&BYTE_PANEL).expect("40 bytes");
        assert_eq!(r.handle, 219);
        assert_eq!((r.width, r.height), (174, 74));
        assert_eq!(r.index_in_tex(), Some(120));
        assert_eq!(r.uv[0], 0.001953125);
        assert!((r.uv[1] - 0.369140625).abs() < 1e-6);
        // u1 = u0 + 174/256, v1 = v0 + 74/256.
        assert!((r.uv[2] - 0.681640625).abs() < 1e-6);
        assert!((r.uv[3] - 0.658203125).abs() < 1e-6);
        assert!(HudRecord::from_bytes(&BYTE_PANEL[..39]).is_none());
    }

    #[test]
    fn table_has_128_records_and_ignores_excess() {
        let mut b = vec![0u8; TABLE_RECORDS * TABLE_RECORD_SIZE + 5];
        b[record::PANEL * 40..record::PANEL * 40 + 40].copy_from_slice(&BYTE_PANEL);
        let t = parse_table(&b);
        assert_eq!(t.len(), 128);
        assert_eq!(t[record::PANEL].handle, 219);
        assert_eq!(t[0].index_in_tex(), None, "handle 0 is not from the .tex");
        assert_eq!(parse_table(&b[..40 * 3]).len(), 3);
    }

    #[test]
    fn track02_real_table_has_measured_ids() {
        let root = std::env::var_os("LM24_GAME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
        let Ok(trk) = TrkFile::open(root.join("Data/track02/track02.trk")) else {
            eprintln!("NOTE: track02.trk not found; test ignored.");
            return;
        };
        let t = track_table(&trk);
        assert_eq!(t.len(), 128);
        let h = |n: usize| t[n].handle;
        assert_eq!(h(record::LIGHTS_ICON), 221);
        assert_eq!(h(record::TEMPERATURE_NOTICE), 213);
        assert_eq!(h(record::FUEL_NOTICE), 214);
        assert_eq!(h(record::PANEL), 219);
        assert_eq!(h(record::OVERLAY_TEMPERATURE), 220);
        for n in record::RPM_LIGHTS {
            assert_eq!(h(n), 219);
            assert_eq!((t[n].width, t[n].height), (10, 10));
        }
        assert_eq!(t[record::FUEL_NOTICE].index_in_tex(), Some(115));
        assert_eq!(
            (t[record::PANEL].width, t[record::PANEL].height),
            (174, 74)
        );
    }

    #[test]
    fn instrument_panel_stays_in_lower_right_corner() {
        assert_eq!(instrument_origin(640, 480), (456, 396));
        let c = instruments(&input(), 640, 480, 0);
        assert!(sprites(&c).contains(&(record::PANEL, 456, 396)));
    }

    #[test]
    fn bars_are_in_positions_and_widths_measures() {
        let c = instruments(&input(), 640, 480, 0);
        let bar = |b: Bar| {
            c.iter()
                .find_map(|c| match c {
                    HudController::Bar {
                        bar,
                        x,
                        y,
                        width,
                        height,
                    } if *bar == b => Some((*x, *y, *width, *height)),
                    _ => None,
                })
                .expect("bar")
        };
        let (x, y, l, _) = bar(Bar::Rpm);
        assert_eq!((x, y), (456 + 10, 396 + 2));
        assert!((l - 61.5).abs() < 1e-4); // 0,5 * 123
        let (x, y, l, a) = bar(Bar::Fuel);
        assert_eq!((x, y, a), (456 + 0x19, 396 + 0x39, Some(8)));
        assert!((l - 0x0010_0000 as f32 / 16777216.0 * 110.0).abs() < 1e-4);
        let (x, y, l, a) = bar(Bar::Temperature);
        assert_eq!((x, y, a), (456 + 0x85 + 26, 396 + 2, Some(62)));
        assert_eq!(l, 8.0);
        assert!(sprites(&c).contains(&(record::OVERLAY_TEMPERATURE, 456 + 0x85, 398)));
    }

    #[test]
    fn without_fuel_nor_temperature_has_no_notice() {
        let mut e = input();
        e.temperature = None;
        e.fuel = None;
        let c = instruments(&e, 640, 480, 0);
        let s = sprites(&c);
        assert!(!s.iter().any(|(r, ..)| *r == record::FUEL_NOTICE));
        assert!(!s.iter().any(|(r, ..)| *r == record::TEMPERATURE_NOTICE));
    }

    #[test]
    fn notices_blink_30_15_and_only_above_thresholds() {
        let s0 = sprites(&instruments(&input(), 640, 480, 0));
        assert!(s0.contains(&(record::FUEL_NOTICE, 456 + 0x94, 396 + 0x32)));
        assert!(s0.contains(&(record::TEMPERATURE_NOTICE, 456 + 0x94, 396 + 0x1c)));
        let s20 = sprites(&instruments(&input(), 640, 480, 20));
        assert!(!s20.iter().any(|(r, ..)| *r == record::FUEL_NOTICE));
        assert!(!s20.iter().any(|(r, ..)| *r == record::TEMPERATURE_NOTICE));
        let mut e = input();
        e.fuel = Some(0x0033_3333);
        e.temperature = Some(0x00BF_FFFF);
        let s = sprites(&instruments(&e, 640, 480, 0));
        assert!(!s.iter().any(|(r, ..)| *r == record::FUEL_NOTICE));
        assert!(!s.iter().any(|(r, ..)| *r == record::TEMPERATURE_NOTICE));
    }

    #[test]
    fn rpm_lights_use_records_and_original_positions() {
        let mut e = input();
        e.rpm = 9700;
        let s = sprites(&instruments(&e, 640, 480, 0));
        assert!(s.contains(&(67, 456 + 0x30, 396 + 0x2c)));
        assert!(s.contains(&(69, 456 + 0x3e, 396 + 0x2c)));
        assert!(s.contains(&(68, 456 + 0x4c, 396 + 0x2c)));
        e.rpm = 5000;
        let s = sprites(&instruments(&e, 640, 480, 0));
        assert!(!s.iter().any(|(r, ..)| (67..=69).contains(r)));
    }

    #[test]
    fn width_formulas_is_from_thresholds() {
        assert!((rpm_width(4300, 8600) - 61.5).abs() < 1e-4);
        assert!((rpm_width(8600, 8600) - 123.0).abs() < 1e-4);
        assert_eq!(rpm_width(100, 0), 0.0);
        assert!((fuel_width(0x80_0000) - 55.0).abs() < 1e-4);
        assert!((fuel_width(0x100_0000) - 110.0).abs() < 1e-4);
        assert!(fuel_notice(0x33_3332) && !fuel_notice(0x33_3333));
        assert!(temperature_notice(0xC0_0000) && !temperature_notice(0xBF_FFFF));
        assert!(blink_from_notices(14) && !blink_from_notices(15) && blink_from_notices(30));
        assert_eq!(BACKGROUND_FUEL, (0x17, 0x41, 0x43));
        assert_eq!(game_speed(19564, false), 178);
        assert_eq!(game_speed(25674, false), 234);
    }

    #[test]
    fn lights_icon_only_with_lit_lights() {
        let s = sprites(&instruments(&input(), 640, 480, 0));
        assert!(s.contains(&(record::LIGHTS_ICON, 456 + 0x38, 396 + 0x1c)));
        let mut e = input();
        e.car_lights = false;
        let s = sprites(&instruments(&e, 640, 480, 0));
        assert!(!s.iter().any(|(r, ..)| *r == record::LIGHTS_ICON));
    }

    #[test]
    fn gear_and_speed_exit_in_positions_measures() {
        let c = instruments(&input(), 640, 480, 0);
        let texts: Vec<_> = c
            .iter()
            .filter_map(|c| match c {
                HudController::Text { x, y, text, .. } => Some((*x, *y, text.as_str())),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&(455, 397, "3")));
        // 178 -> 'A'+1, 'A'+7, 'A'+8
        assert!(texts.contains(&(456 + 0x5c, 396 + 0xf, "BHI")));
        let mut e = input();
        e.swap = 7;
        let c = instruments(&e, 640, 480, 0);
        assert!(!c
            .iter()
            .any(|c| matches!(c, HudController::Text { x: 455, .. })));
        assert!(c.iter().all(|c| match c {
            HudController::Text {
                font,
                alignment,
                color,
                ..
            } => *font == HudFont::Panel && *alignment == Align::Left && *color == WHITE,
            _ => true,
        }));
        assert_eq!(HudFont::Panel.table(), 6);
    }

    #[test]
    fn speed_digits_are_to_plus_d_without_zero_suppression() {
        assert_eq!(speed_glyphs(0), "AAA");
        assert_eq!(speed_glyphs(5), "AAF");
        assert_eq!(speed_glyphs(10), "ABA");
        assert_eq!(speed_glyphs(100), "BAA");
        assert_eq!(speed_glyphs(178), "BHI");
        assert_eq!(speed_glyphs(999), "JJJ");
        assert_eq!(speed_glyphs(1000), "KAA");
        assert_eq!(speed_glyphs(1234), "MDE");
        assert_eq!(speed_glyphs(-178), "BHI");
    }

    #[test]
    fn cx_matches_with_measurement() {
        // `Cx = trunc(DAT_006c9f58)` = 320 a 640×480.
        assert_eq!(CX_640X480, 320);
        assert_eq!(CX_640X480, 640 / 2);
    }

    #[test]
    fn speed_uses_module_and_mph_in_floating_comma() {
        assert_eq!(game_speed(-19564, false), 178);
        assert_eq!(game_speed(19564, true), 111);
        assert_eq!(game_speed(3288, false), 30);
    }

    #[test]
    fn split_chooses_if_by_gate_flags() {
        assert_eq!(choose_split([false, false, false]), Some(Split::Inter1));
        assert_eq!(choose_split([true, false, false]), None);
        assert_eq!(choose_split([true, true, false]), Some(Split::Inter2));
        assert_eq!(choose_split([false, true, false]), Some(Split::Inter2));
        assert_eq!(choose_split([true, true, true]), Some(Split::Arrival));
        assert_eq!(choose_split([false, false, true]), Some(Split::Arrival));
        assert_eq!(label(Split::Inter1.label_table(), 1), "INTER 1");
        assert_eq!(label(Split::Inter2.label_table(), 1), "INTER 2");
        assert_eq!(label(Split::Arrival.label_table(), 1), "ARRIVEE");
    }

    #[test]
    fn alignment_and_time_texts() {
        assert_eq!(x_aligned(100, 30, Align::Left), 100);
        assert_eq!(x_aligned(100, 30, Align::Right), 70);
        assert_eq!(x_aligned(100, 30, Align::Center), 85);
        assert_eq!(time_text(None, 1), "-:--.--");
        assert_eq!(time_text(Some(2164), 1), "1:12.13");
        assert_eq!(time_text(Some(180), 7), "0:11.36");
        assert_eq!(difference_text(Some(-30), 1), "-0:01.00");
        assert_eq!(difference_text(Some(30), 1), "+0:01.00");
        assert_eq!(difference_text(None, 1), "-:--.--");
    }

    fn cron_input() -> StopwatchInput {
        StopwatchInput {
            lap_in_travel: 300,
            gates: [false; 3],
            record: Some(2164),
            record_splits: [None, None],
            timer_panel: 0,
            dat_9fe410: true,
            last_in_gate: None,
            reference: None,
            language: 1,
            tick: 0,
            track_6eac30: 1,
        }
    }

    #[test]
    fn stopwatch_arrows_stay_in_practice_x() {
        let first = |v: &[HudController], s: &str| {
            v.iter()
                .find_map(|c| match c {
                    HudController::Text { x, y, text, .. } if text == s => Some((*x, *y)),
                    _ => None,
                })
                .unwrap()
        };
        let mut e = cron_input();
        for panel in [0, 100] {
            e.timer_panel = panel;
            e.last_in_gate = Some(500);
            e.reference = Some(400);
            let v = stopwatch(&e, 320);
            assert_eq!(first(&v, "<"), (320 + 0x46, 0xd - 3));
            assert_eq!(first(&v, ">"), (320 - 0xaf, 0xd - 3));
        }
    }

    #[test]
    fn without_9fe410_has_no_comparison() {
        let mut e = cron_input();
        e.timer_panel = 0xc6;
        e.last_in_gate = Some(500);
        e.reference = Some(400);
        e.dat_9fe410 = false;
        let normal = stopwatch(&StopwatchInput { timer_panel: 0, ..e.clone() }, 320);
        assert_eq!(stopwatch(&e, 320), normal);
        e.dat_9fe410 = true;
        assert_ne!(stopwatch(&e, 320), normal);
    }

    fn texts_of(v: &[HudController]) -> Vec<(i32, i32, String, HudFont)> {
        v.iter()
            .filter_map(|c| match c {
                HudController::Text {
                    x, y, text, font, ..
                } if text != "<" && text != ">" => Some((*x, *y, text.clone(), *font)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn stopwatch_normal_puts_time_and_split_in_positions_measures() {
        let t = texts_of(&stopwatch(&cron_input(), 320));
        assert!(t.contains(&(320, 0xf, "0:10.00".into(), HudFont::Stopwatch)));
        assert!(t.contains(&(320, 0x2a, "INTER 1".into(), HudFont::Split)));
        assert!(t.contains(&(320, 0x39, "-:--.--".into(), HudFont::Split)));
        let mut e = cron_input();
        e.gates = [true, true, true];
        let t = texts_of(&stopwatch(&e, 320));
        assert!(t.contains(&(320, 0x2a, "ARRIVEE".into(), HudFont::Split)));
        assert!(t.contains(&(320, 0x39, "1:12.13".into(), HudFont::Split)));
        e.gates = [true, false, false];
        let t = texts_of(&stopwatch(&e, 320));
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn mode_comparison_blinks_and_only_exists_with_reference() {
        let mut e = cron_input();
        e.timer_panel = 180;
        assert!(texts_of(&stopwatch(&e, 320)).is_empty());
        e.last_in_gate = Some(2000);
        e.reference = Some(2164);
        let c = stopwatch(&e, 320);
        let t = texts_of(&c);
        assert!(t.contains(&(320, 0xf, "1:06.66".into(), HudFont::Stopwatch)));
        assert!(t.contains(&(320, 0x2a, "-0:05.47".into(), HudFont::Split)));
        assert!(c.iter().any(|c| matches!(
            c,
            HudController::Text { color, text, .. } if *color == GREEN_ARROW && text == "<"
        )));
        e.timer_panel = 110;
        let t = texts_of(&stopwatch(&e, 320));
        assert!(!t.iter().any(|(_, y, ..)| *y == 0x2a));
        e.last_in_gate = Some(2300);
        let c = stopwatch(&e, 320);
        assert!(c.iter().any(|c| matches!(
            c,
            HudController::Text { color, .. } if *color == ORANGE_ARROW
        )));
    }

    #[test]
    fn arrows_has_measured_alpha_and_phase_wheel() {
        let a = arrows(0, 20, false, false, 0);
        let alphas = |v: &[HudController]| -> Vec<u8> {
            v.iter()
                .map(|c| match c {
                    HudController::Text { alpha, .. } => *alpha,
                    _ => 0,
                })
                .collect()
        };
        assert_eq!(alphas(&a), ARROW_ALPHA);
        assert_eq!(alphas(&arrows(0, 20, false, false, 1))[0], 0xd2);
        let mut inv = ARROW_ALPHA;
        inv.reverse();
        assert_eq!(alphas(&arrows(0, 20, true, false, 0)), inv);
        assert_eq!(alphas(&arrows(0, 20, true, false, 1)), [0xfc, 0x2a, 0x54, 0x7e, 0xa8, 0xd2]);
        assert_eq!(alphas(&arrows(0, 20, false, false, 1)), [0xd2, 0xa8, 0x7e, 0x54, 0x2a, 0xfc]);
        assert!(matches!(&a[1], HudController::Text { x: 16, y: 17, .. }));
    }

    #[test]
    fn glyph_trk_reads_24_byte_record() {
        let mut b = vec![0u8; 0x1800];
        let i = (b'B' - 0x20) as usize * 0x18;
        b[i..i + 2].copy_from_slice(&120i16.to_le_bytes());
        b[i + 4] = 20;
        b[i + 5] = 38;
        b[i + 8..i + 12].copy_from_slice(&0.25f32.to_le_bytes());
        let g = TrkGlyph::from_block(&b, b'B').unwrap();
        assert_eq!((g.page, g.width, g.height), (120, 20, 38));
        assert_eq!(g.uv[0], 0.25);
        assert_eq!(g.index_in_tex(), Some(21));
        assert!(TrkGlyph::from_block(&b, b'C').is_none());
        assert!(TrkGlyph::from_block(&b, 0x10).is_none()); // < 0x20
    }

    #[test]
    fn track02_table_6_has_glyphs_j_with_flag_height() {
        let root = std::env::var_os("LM24_GAME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
        let Ok(trk) = TrkFile::open(root.join("Data/track02/track02.trk")) else {
            eprintln!("NOTE: game installation not found; test skipped.");
            return;
        };
        let block = trk.light_block(HudFont::Panel.table()).unwrap();
        let flag = trk.light_flags[6] as u8;
        for c in b'A'..=b'J' {
            let g = TrkGlyph::from_block(block, c).expect("glyph A..J");
            assert_eq!(g.height, flag, "glyph height {}", c as char);
            assert!(g.index_in_tex().is_some(), "page {}", g.page);
            assert!(g.uv.iter().all(|u| (0.0..=1.0).contains(u)), "{:?}", g.uv);
        }
    }

    #[test]
    fn tables_3_and_track02_1_has_labels_and_times() {
        let root = std::env::var_os("LM24_GAME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
        let Ok(trk) = TrkFile::open(root.join("Data/track02/track02.trk")) else {
            eprintln!("NOTE: game installation not found; test skipped.");
            return;
        };
        let labels = trk.light_block(HudFont::Label.table()).unwrap();
        for c in "LAP RECORDBEST".bytes().filter(|c| *c != b' ') {
            assert!(TrkGlyph::from_block(labels, c).is_some(), "label {}", c as char);
        }
        let times = trk.light_block(HudFont::Stopwatch.table()).unwrap();
        for c in "0123456789:.".bytes() {
            assert!(TrkGlyph::from_block(times, c).is_some(), "time {}", c as char);
        }
    }

    #[test]
    fn track02_table_6_has_gear_glyphs() {
        let root = std::env::var_os("LM24_GAME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
        let Ok(trk) = TrkFile::open(root.join("Data/track02/track02.trk")) else {
            eprintln!("NOTE: game installation not found; test skipped.");
            return;
        };
        let block = trk.light_block(HudFont::Panel.table()).unwrap();
        let flag = trk.light_flags[6] as u8;
        for gear in 0..=6 {
            let c = gear_glyph(gear);
            let g = TrkGlyph::from_block(block, c as u8)
                .unwrap_or_else(|| panic!("table 6 does not have the glyph {c:?} of gear {gear}"));
            assert_eq!(g.height, flag, "height of glyph {c:?}");
            assert!(g.index_in_tex().is_some(), "page {}", g.page);
        }
        for c in ['R', '1', 'A', 'B', 'H', 'I', 'J'] {
            let g = TrkGlyph::from_block(block, c as u8).unwrap();
            eprintln!(
                "glyph {c}: {}x{} page {} uv {:?}",
                g.width, g.height, g.page, g.uv
            );
        }
    }
}

//
// F. Position/time strip (`FUN_0041bdc0`). Pure function: state -> elements.

/// Text label `DAT_0070xxxx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripLabel {
    /// `DAT_0070e910`, above the lap time (`cx+0x37`, 7).
    LapTime,
    /// `DAT_0070e110`: no gate passed (index 1).
    TimeSecondWithoutGate,
    /// `DAT_0070ad10`: `+0x208e != 0` (index 0).
    TimeSecondArrival,
    /// `DAT_0070e210`: `+0x208d != 0` and `+0x208e == 0` (index 2).
    TimeSecondGate2,
}

impl StripLabel {
    /// Table of the texts of the label by language.
    pub fn table(self) -> &'static [&'static str; 6] {
        match self {
            StripLabel::LapTime => &TIME_LABEL,
            StripLabel::TimeSecondWithoutGate => &INTER_LABEL_1,
            StripLabel::TimeSecondGate2 => &INTER_LABEL_2,
            StripLabel::TimeSecondArrival => &ARRIVEE_LABEL,
        }
    }

    /// Text in `language` (0..5, like `label`).
    pub fn text(self, language: u8) -> &'static str {
        label(self.table(), language)
    }
}

/// Fonts used by the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripFont {
    /// `DAT_006fb734` (number of the player's position).
    F6fb734,
    /// `DAT_006fb73c` (times of the branch `DAT_004b06c0 == 0`).
    F6fb73c,
    /// `DAT_006fb738` (branch `!= 0` and difference).
    F6fb738,
}

/// Format of the position number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberFormat {
    /// `DAT_0049a5e8` (branch `DAT_004b06c0 == 0`).
    A5e8,
    /// `DAT_0049a5e4` (branch `!= 0`).
    A5e4,
}

/// What is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripContent {
    /// Position number (`+0x2558`).
    Position { value: i32, format: NumberFormat },
    /// Icon of the car (`FUN_004133e0`, `+0x5b4`).
    Icon { car_5b4: i32 },
    /// Label `DAT_0070xxxx` (text through `StripLabel::text`).
    Label(StripLabel),
    /// Time as the binary stores it (`+0x2078`, `+0x207c`, `DAT_004bc624[i]`).
    Time(i32),
    /// Difference `DAT_004bd994 - DAT_004bc614` (`FUN_0041a2a0`).
    Difference(i32),
}

/// An element of the strip; `x` is relative to `cx = DAT_006c9f8c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripElement {
    pub content: StripContent,
    /// Relative to `cx`.
    pub x: i32,
    pub y: i32,
    pub font: Option<StripFont>,
    /// The green byte of the RGB colour `(0xff, color, 0)` (`0x32` highlighted player, `0xff`
    /// another).
    pub color: Option<u8>,
    /// Alignment (`2` in the pair of the lap time); `None` = default.
    pub alignment: Option<u8>,
}

/// Data of the car `c = DAT_004bd998[DAT_004bc634+0x2558]` (branch `DAT_004b06c0 != 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarInHighlight {
    /// `c == J` (the car of the player).
    pub is_player: bool,
    pub position_2558: i32,
    pub icon_5b4: i32,
    pub time_207c: i32,
}

/// Input state of `FUN_0041bdc0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripInput {
    /// `DAT_004b06c0`.
    pub counter_4b06c0: i32,
    /// `J+0x24f0`.
    pub j_24f0: i32,
    /// `J+0x2558`.
    pub j_2558: i32,
    /// `J+0x5b4`.
    pub j_5b4: i32,
    /// `J+0x2078`.
    pub j_2078: i32,
    /// `J+0x208c`, `J+0x208d`, `J+0x208e`.
    pub j_208c_d_e: [bool; 3],
    /// `DAT_004bc624[0..3]`.
    pub times_004bc624: [i32; 3],
    /// `DAT_006c9530 == 0` (draws the icon of the car).
    pub allowed_icon: bool,
    /// `DAT_006c1a78 != 0`.
    pub flag_006c1a78: bool,
    /// `DAT_004bc634+0x2534`.
    pub car_004bc634_2534: i32,
    /// Highlighted car (only read with `counter_4b06c0 != 0`).
    pub highlighted: CarInHighlight,
    /// `DAT_009fd6d4`.
    pub counter_009fd6d4: i32,
    /// `DAT_004bd994`.
    pub dat_004bd994: i32,
    /// `DAT_004bc614`.
    pub dat_004bc614: i32,
    /// `DAT_00706255 != 0`.
    pub pause: bool,
}

/// Result: elements in drawing order and the next state of the counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripOutput {
    pub elements: Vec<StripElement>,
    pub counter_4b06c0: i32,
    pub counter_009fd6d4: i32,
}

/// Session data for [`StripInput::from_session`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionDataToStrip {
    /// `J+0x2078`: time of the current lap.
    pub lap_time: i32,
    /// `DAT_004bc624[0]`: the lap record of the track (`-1` without one).
    pub record: i32,
    /// `DAT_004bc624[1..3]` = `DAT_004bc628/62c`: the splits of the record at gates 1 and 2 (`-1`
    /// without one).
    pub record_splits: [i32; 2],
    /// `J+0x24f0` of the player (`ProgressCar::best_lap`): starts from the `QUALIFY` of
    /// `lmcars.ls`.
    pub player_best: i32,
    /// `J+0x5b4`: the `nn` of the `LMCARnn` of the player (the icon).
    pub player_nn: i32,
    /// Lap of the engine (`+0x2534`, `CarTrackProgress`), read as `DAT_004bc634+0x2534`.
    pub lap_2534: i32,
    /// `DAT_006c1a78 != 0`: the player closed a lap in this frame (`CarGateHit` `0x47c9ac`).
    pub flag_006c1a78: bool,
    /// Pause (`DAT_00706255`).
    pub pause: bool,
    /// Counter `DAT_004b06c0` kept from the previous frame.
    pub counter_4b06c0: i32,
    /// Counter `DAT_009fd6d4` kept from the previous frame.
    pub counter_009fd6d4: i32,
    /// `J+0x208c/d/e` (`HudState::gates`): the gates already passed in this lap.
    pub gates_208c_d_e: [bool; 3],
    /// `DAT_004bd994` (the time at the last gate) and `DAT_004bc614` (the reference), the same as
    /// the stopwatch's; `None` = the original's `-1`.
    pub last_at_gate_4bd994: Option<u32>,
    pub reference_4bc614: Option<u32>,
}

impl StripInput {
    /// Input of `FUN_0041bdc0` with the fields that the session has.
    pub fn from_session(d: &SessionDataToStrip) -> Self {
        Self {
            counter_4b06c0: d.counter_4b06c0,
            j_24f0: d.player_best,
            j_2558: 0,
            j_5b4: d.player_nn,
            j_2078: d.lap_time,
            j_208c_d_e: d.gates_208c_d_e,
            times_004bc624: [d.record, d.record_splits[0], d.record_splits[1]],
            allowed_icon: true,
            flag_006c1a78: d.flag_006c1a78,
            car_004bc634_2534: d.lap_2534,
            highlighted: CarInHighlight {
                is_player: true,
                position_2558: 0,
                icon_5b4: 0,
                time_207c: 0,
            },
            counter_009fd6d4: d.counter_009fd6d4,
            dat_004bd994: d.last_at_gate_4bd994.map_or(-1, |t| t as i32),
            dat_004bc614: d.reference_4bc614.map_or(-1, |t| t as i32),
            pause: d.pause,
        }
    }
}

/// Second label and index in `DAT_004bc624` by the bytes `+0x208c/d/e`.
pub fn strip_time_second(flags: [bool; 3]) -> Option<(StripLabel, usize)> {
    match flags {
        [false, false, false] => Some((StripLabel::TimeSecondWithoutGate, 1)),
        [_, _, true] => Some((StripLabel::TimeSecondArrival, 0)),
        [_, true, false] => Some((StripLabel::TimeSecondGate2, 2)),
        [true, false, false] => None,
    }
}

fn el(
    content: StripContent,
    x: i32,
    y: i32,
    font: Option<StripFont>,
    color: Option<u8>,
    alignment: Option<u8>,
) -> StripElement {
    StripElement {
        content,
        x,
        y,
        font,
        color,
        alignment,
    }
}

/// `FUN_0041bdc0`: position/time strip. `x` relative to `cx = DAT_006c9f8c`.
pub fn position_strip_is_time(e: &StripInput) -> StripOutput {
    let mut v = Vec::new();
    let mut c4b06c0 = e.counter_4b06c0;

    if e.counter_4b06c0 == 0 {
        if e.j_24f0 != -1 {
            v.push(el(
                StripContent::Position {
                    value: e.j_2558,
                    format: NumberFormat::A5e8,
                },
                -0xb4,
                0,
                Some(StripFont::F6fb734),
                // `FUN_0048f420(.., 0xff, 0xff, 0)` `0x41bee0..0x41bf03`: yellow, centred at `x`.
                Some(0xff),
                Some(2),
            ));
        }
        if e.allowed_icon {
            v.push(el(
                StripContent::Icon { car_5b4: e.j_5b4 },
                -0x82,
                6,
                None,
                None,
                None,
            ));
        }
        let f = Some(StripFont::F6fb73c);
        v.push(el(
            StripContent::Label(StripLabel::LapTime),
            0x37,
            7,
            f,
            None,
            Some(2),
        ));
        v.push(el(
            StripContent::Time(e.j_2078),
            0x37,
            0x16,
            f,
            None,
            Some(2),
        ));
        if let Some((label, i)) = strip_time_second(e.j_208c_d_e) {
            // Centred like the first pair: `Text_WriteTextShaddowCentreXRGB` and
            // `FUN_0041a060(.., 2)` (`0x41bf8e..0x41c03a`).
            v.push(el(StripContent::Label(label), 0x91, 7, f, None, Some(2)));
            v.push(el(
                StripContent::Time(e.times_004bc624[i]),
                0x91,
                0x16,
                f,
                None,
                Some(2),
            ));
        }
        if e.flag_006c1a78 && e.car_004bc634_2534 > 1 {
            c4b06c0 = 100;
        }
    } else {
        let c = &e.highlighted;
        let color = Some(if c.is_player { 0x32 } else { 0xff });
        let f = Some(StripFont::F6fb738);
        v.push(el(
            StripContent::Position {
                value: c.position_2558,
                format: NumberFormat::A5e4,
            },
            -0xb4,
            0,
            f,
            color,
            // `FUN_0048f420` `0x41be3b`: centred at `x`.
            Some(2),
        ));
        v.push(el(
            StripContent::Icon {
                car_5b4: c.icon_5b4,
            },
            -0x82,
            6,
            None,
            color,
            None,
        ));
        // `FUN_0041a060(0x6fb738, Cx + 0x64, 9, +0x207c, 0xff, BL, 0, 2)` `0x41be6b..0x41be8b`:
        // centred.
        v.push(el(StripContent::Time(c.time_207c), 100, 9, f, color, Some(2)));
        if !e.pause {
            c4b06c0 -= 1;
        }
    }

    let mut c9fd6d4 = e.counter_009fd6d4;
    if c9fd6d4 > 0 {
        if visible_difference(c9fd6d4) && e.dat_004bc614 != -1 {
            // `FUN_0041a2a0(0x6fb738, Cx, 0x5f, d, 0xff, 0, 0, 2)`: red, centred.
            v.push(el(
                StripContent::Difference(e.dat_004bd994 - e.dat_004bc614),
                0,
                0x5f,
                Some(StripFont::F6fb738),
                Some(0),
                Some(2),
            ));
        }
        if !e.pause {
            c9fd6d4 -= 1;
        }
    }

    StripOutput {
        elements: v,
        counter_4b06c0: c4b06c0,
        counter_009fd6d4: c9fd6d4,
    }
}

/// Switch of the strip `FUN_0041bdc0` in the drawing.
pub const POSITION_ON_STRIP: bool = true;

/// Whether `FUN_00406f00` reaches the strip in this session (`DAT_006ea98c`): only qualifying
/// 9/10/11.
pub fn strip_in_this_session(kind_6ea98c: i32) -> bool {
    matches!(kind_6ea98c, 9 | 10 | 11)
}

/// The doors of a 9/10/11 branch of `FUN_00406f00` (`0x40754d..0x40758f`; the same in the other
/// two).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StripDoors {
    pub kind_6ea98c: i32,
    pub sub_kind_6ea990: i32,
    pub replay_4bc816: bool,
    pub end_9fe42c: bool,
    pub pit_4bc80c: bool,
    pub name_4bc81c: bool,
}

/// Whether `FUN_00406f00` reaches `CALL 0x41bdc0` with these doors.
pub fn strip_arrives_to_drawing(p: &StripDoors) -> bool {
    strip_in_this_session(p.kind_6ea98c)
        && p.sub_kind_6ea990 <= 0
        && !p.replay_4bc816
        && !p.end_9fe42c
        && !p.pit_4bc80c
        && !p.name_4bc81c
}

/// 1-based position (`car+0x2558`) that the classification (`FUN_00479780`) gives to the player
/// when alone.
#[cfg(test)]
pub const PLAYER_ALONE_POSITION: i32 = 1;

impl CarInHighlight {
    /// The highlighted car when it is the player itself, at `position_2558`, with the icon
    /// `+0x5b4`.
    pub fn player(position_2558: i32) -> Self {
        Self {
            is_player: true,
            position_2558,
            icon_5b4: 0,
            time_207c: 0,
        }
    }
}

/// [`StripInput::from_session`] + the classification: `J+0x2558` and the highlighted car
/// `DAT_004bd998[J+0x2558]`.
pub fn player_strip_input(
    d: &SessionDataToStrip,
    j_2558: i32,
    highlighted: CarInHighlight,
) -> StripInput {
    let mut e = StripInput::from_session(d);
    e.j_2558 = j_2558;
    e.highlighted = highlighted;
    e
}

/// Translates the output of the strip into commands: **everything** `FUN_0041bdc0` draws. The
/// stopwatch (`FUN_0041b8b0`) has a single caller, the Practice branch (`0x4082f0`): in the
/// qualifyings the strip is the only one drawing the labels, the times and the difference. The
/// icon goes out as [`HudController::Icon`]. The colour is RGB `(0xff, colour, 0)` (no colour =
/// white).
pub fn strip_to_controls(
    elements: &[StripElement],
    cx: i32,
    track_6eac30: i32,
    language: u8,
) -> Vec<HudController> {
    let font = |f: Option<StripFont>| match f {
        Some(StripFont::F6fb734) => HudFont::Arrows,
        Some(StripFont::F6fb738) => HudFont::Stopwatch,
        _ => HudFont::Split,
    };
    let text = |e: &StripElement, t: String| HudController::Text {
        x: cx + e.x,
        y: e.y,
        text: t,
        font: font(e.font),
        alignment: match e.alignment {
            Some(2) => Align::Center,
            _ => Align::Left,
        },
        color: e.color.map_or(WHITE, |g| (0xff, g, 0)),
        alpha: 255,
    };
    elements
        .iter()
        .map(|e| match e.content {
            StripContent::Position { value, .. } => text(e, value.to_string()),
            StripContent::Icon { car_5b4 } => HudController::Icon {
                nn: car_5b4,
                x: cx + e.x,
                y: e.y,
            },
            StripContent::Label(l) => text(e, l.text(language).to_string()),
            StripContent::Time(t) => text(e, time_41a060(t, track_6eac30)),
            StripContent::Difference(d) => text(e, difference_41a2a0(d, track_6eac30)),
        })
        .collect()
}

#[cfg(test)]
mod position_strip_time {
    use super::*;

    #[test]
    fn strip_switch_this_on() {
        assert!(POSITION_ON_STRIP);
    }

    /// The colours of the strip: RGB `(0xff, BL, 0)`, with `BL = 0x32` for the highlighted player.
    #[test]
    fn strip_only_if_draws_in_qualifyings() {
        for t in -1..=12 {
            assert_eq!(strip_in_this_session(t), matches!(t, 9 | 10 | 11), "type {t}");
        }
    }

    #[test]
    fn qualifying_branch_doors() {
        let base = StripDoors {
            kind_6ea98c: 9,
            ..Default::default()
        };
        assert!(strip_arrives_to_drawing(&base));
        // `JG`: only positive values go to `FUN_0040c310`.
        assert!(strip_arrives_to_drawing(&StripDoors { sub_kind_6ea990: -1, ..base }));
        for p in [
            StripDoors { kind_6ea98c: 0, ..base },
            StripDoors { sub_kind_6ea990: 1, ..base },
            StripDoors { replay_4bc816: true, ..base },
            StripDoors { end_9fe42c: true, ..base },
            StripDoors { pit_4bc80c: true, ..base },
            StripDoors { name_4bc81c: true, ..base },
        ] {
            assert!(!strip_arrives_to_drawing(&p), "{p:?}");
        }
    }

    #[test]
    fn colors_and_strip_centered_are_from_original() {
        let color_and_alignment = |e: &StripInput, highlighted: bool| {
            let s = position_strip_is_time(e);
            let _ = highlighted;
            strip_to_controls(&s.elements, 320, 1, 0)
                .into_iter()
                .filter_map(|c| match c {
                    HudController::Text { color, alignment, .. } => Some((color, alignment)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut e = base();
        // Branch 0: the position yellow; the labels and times white; the difference red. All
        // centred (`Text_WriteTextShaddowCentreXRGB`, `FUN_0041a060/0041a2a0(.., 2)`).
        let white = ((0xff, 0xff, 0xff), Align::Center);
        let branch_0 = color_and_alignment(&e, false);
        assert_eq!(branch_0[0], ((0xff, 0xff, 0), Align::Center));
        assert!(branch_0[1..branch_0.len() - 1].iter().all(|c| *c == white), "{branch_0:?}");
        if e.counter_009fd6d4 > 0 && e.dat_004bc614 != -1 {
            assert_eq!(branch_0.last(), Some(&((0xff, 0, 0), Align::Center)));
        }
        // Branch of the highlighted car: another car is yellow; the player is (0xff, 0x32, 0).
        e.counter_4b06c0 = 5;
        assert_eq!(color_and_alignment(&e, true), [((0xff, 0xff, 0), Align::Center); 2]);
        e.highlighted.is_player = true;
        assert_eq!(color_and_alignment(&e, true), [((0xff, 0x32, 0), Align::Center); 2]);
    }

    #[test]
    fn player_alone_and_1_in_ranking() {
        let d = SessionDataToStrip {
            lap_time: 0,
            record: 0,
            record_splits: [-1, -1],
            player_best: -1,
            player_nn: 2,
            lap_2534: 0,
            flag_006c1a78: false,
            pause: false,
            counter_4b06c0: 0,
            counter_009fd6d4: 0,
            gates_208c_d_e: [true, false, false],
            last_at_gate_4bd994: None,
            reference_4bc614: None,
        };
        let e = player_strip_input(&d, PLAYER_ALONE_POSITION, CarInHighlight::player(PLAYER_ALONE_POSITION));
        assert_eq!((e.j_2558, e.highlighted.position_2558), (1, 1));
        assert_eq!(e.j_24f0, -1);
    }

    #[test]
    fn the_strip_draws_everything_the_original_draws() {
        let mut d = SessionDataToStrip {
            lap_time: 0,
            record: 0,
            record_splits: [-1, -1],
            player_best: -1,
            player_nn: 2,
            lap_2534: 0,
            flag_006c1a78: false,
            pause: false,
            counter_4b06c0: 7,
            counter_009fd6d4: 0,
            gates_208c_d_e: [true, false, false],
            last_at_gate_4bd994: None,
            reference_4bc614: None,
        };
        let e = player_strip_input(&d, PLAYER_ALONE_POSITION, CarInHighlight::player(PLAYER_ALONE_POSITION));
        let s = position_strip_is_time(&e);
        assert_eq!(s.counter_4b06c0, 6);
        let c = strip_to_controls(&s.elements, 320, 1, 0);
        // Position, icon (`FUN_004133e0(Cx - 0x82, 6, +0x5b4)`) and time.
        assert_eq!(c.len(), 3);
        assert!(
            matches!(&c[0], HudController::Text { x, text, .. } if *x == 320 - 0xb4 && text == "1")
        );
        assert_eq!(c[1], HudController::Icon { nn: 0, x: 320 - 0x82, y: 6 });
        // Branch 0, in qualifying before the 1st lap (no `J+0x24f0`, no number): the icon, TIME
        // and the lap time, and the 2nd pair (no gate passed: label `0x70e110` and
        // `DAT_004bc628`). The stopwatch does not run in the qualifyings: it is all the strip's.
        d.counter_4b06c0 = 0;
        let mut e = player_strip_input(&d, PLAYER_ALONE_POSITION, CarInHighlight::player(PLAYER_ALONE_POSITION));
        e.j_208c_d_e = [false; 3];
        let c = strip_to_controls(&position_strip_is_time(&e).elements, 320, 1, 0);
        assert_eq!(c[0], HudController::Icon { nn: 2, x: 320 - 0x82, y: 6 });
        let texts: Vec<(i32, i32, &str)> = c[1..]
            .iter()
            .filter_map(|c| match c {
                HudController::Text { x, y, text, .. } => Some((*x - 320, *y, text.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            [
                (0x37, 7, StripLabel::LapTime.text(0)),
                (0x37, 0x16, "0:00.00"),
                (0x91, 7, StripLabel::TimeSecondWithoutGate.text(0)),
                (0x91, 0x16, "-:--.--"),
            ]
        );
    }

    fn base() -> StripInput {
        StripInput {
            counter_4b06c0: 0,
            j_24f0: 3,
            j_2558: 4,
            j_5b4: 7,
            j_2078: 1234,
            j_208c_d_e: [false; 3],
            times_004bc624: [10, 20, 30],
            allowed_icon: true,
            flag_006c1a78: false,
            car_004bc634_2534: 0,
            highlighted: CarInHighlight {
                is_player: false,
                position_2558: 2,
                icon_5b4: 9,
                time_207c: 555,
            },
            counter_009fd6d4: 0,
            dat_004bd994: 0,
            dat_004bc614: -1,
            pause: false,
        }
    }

    #[test]
    fn branch_zero_without_gates_uses_index_1_and_label_0070e110() {
        let s = position_strip_is_time(&base());
        assert_eq!(s.elements.len(), 6);
        assert_eq!(s.elements[0].x, -0xb4);
        assert_eq!(s.elements[1].x, -0x82);
        assert_eq!(s.elements[3].content, StripContent::Time(1234)); // J+0x2078
        assert_eq!((s.elements[3].x, s.elements[3].y), (0x37, 0x16));
        assert_eq!(
            s.elements[4].content,
            StripContent::Label(StripLabel::TimeSecondWithoutGate)
        );
        assert_eq!(s.elements[5].content, StripContent::Time(20)); // DAT_004bc624[1]
        assert_eq!(s.elements[5].x, 0x91);
    }

    #[test]
    fn strip_labels_per_language() {
        assert_eq!(StripLabel::LapTime.text(0), "TIME");
        assert_eq!(StripLabel::LapTime.text(1), "TEMPS");
        assert_eq!(StripLabel::LapTime.text(2), "ZEIT");
        assert_eq!(StripLabel::LapTime.text(3), "TIEMPO");
        assert_eq!(StripLabel::LapTime.text(5), "TEMPO");
        assert_eq!(StripLabel::TimeSecondWithoutGate.text(3), "PARCIAL 1");
        assert_eq!(StripLabel::TimeSecondGate2.text(2), "SPLITZEIT 2");
        assert_eq!(StripLabel::TimeSecondArrival.text(5), "CHEGADA");
        assert_eq!(StripLabel::TimeSecondArrival.text(9), "CHEGADA");
    }

    fn data() -> SessionDataToStrip {
        SessionDataToStrip {
            lap_time: 4321,
            record: 99,
            record_splits: [33, 66],
            player_best: 777,
            player_nn: 2,
            lap_2534: 3,
            flag_006c1a78: true,
            pause: true,
            counter_4b06c0: 5,
            counter_009fd6d4: 8,
            gates_208c_d_e: [true, true, false],
            last_at_gate_4bd994: Some(1500),
            reference_4bc614: None,
        }
    }

    #[test]
    fn from_session_session_copy_data() {
        let e = StripInput::from_session(&data());
        assert_eq!(e.j_2078, 4321);
        assert_eq!(e.times_004bc624, [99, 33, 66]);
        assert_eq!(e.car_004bc634_2534, 3);
        assert!(e.flag_006c1a78);
        assert!(e.pause);
        assert_eq!(e.counter_4b06c0, 5);
        assert_eq!(e.counter_009fd6d4, 8);
    }

    #[test]
    fn from_session_takes_the_gates_and_the_difference_from_the_hud() {
        let e = StripInput::from_session(&data());
        assert_eq!(e.j_24f0, 777);
        assert_eq!((e.j_2558, e.j_5b4), (0, 2));
        assert!(e.allowed_icon);
        // `J+0x208c/d/e` and `DAT_004bd994/4bc614` from the HUD state (`None` = the original's `-1`).
        assert_eq!(e.j_208c_d_e, [true, true, false]);
        assert_eq!((e.dat_004bd994, e.dat_004bc614), (1500, -1));
        assert_eq!(
            e.highlighted,
            CarInHighlight {
                is_player: true,
                position_2558: 0,
                icon_5b4: 0,
                time_207c: 0,
            }
        );
        // Gates 1 and 2 passed, the finish not: the 2nd pair is gate 2's (`0x70e210`, `DAT_004bc62c`).
        assert_eq!(strip_time_second(e.j_208c_d_e), Some((StripLabel::TimeSecondGate2, 2)));
    }

    #[test]
    fn from_session_feeds_strip_with_number_and_icon_after_1a_lap() {
        let mut d = data();
        d.counter_4b06c0 = 0;
        let s = position_strip_is_time(&StripInput::from_session(&d));
        assert!(s
            .elements
            .iter()
            .any(|el| el.content == StripContent::Time(4321)));
        // With a best lap (`J+0x24f0 != -1`): number + icon (`DAT_006c9530 == 0`) + label and lap
        // time + the 2nd pair (gate 2); no difference (`DAT_004bc614 = -1`).
        assert_eq!(s.elements.len(), 6);
        // Without a best lap yet: the number goes, the icon stays.
        d.player_best = -1;
        let s = position_strip_is_time(&StripInput::from_session(&d));
        assert_eq!(s.elements.len(), 5);
        assert!(matches!(s.elements[0].content, StripContent::Icon { .. }));
    }

    #[test]
    fn without_24f0_nor_icon_omits_number_and_icon() {
        let mut e = base();
        e.j_24f0 = -1;
        e.allowed_icon = false; // DAT_006c9530 != 0
        assert_eq!(position_strip_is_time(&e).elements.len(), 4);
    }

    #[test]
    fn second_time_index_by_flags_208c_d_e() {
        assert_eq!(strip_time_second([false, false, true]).unwrap().1, 0); // 0070ad10
        assert_eq!(strip_time_second([true, true, true]).unwrap().1, 0);
        assert_eq!(strip_time_second([false, true, false]).unwrap().1, 2); // 0070e210
                                                                                // 208c != 0 with
                                                                                // 208d == 208e ==
                                                                                // 0: garbage index
                                                                                // in the binary ->
                                                                                // no second time.
        assert_eq!(strip_time_second([true, false, false]), None);
        let mut e = base();
        e.j_208c_d_e = [true, false, false];
        assert_eq!(position_strip_is_time(&e).elements.len(), 4);
    }

    #[test]
    fn arm_counter_4b06c0_with_100() {
        let mut e = base();
        e.flag_006c1a78 = true; // DAT_006c1a78 != 0
        e.car_004bc634_2534 = 1;
        assert_eq!(position_strip_is_time(&e).counter_4b06c0, 0);
        e.car_004bc634_2534 = 2; // DAT_004bc634+0x2534 > 1
        assert_eq!(position_strip_is_time(&e).counter_4b06c0, 100);
    }

    #[test]
    fn branch_not_zero_color_is_decrement_outside_pause() {
        let mut e = base();
        e.counter_4b06c0 = 50;
        let s = position_strip_is_time(&e);
        assert_eq!(s.counter_4b06c0, 49); // DAT_00706255 == 0
        assert_eq!(s.elements.len(), 3);
        assert!(s.elements.iter().all(|x| x.color == Some(0xff))); // c != J
        assert_eq!((s.elements[2].x, s.elements[2].y), (100, 9)); // c+0x207c
        e.highlighted.is_player = true;
        e.pause = true;
        let s = position_strip_is_time(&e);
        assert_eq!(s.counter_4b06c0, 50);
        assert_eq!(s.elements[0].color, Some(0x32)); // c == J
    }

    #[test]
    fn difference_blinks_and_decrements_009fd6d4() {
        let mut e = base();
        e.dat_004bd994 = 500;
        e.dat_004bc614 = 450;
        e.counter_009fd6d4 = 150;
        let s = position_strip_is_time(&e);
        assert!(!s
            .elements
            .iter()
            .any(|x| matches!(x.content, StripContent::Difference(_))));
        assert_eq!(s.counter_009fd6d4, 149);
        e.counter_009fd6d4 = 145;
        let s = position_strip_is_time(&e);
        let d = s.elements.last().unwrap();
        assert_eq!(d.content, StripContent::Difference(50)); // 004bd994 − 004bc614
        assert_eq!((d.x, d.y), (0, 0x5f));
        e.counter_009fd6d4 = 50;
        e.dat_004bc614 = -1;
        let s = position_strip_is_time(&e);
        assert!(!s
            .elements
            .iter()
            .any(|x| matches!(x.content, StripContent::Difference(_))));
        e.pause = true;
        assert_eq!(position_strip_is_time(&e).counter_009fd6d4, 50);
    }
}
