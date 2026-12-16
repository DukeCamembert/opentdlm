//! The top overlay of the 24 Hours (`FUN_0041a510(DAT_004bd988)`, called by `FUN_0041d5e0` before
//! the car panel).
//!
//! A black strip (`SetAlpha(1, 0xc8)`, `Tile(0, 0, w, 4b05d8 + 0x3c)`) that comes down from the
//! top, stays and goes up again (`4b05d8` from −0x3c to 0, 2 per frame), with one of three things:
//! - the standings (when the camera car enters sector 1);
//! - the gap to the car in front or behind;
//! - the fastest lap.

use crate::race_hud::{
    difference_41a2a0, time_41a060, Align, HudController, HudFont, HUD_WHITE, NUMBER_ORANGE,
};

/// What the overlay reads from each car of table `DAT_004bd410` (by index, `car+0x14`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverlayCar {
    /// `DAT_009fe438[i·3]`: the current sector (0, 1 or 2).
    pub sector_9fe438: i32,
    /// `DAT_009fe43c[i·3]`: `+0x2540` at the last sector gate.
    pub time_9fe43c: i32,
    /// `+0x2534`: the lap.
    pub lap_2534: i32,
    /// `+0x2558`: the place.
    pub position_2558: i32,
    /// `+0x5b4`: the model `nn` (the icon and the name).
    pub nn_5b4: i32,
    /// `+0x512`.
    pub far_512: bool,
    /// `+0x513`.
    pub race_done_513: bool,
    /// `+0x514`.
    pub quit_514: bool,
    /// `+0x264c`: the total distance (the Challenge ribbon, `FUN_0041cc80`).
    pub distance_264c: i32,
    /// `+0x1ea0 & 0x40`: in the pit lane (the Challenge ribbon).
    pub in_lane_1ea0: bool,
}

/// What the overlay reads in this frame.
#[derive(Debug, Clone, Copy)]
pub struct OverlayInput<'a> {
    /// The index of `DAT_004bd988` (the camera car) in the table.
    pub camera: usize,
    /// `+0x253c` of the camera car.
    pub camera_lap_253c: i32,
    /// The cars of the table, by index.
    pub cars: &'a [OverlayCar],
    /// `DAT_004bd998[place]` = index of the car (`DAT_004bd994[p]` is `[p − 1]`).
    pub table_4bd998: &'a [Option<usize>],
    /// `DAT_006c235c`: the number of cars.
    pub n_6c235c: usize,
    /// `DAT_006c1a98` on (the `CarGateHit` counter differs from what the HUD already read).
    pub more_fast_6c1a98: bool,
    /// `DAT_006c1a9c`: the index of the car with the fastest lap.
    pub car_6c1a9c: i32,
    /// `DAT_006c1a94`: its time.
    pub time_6c1a94: i32,
    /// `DAT_00706255`: the pause.
    pub pause_706255: bool,
    /// `DAT_006c9f98`: the screen width.
    pub w: i32,
    /// `DAT_006c9fc8`: the language.
    pub language: u8,
    /// `DAT_006eac30`: the track (`% 10 == 7` multiplies the times by 1.9).
    pub track_6eac30: i32,
    /// `*(char *)(DAT_006fb734 + 0x244)`: the width of «8» in font `0x6fb734`.
    pub width_8: i8,
}

