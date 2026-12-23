//! The Challenge ribbon (type 2, `FUN_0041cc80`, called by `FUN_00406f00` after the car panel).
//!
//! Three lines, 50 pixels apart, that scroll behind a 32-pixel window at the top of the screen
//! (`FUN_0044ffb0(0, 0, w, 32.0, 512.0)`): the car in front (`y = 4a92c0 + 10`), the player (`+
//! 0x3c`) and the car behind (`+ 0x6e`).
//!
//! The original has no frame limiter, so the ribbon moved faster the more frames the machine drew.
//! Here it moves once per `RaceFrame` (30 per second), like the 24 Hours overlay bars: an
//! improvement over the original.

use crate::race_hud::{Align, HudController, HudFont, HUD_WHITE};
use crate::overlay_24h::OverlayCar;

/// `0x4a1724` → `0x70ae10` (`FUN_00463600` `0x463ac9`).
pub const FINISHED_TEXT: &str = "#FINISHED|ARRIVEE|BEENDET|FIN|FINE|CHEGADA";
/// `0x4a1334` → `0x70c910` (`0x463be7`).
pub const PIT_TEXT_STOP: &str = "#PIT STOP|ARRET AUX STANDS|BOXEN|PARADA EN BOXES|SOSTA AI BOX|BOX";
/// The window height (`FUN_0044ffb0(.., 0x42000000 = 32.0, ..)`).
pub const WINDOW_HEIGHT: i32 = 32;
/// The yellow of the places (`FUN_0048f150(.., -1, -1, 0)`).
const YELLOW: (u8, u8, u8) = (0xff, 0xff, 0);

/// `DAT_004a92c0`, `DAT_004a92ac`, `DAT_004a9368` e `DAT_004a9378`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RibbonState {
    pub y_92c0: i32,
    pub direction_92ac: i32,
    pub wait_9368: i32,
    pub steps_9378: i32,
}

impl Default for RibbonState {
    /// `FUN_00427200` (type 2 setup in `FUN_004235d0`): `4a92c0 = −0x3c`, `4a92ac = 0`.
    fn default() -> Self {
        Self {
            y_92c0: -0x3c,
            direction_92ac: 0,
            wait_9368: 0x3c,
            steps_9378: 0,
        }
    }
}

/// What the ribbon reads.
#[derive(Debug, Clone, Copy)]
pub struct RibbonInput<'a> {
    /// `DAT_004bd988` (index in the table).
    pub camera: usize,
    pub cars: &'a [OverlayCar],
    /// `DAT_004bd998[place]` (`4bd994[p]` is `[p − 1]` and `4bd99c[p]` is `[p + 1]`).
    pub table_4bd998: &'a [Option<usize>],
    /// `DAT_006c235c`.
    pub n_6c235c: usize,
    /// `DAT_00706255`.
    pub pause_706255: bool,
    /// `DAT_006c9f8c`.
    pub cx: i32,
    /// `DAT_006eabd0`: the driver name.
    pub name_6eabd0: &'a str,
    pub language: u8,
    /// How many new `RaceFrame`s since the last ribbon: `FUN_0041cba0` runs once per each (0 = the
    /// ribbon stays where it was).
    pub steps: u32,
}

/// `FUN_0041cba0`: the ribbon movement (not while paused).
pub fn move_(s: &mut RibbonState, has_front: bool, has_behind: bool, pause: bool) {
    if pause {
        return;
    }
    if s.wait_9368 < 1 {
        s.y_92c0 += if s.direction_92ac == 1 { 10 } else { -10 };
        s.steps_9378 -= 1;
        if s.steps_9378 == 0 {
            if s.y_92c0 == -0x3c {
                if s.direction_92ac != 0 || has_behind {
                    if s.direction_92ac == 1 && !has_front {
                        s.direction_92ac = 0;
                    }
                } else {
                    s.direction_92ac = 1;
                }
            } else if s.y_92c0 + 0x3c < 1 {
                if s.y_92c0 + 0x3c < 0 {
                    s.direction_92ac = 1;
                }
            } else {
                s.direction_92ac = 0;
            }
            s.wait_9368 = 0x3c;
        }
    } else {
        s.wait_9368 -= 1;
        if s.wait_9368 == 0 {
            s.steps_9378 = 5;
        }
    }
}