/// `DAT_004b05c4..DAT_004b06b0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayState {
    /// `4b05c4`: the sector of the camera car in the previous frame.
    pub sector_05c4: i32,
    /// `4b05c8`: the remaining frames (0 = hidden).
    pub time_05c8: i32,
    /// `4b05cc`: the car in the camera car's place (`4bd998[p]`).
    pub car_05cc: usize,
    /// `4b05d0`: the car in front (`4bd994[p]`).
    pub car_05d0: usize,
    /// `4b05d4`: the gap.
    pub difference_05d4: i32,
    /// `4b05d8`: the height of the strip minus 0x3c (−0x3c = hidden, 0 = fully down).
    pub y_05d8: i32,
    /// `4b05dc[0x30]`: the standings taken on entering sector 1 (table indices).
    pub order_05dc: [usize; 0x30],
    /// `4b069c`: the 1st place of the page.
    pub page_069c: usize,
    /// `4b06a0`: the time of the fastest lap.
    pub time_06a0: i32,
    /// `4b06a4`: its car.
    pub car_06a4: i32,
    /// `4b06a8`: showing the fastest lap.
    pub more_fast_06a8: bool,
    /// `4b06ac`: the place of the car in front.
    pub place_06ac: i32,
    /// `4b06b0`: the place of the other one.
    pub place_06b0: i32,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            sector_05c4: 0,
            time_05c8: 0,
            car_05cc: 0,
            car_05d0: 0,
            difference_05d4: 0,
            y_05d8: 0,
            order_05dc: [0; 0x30],
            page_069c: 0,
            time_06a0: 0,
            car_06a4: 0,
            more_fast_06a8: false,
            place_06ac: 0,
            place_06b0: 0,
        }
    }
}

impl OverlayState {
    /// `FUN_0040ce60`: `4b06a8 = 0`, `4b05c4 = 0`, `4b05c8 = 0`.
    pub fn restore(&mut self) {
        self.more_fast_06a8 = false;
        self.sector_05c4 = 0;
        self.time_05c8 = 0;
    }
}

/// What one frame of the overlay gives.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OverlayOutput {
    pub controls: Vec<HudController>,
    /// The `DAT_006c1a98 = 0` of this frame (the fastest lap was read).
    pub read_6c1a98: bool,
}

/// The sliding of the strip (the same in the three branches): not while paused.
fn slide(s: &mut OverlayState, pause: bool) {
    if pause {
        return;
    }
    if s.time_05c8 < 0xb5 || s.y_05d8 > -1 {
        if s.time_05c8 < 0x5a && s.y_05d8 > -0x3c {
            s.y_05d8 -= 2;
        }
    } else {
        s.y_05d8 += 2;
    }
}

/// `FUN_0041a510`: one frame. `name(nn)` is name 2 of the model (`car+0x5f8`) and `width(font,
/// text)` the text width.
pub fn overlay(
    s: &mut OverlayState,
    e: &OverlayInput,
    name: &dyn Fn(i32) -> String,
    width: &dyn Fn(HudFont, &str) -> i32,
) -> OverlayOutput {
    let mut output = OverlayOutput::default();
    let car = |i: usize| e.cars.get(i).copied().unwrap_or_default();
    let cam = car(e.camera);
    let mut sector = s.sector_05c4;
    if s.time_05c8 == 0 {
        if !e.more_fast_6c1a98 {
            sector = cam.sector_9fe438;
            if sector == s.sector_05c4 {
            } else if sector == 1 {
                if e.camera_lap_253c > 1 {
                    for k in 0..e.n_6c235c.min(0x30) {
                        if let Some(i) = e.table_4bd998.get(k + 1).copied().flatten() {
                            s.order_05dc[k] = i;
                        }
                    }
                    s.page_069c = 0;
                    s.y_05d8 = -0x3c;
                    s.time_05c8 = 0xf0;
                }
            } else {
                let p = cam.position_2558;
                if p == 1 {
                    s.sector_05c4 = sector;
                    s.more_fast_06a8 = false;
                    return output;
                }
                s.difference_05d4 = cam.time_9fe43c;
                // Outside the table (`+0x2558` before the 1st classification is `0x7fffffff`) the
                // original reads memory out of bounds; here nothing is drawn.
                let place = |q: i64| {
                    usize::try_from(q)
                        .ok()
                        .and_then(|q| e.table_4bd998.get(q).copied().flatten())
                };
                let (Some(a), Some(b)) = (place(i64::from(p) - 1), place(i64::from(p))) else {
                    s.sector_05c4 = sector;
                    s.more_fast_06a8 = false;
                    return output;
                };
                let (ca, cb) = (car(a), car(b));
                if cb.lap_2534 != ca.lap_2534 || cb.sector_9fe438 != ca.sector_9fe438 {
                    s.sector_05c4 = sector;
                    s.car_05cc = b;
                    s.car_05d0 = a;
                    s.more_fast_06a8 = false;
                    return output;
                }
                s.place_06ac = ca.position_2558;
                s.place_06b0 = cb.position_2558;
                let other = if e.camera == a { cb.time_9fe43c } else { ca.time_9fe43c };
                s.difference_05d4 -= other;
                s.y_05d8 = -0x3c;
                s.time_05c8 = 299;
                s.car_05d0 = a;
                s.car_05cc = b;
            }
            s.more_fast_06a8 = false;
        } else {
            s.y_05d8 = -0x3c;
            s.car_06a4 = e.car_6c1a9c;
            s.time_06a0 = e.time_6c1a94;
            output.read_6c1a98 = true;
            s.more_fast_06a8 = true;
            s.time_05c8 = 0xf0;
        }
    }
    if s.time_05c8 > 0 {
        slide(s, e.pause_706255);
        s.sector_05c4 = sector;
        let v = &mut output.controls;
        v.push(HudController::Rectangle {
            x: 0,
            y: 0,
            width: e.w,
            height: s.y_05d8 + 0x3c,
            color: (0, 0, 0),
            alpha: 0xc8,
        });
        let text = |x, y, text: String, font, alignment, color| HudController::Text {
            x,
            y,
            text,
            font,
            alignment,
            color,
            alpha: 0xff,
        };
        // `FUN_0048f3b0`: centred on `round(DAT_006ee088)` (the screen width).
        let centered = |y, t: String, font, color| {
            let x = (e.w - width(font, &t)) >> 1;
            text(x, y, t, font, Align::Left, color)
        };
        if s.more_fast_06a8 {
            let t = crate::pause_menu::language_section(crate::race_hud::NEW_TEXT_FASTEST_LAP, e.language)
                .replace('#', "");
            v.push(centered(s.y_05d8 + 1, t, HudFont::Stopwatch, NUMBER_ORANGE));
            let c = usize::try_from(s.car_06a4).map(car).unwrap_or_default();
            if e.w < 700 {
                v.push(centered(s.y_05d8 + 0x20, name(c.nn_5b4), HudFont::Split, HUD_WHITE));
            } else {
                v.push(centered(s.y_05d8 + 0x13, name(c.nn_5b4), HudFont::Stopwatch, HUD_WHITE));
            }
            v.push(text(
                e.w - 10,
                s.y_05d8 + 0x13,
                time_41a060(s.time_06a0, e.track_6eac30),
                HudFont::Stopwatch,
                Align::Right,
                HUD_WHITE,
            ));
            v.push(HudController::Icon {
                nn: c.nn_5b4,
                x: 10,
                y: s.y_05d8 + 0x14,
            });
            if !e.pause_706255 {
                s.time_05c8 -= 1;
            }
        } else if sector == 1 {
            let (mut x, mut y) = (10, 3);
            let mut i = s.page_069c;
            let end = s.page_069c + 6;
            loop {
                let k = s.order_05dc.get(i).copied().unwrap_or(0);
                let c = car(k);
                let color = if k == e.camera {
                    (0xff, 0xff, 0)
                } else if !c.quit_514 && (!c.far_512 || c.race_done_513) {
                    HUD_WHITE
                } else {
                    (0xff, 0, 0)
                };
                let t = format!("{} - {}", i + 1, name(c.nn_5b4));
                v.push(text(x, s.y_05d8 + y, t, HudFont::Split, Align::Left, color));
                y += 0x14;
                if y == 0x3f {
                    x = (e.w >> 1) + 10;
                    y = 3;
                }
                i += 1;
                if i == end || i == e.n_6c235c {
                    break;
                }
            }
            if !e.pause_706255 {
                s.time_05c8 -= 1;
                if s.time_05c8 == 0x5a && end < e.n_6c235c {
                    s.time_05c8 = 0xb4;
                    s.page_069c = end;
                }
            }
        } else {
            v.push(text(
                e.w >> 1,
                s.y_05d8 + 0xe,
                difference_41a2a0(s.difference_05d4, e.track_6eac30),
                HudFont::Stopwatch,
                Align::Center,
                HUD_WHITE,
            ));
            v.push(text(
                10,
                s.y_05d8 + 9,
                s.place_06ac.to_string(),
                HudFont::Arrows,
                Align::Left,
                NUMBER_ORANGE,
            ));
            let two_8 = e.width_8.wrapping_mul(2);
            v.push(text(
                e.w - i32::from(two_8) - 10,
                s.y_05d8 + 9,
                s.place_06b0.to_string(),
                HudFont::Arrows,
                Align::Left,
                NUMBER_ORANGE,
            ));
            v.push(HudController::Icon {
                nn: car(s.car_05d0).nn_5b4,
                x: i32::from(two_8.wrapping_add(0x14)),
                y: s.y_05d8 + 0xf,
            });
            v.push(HudController::Icon {
                nn: car(s.car_05cc).nn_5b4,
                x: e.w - 0x94 - i32::from(two_8),
                y: s.y_05d8 + 0xf,
            });
            if !e.pause_706255 {
                s.time_05c8 -= 1;
            }
        }
        return output;
    }
    s.sector_05c4 = sector;
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(cars: &'a [OverlayCar], table: &'a [Option<usize>]) -> OverlayInput<'a> {
        OverlayInput {
            camera: 0,
            camera_lap_253c: 2,
            cars,
            table_4bd998: table,
            n_6c235c: cars.len(),
            more_fast_6c1a98: false,
            car_6c1a9c: 0,
            time_6c1a94: 0,
            pause_706255: false,
            w: 640,
            language: 0,
            track_6eac30: 1,
            width_8: 12,
        }
    }

    fn wide(_f: HudFont, t: &str) -> i32 {
        10 * t.chars().count() as i32
    }

    fn name(nn: i32) -> String {
        format!("EQUIPA {nn}")
    }

    #[test]
    fn times_follow_fun_0041a060_and_fun_0041a2a0() {
        assert_eq!(time_41a060(2164, 1), "1:12.13");
        assert_eq!(time_41a060(-5, 1), "-:--.--");
        assert_eq!(time_41a060(18000, 1), "10:00.00");
        assert_eq!(time_41a060(180, 7), "0:11.36");
        assert_eq!(time_41a060(180, 17), "0:11.36");
        assert_eq!(difference_41a2a0(30, 1), "+0:01.00");
        assert_eq!(difference_41a2a0(-30, 1), "-0:01.00");
        assert_eq!(difference_41a2a0(-1, 1), "-:--.--");
        assert_eq!(difference_41a2a0(-2, 1), "-0:00.07");
        assert_eq!(difference_41a2a0(18000, 1), "+10:00.00");
    }

    #[test]
    fn difference_appears_in_sector_2_with_car_of_front_in_same_sector() {
        let cars = [
            OverlayCar { sector_9fe438: 2, time_9fe43c: 900, lap_2534: 3, position_2558: 2, nn_5b4: 2, ..Default::default() },
            OverlayCar { sector_9fe438: 2, time_9fe43c: 870, lap_2534: 3, position_2558: 1, nn_5b4: 5, ..Default::default() },
        ];
        let table = [None, Some(1), Some(0)];
        let mut s = OverlayState { sector_05c4: 1, ..Default::default() };
        let r = overlay(&mut s, &input(&cars, &table), &name, &wide);
        assert_eq!((s.time_05c8, s.difference_05d4, s.sector_05c4), (298, 30, 2));
        assert_eq!((s.car_05d0, s.car_05cc, s.place_06ac, s.place_06b0), (1, 0, 1, 2));
        assert!(r.controls.contains(&HudController::Rectangle { x: 0, y: 0, width: 640, height: 2, color: (0, 0, 0), alpha: 0xc8 }));
        assert!(r.controls.iter().any(|c| matches!(c, HudController::Text { x: 320, text, alignment: Align::Center, .. } if text == "+0:01.00")));
        assert!(r.controls.contains(&HudController::Icon { nn: 5, x: 44, y: -0x3a + 0xf }));
        assert!(r.controls.contains(&HudController::Icon { nn: 2, x: 640 - 0x94 - 24, y: -0x3a + 0xf }));
        let mut maximum = s.y_05d8;
        while s.time_05c8 > 0 {
            overlay(&mut s, &input(&cars, &table), &name, &wide);
            maximum = maximum.max(s.y_05d8);
        }
        assert_eq!((maximum, s.y_05d8), (0, -0x3c));
    }

    #[test]
    fn in_first_or_with_of_front_in_another_lap_has_no_strip() {
        let mut cars = [
            OverlayCar { sector_9fe438: 2, lap_2534: 3, position_2558: 1, ..Default::default() },
            OverlayCar { sector_9fe438: 2, lap_2534: 4, position_2558: 2, ..Default::default() },
        ];
        let table = [None, Some(0), Some(1)];
        let mut s = OverlayState::default();
        assert!(overlay(&mut s, &input(&cars, &table), &name, &wide).controls.is_empty());
        assert_eq!((s.time_05c8, s.sector_05c4), (0, 2));
        cars[0].position_2558 = 2;
        let table = [None, Some(1), Some(0)];
        let mut s = OverlayState::default();
        assert!(overlay(&mut s, &input(&cars, &table), &name, &wide).controls.is_empty());
        assert_eq!((s.car_05d0, s.car_05cc), (1, 0));
    }

    #[test]
    fn in_sector_1_standings_exits_in_pages_6() {
        let cars: Vec<OverlayCar> = (0..8)
            .map(|i| OverlayCar { sector_9fe438: 1, position_2558: i + 1, nn_5b4: i, far_512: i == 3, ..Default::default() })
            .collect();
        let table: Vec<Option<usize>> = std::iter::once(None).chain((0..8).map(Some)).collect();
        let mut s = OverlayState::default();
        let r = overlay(&mut s, &input(&cars, &table), &name, &wide);
        let lines: Vec<(i32, i32, &str, (u8, u8, u8))> = r
            .controls
            .iter()
            .filter_map(|c| match c {
                HudController::Text { x, y, text, color, .. } => Some((*x, *y, text.as_str(), *color)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0], (10, -0x3a + 3, "1 - EQUIPA 0", (0xff, 0xff, 0)));
        assert_eq!(lines[2], (10, -0x3a + 0x2b, "3 - EQUIPA 2", HUD_WHITE));
        assert_eq!(lines[3], (330, -0x3a + 3, "4 - EQUIPA 3", (0xff, 0, 0)));
        assert_eq!(s.time_05c8, 0xef);
        while s.page_069c == 0 {
            overlay(&mut s, &input(&cars, &table), &name, &wide);
        }
        assert_eq!((s.page_069c, s.time_05c8), (6, 0xb4));
        let r = overlay(&mut s, &input(&cars, &table), &name, &wide);
        assert_eq!(r.controls.iter().filter(|c| matches!(c, HudController::Text { .. })).count(), 2);
    }

    #[test]
    fn lap_more_fast_reads_6c1a98_and_shows_name_and_time() {
        let cars = [OverlayCar { nn_5b4: 9, ..Default::default() }; 2];
        let table = [None, Some(0), Some(1)];
        let mut e = input(&cars, &table);
        e.more_fast_6c1a98 = true;
        e.car_6c1a9c = 1;
        e.time_6c1a94 = 2164;
        let mut s = OverlayState::default();
        let r = overlay(&mut s, &e, &name, &wide);
        assert!(r.read_6c1a98);
        assert_eq!((s.time_05c8, s.car_06a4, s.time_06a0), (0xef, 1, 2164));
        let texts: Vec<&str> = r
            .controls
            .iter()
            .filter_map(|c| match c {
                HudController::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["NEW FASTEST LAP", "EQUIPA 9", "1:12.13"]);
        assert!(r.controls.contains(&HudController::Icon { nn: 9, x: 10, y: -0x3a + 0x14 }));
    }
}