/// The distance (`(a − b)·0x5c`, absolute value, `·0xb11fd3b9 >> 39`): in metres up to 1000, then
/// in kilometres.
pub fn distance_text(a_264c: i32, b_264c: i32, sign: char) -> String {
    let d = a_264c.wrapping_sub(b_264c).wrapping_mul(0x5c);
    let s = d >> 31;
    let d = (d ^ s).wrapping_sub(s);
    let s = d >> 31;
    let mut m = (((u64::from((d ^ s) as u32) * 0xb11f_d3b9) >> 0x27) as u32 as i32) ^ s;
    if m < 1000 {
        if m > 0x14 {
            let s = m >> 31;
            m = ((((u64::from((m ^ s) as u32) * 0x6666_6667) >> 0x21) as u32 as i32) ^ s) * 5;
        }
        format!("{sign}{m} M")
    } else {
        format!("{sign}{:.1} KM", f64::from(m as f32 / 1000.0))
    }
}

/// `FUN_0041cba0` + `FUN_0041cc80`: the ribbon commands, between a `Crop` of the top window and its
/// end.
pub fn ribbon(s: &mut RibbonState, e: &RibbonInput) -> Vec<HudController> {
    let car = |i: usize| e.cars.get(i).copied().unwrap_or_default();
    let p = car(e.camera).position_2558;
    let place = |q: i64| usize::try_from(q).ok().and_then(|q| e.table_4bd998.get(q).copied().flatten());
    let front = if p < 2 { None } else { place(i64::from(p) - 1) };
    let behind = if (p as i64) < e.n_6c235c as i64 { place(i64::from(p) + 1) } else { None };
    for _ in 0..e.steps {
        move_(s, front.is_some(), behind.is_some(), e.pause_706255);
    }
    let language = |t: &str| crate::pause_menu::language_section(t, e.language).replace('#', "");
    let text = |x, y, text: String, font, alignment, color| HudController::Text {
        x,
        y,
        text,
        font,
        alignment,
        color,
        alpha: 0xff,
    };
    let (cx, y0) = (e.cx, s.y_92c0);
    let own = place(i64::from(p)).map(car).unwrap_or_default();
    let mut v = vec![HudController::Crop { height: Some(WINDOW_HEIGHT) }];
    if let Some(a) = front {
        let a = car(a);
        let y = y0 + 10;
        v.push(text(cx - 0x7d, y, (p - 1).to_string(), HudFont::Stopwatch, Align::Right, YELLOW));
        v.push(HudController::Icon { nn: a.nn_5b4, x: cx - 0x6e, y });
        let t = if a.race_done_513 {
            language(FINISHED_TEXT)
        } else if a.in_lane_1ea0 {
            language(PIT_TEXT_STOP)
        } else {
            distance_text(a.distance_264c, own.distance_264c, '+')
        };
        v.push(text(cx + 0x1e, y, t, HudFont::Stopwatch, Align::Left, HUD_WHITE));
    }
    v.push(text(cx - 0x7d, y0 + 0x3c, p.to_string(), HudFont::Stopwatch, Align::Right, YELLOW));
    v.push(HudController::Icon { nn: own.nn_5b4, x: cx - 0x6e, y: y0 + 0x3c });
    v.push(text(cx + 0x1e, y0 + 0x45, e.name_6eabd0.to_string(), HudFont::Split, Align::Left, HUD_WHITE));
    if let Some(b) = behind {
        let b = car(b);
        let y = y0 + 0x6e;
        v.push(text(cx - 0x7d, y, (p + 1).to_string(), HudFont::Stopwatch, Align::Right, YELLOW));
        v.push(HudController::Icon { nn: b.nn_5b4, x: cx - 0x6e, y });
        let t = if b.in_lane_1ea0 {
            language(PIT_TEXT_STOP)
        } else {
            distance_text(own.distance_264c, b.distance_264c, '-')
        };
        v.push(text(cx + 0x1e, y, t, HudFont::Stopwatch, Align::Left, HUD_WHITE));
    }
    v.push(HudController::Crop { height: None });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_comes_in_meters_5_in_5_or_in_km() {
        // 0x5c·0xb11fd3b9/2^39 ≈ 0,4973: 40 u → 19 m; 100 u → 49 → 45 m.
        assert_eq!(distance_text(40, 0, '+'), "+19 M");
        assert_eq!(distance_text(0, 100, '-'), "-45 M");
        // 1989 m → 1,989 → «%.01f» = 2.0.
        assert_eq!(distance_text(4000, 0, '+'), "+2.0 KM");
    }

    #[test]
    fn ribbon_wait_60_and_moves_5_10_in_10() {
        let mut s = RibbonState::default();
        for _ in 0..0x3c {
            move_(&mut s, true, true, false);
        }
        assert_eq!((s.wait_9368, s.steps_9378, s.y_92c0), (0, 5, -0x3c));
        for _ in 0..5 {
            move_(&mut s, true, true, false);
        }
        assert_eq!((s.y_92c0, s.direction_92ac, s.wait_9368), (-0x6e, 1, 0x3c));
        for _ in 0..0x3c + 5 {
            move_(&mut s, true, true, false);
        }
        assert_eq!((s.y_92c0, s.direction_92ac), (-0x3c, 1));
        move_(&mut s, true, true, true);
        assert_eq!(s.wait_9368, 0x3c);
    }

    #[test]
    fn ribbon_shows_of_front_player_and_of_behind_inside_crop() {
        let c = |pos, nn, d| OverlayCar { position_2558: pos, nn_5b4: nn, distance_264c: d, ..Default::default() };
        let mut cars = vec![c(2, 7, 1000), c(1, 8, 1040), c(3, 9, 900)];
        cars[2].in_lane_1ea0 = true;
        let table = [None, Some(1), Some(0), Some(2)];
        let e = RibbonInput {
            camera: 0,
            cars: &cars,
            table_4bd998: &table,
            n_6c235c: 3,
            pause_706255: false,
            cx: 320,
            name_6eabd0: "DUKE",
            language: 0,
            steps: 1,
        };
        let mut s = RibbonState::default();
        let v = ribbon(&mut s, &e);
        assert_eq!(v.first(), Some(&HudController::Crop { height: Some(32) }));
        assert_eq!(v.last(), Some(&HudController::Crop { height: None }));
        let t: Vec<(i32, i32, &str)> = v
            .iter()
            .filter_map(|c| match c {
                HudController::Text { x, y, text, .. } => Some((*x, *y, text.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            t,
            vec![
                (320 - 0x7d, -0x3c + 10, "1"),
                (320 + 0x1e, -0x3c + 10, "+19 M"),
                (320 - 0x7d, 0, "2"),
                (320 + 0x1e, 9, "DUKE"),
                (320 - 0x7d, 0x32, "3"),
                (320 + 0x1e, 0x32, "PIT STOP"),
            ]
        );
        assert!(v.contains(&HudController::Icon { nn: 8, x: 320 - 0x6e, y: -0x32 }));
        let wait = s.wait_9368;
        // No new `RaceFrame` (more frames than steps): the ribbon does not move.
        ribbon(&mut s, &RibbonInput { steps: 0, ..e });
        assert_eq!(s.wait_9368, wait);
        ribbon(&mut s, &RibbonInput { steps: 3, ..e });
        assert_eq!(s.wait_9368, wait - 3);
    }
}
