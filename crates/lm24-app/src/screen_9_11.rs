//! The grid list after qualifying (screens 9, 10 and 11 of the engine: cup, championship and 24
//! Hours): `FUN_0040c200`, called by `RaceFrame` between `GfxClearBuffers(0, 0, 0)` and presenting.
//! This module only builds the list of pieces, in the original order and in 640×480 pixels, with
//! the pieces of the pit panel ([`PitPiece`]); the HUD draws them.

use crate::screen_1_5::{track_name_index, STRIP_HEIGHT};
use crate::race_hud::{time_41a060, Align, HudFont};
use crate::pit_panel::{PitPiece, YELLOW, WHITE, SCREEN};

/// `0x4a1878` → `0x70d010`: the title.
pub const QUALIFYING_TEXT: &str = "#QUALIFYING RESULTS|RESULTATS DES QUALIFICATIONS|\
QUALIFIKATIONS-ERGEBNISSE|RESULTADOS DE ELIMINATORIA|RISULTATI QUALIFICAZIONE|\
RESULTADOS DA QUALIFICA\u{c7}\u{c3}O";
/// The colour of the player's position (`(200, 0x32, 0)`); the others use [`YELLOW`].
pub const PLAYER_COLOR: (u8, u8, u8) = (200, 0x32, 0);
/// The side of a flag square and the flag's rows.
const SIDE: i32 = 10;
const LINES: i32 = 0xe;

/// A car of the list, in the order of table `DAT_004bd99c`.
#[derive(Debug, Clone, PartialEq)]
pub struct GridCar {
    /// `+0x2558`.
    pub position: i32,
    /// `+0x5b4`.
    pub nn: i32,
    /// `+0x24f0`: the best time.
    pub best: i32,
}

/// What the drawing reads.
#[derive(Debug, Clone, Copy)]
pub struct GridData {
    pub language: u8,
    /// `DAT_006eac30`.
    pub track_6eac30: i32,
    /// `DAT_004a9388` when drawing.
    pub scroll: i32,
    /// `DAT_004bc828`: the phase of the flag.
    pub frame: i32,
    /// `*(DAT_004bd988 + 0x2558)`.
    pub player_position: i32,
}

/// `0x4b619a[i % 4095]`, with `+ 0xfff` for negatives, as a fraction of `4096`.
fn wave(i: i32) -> f32 {
    let r = i % 0xfff;
    let r = if r < 0 { r + 0xfff } else { r };
    f32::from(lm24_data::cos::sin_exact_q12(r as usize) as i16) / 4096.0
}

/// The grey squares (`0x33`) of `FUN_0040c7e0(y)`; the others are black on the black background.
pub fn square(y: i32, t: i32, w: i32) -> Vec<[[f32; 2]; 4]> {
    let corner = |c: i32, l: i32| {
        [
            (c * SIDE) as f32 + wave((c + l) * 0x10 + t.wrapping_mul(10)) * 10.0,
            (y + l * SIDE) as f32 + wave((c + l) * 0x40 + t.wrapping_mul(0x14)) * 20.0,
        ]
    };
    // `ftol((w + 10)/10 + 1) + 0xb` columns, from −10.
    let columns = (w + SIDE) / SIDE + 1 + 0xb;
    let mut v = Vec::new();
    for l in 0..LINES {
        for c in -10..columns - 10 {
            if ((c >> 1 & 1) + (l >> 1)) & 1 == 0 {
                v.push([corner(c, l), corner(c + 1, l), corner(c + 1, l + 1), corner(c, l + 1)]);
            }
        }
    }
    v
}

/// The pieces of `FUN_0040c200`, in the original order. `cars[k]` is `DAT_004bd99c[k]` (`None`:
/// empty).
pub fn pieces(
    d: &GridData,
    cars: &[Option<GridCar>],
    names: &[crate::model_names::ModelNames],
    w: i32,
) -> Vec<PitPiece> {
    use PitPiece as P;
    let h = SCREEN.1;
    let cy = h / 2;
    let track = usize::try_from(track_name_index(d.track_6eac30))
        .ok()
        .and_then(|i| crate::branch_binding::NAMES_70EC10.get(i))
        .copied()
        .unwrap_or("");
    let mut v = vec![
        // `GfxClearBuffers(0, 0, 0)` do `RaceFrame`.
        P::Background { blue: 0 },
        P::Strip { y: 0, h: STRIP_HEIGHT },
        P::Centered {
            font: HudFont::Stopwatch,
            y: 2,
            spacing: 0,
            text: crate::pause_menu::language_section(QUALIFYING_TEXT, d.language).replace('#', ""),
        },
        P::Centered {
            font: HudFont::Split,
            y: 0x19,
            spacing: 1,
            text: track.into(),
        },
        P::Sprite {
            record: crate::branch_binding::LEFT_SPRITE,
            x: 0x11,
            y: 2,
        },
        P::Sprite {
            record: crate::branch_binding::RIGHT_SPRITE,
            x: w - 0x39,
            y: 2,
        },
        // `FUN_0040c7e0(0x6c9f8c − 0x8c)`: the height comes from half the width of the original 4:3
        // screen.
        P::Flag {
            square: square(SCREEN.0 / 2 - 0x8c, d.frame, w),
        },
    ];
    let n = cars.len() as i32;
    if d.scroll < scroll_end(n, w) {
        for k in (0..n).rev() {
            let odd = k & 1;
            let x = w - d.scroll + (k >> 1) * 400 + odd * 0x32;
            if !(-400 < x && x < w + 100) {
                continue;
            }
            let Some(c) = &cars[k as usize] else { continue };
            // The lower row has the same pieces 0x96 below.
            let y = cy + odd * 0x96;
            let text = |font, x, y, align, text: String, color| P::Text {
                font,
                x,
                y,
                align,
                text,
                color,
                sum: None,
                spacing: 1,
            };
            v.push(P::Bar { id: 0x2b, x: x - 0x50, y: y - 0x3c, w: 0x146, h: 0x1e });
            let color = if d.player_position == k + 1 { PLAYER_COLOR } else { YELLOW };
            v.push(text(
                HudFont::Arrows,
                x - 0x23,
                y - 0x69,
                Align::Center,
                c.position.to_string(),
                color,
            ));
            let name = usize::try_from(c.nn).ok().and_then(|i| names.get(i)).map_or("", |n| n[1].as_str());
            if !name.is_empty() {
                v.push(text(HudFont::Split, x + 0x52, y - 0x36, Align::Center, name.into(), WHITE));
            }
            v.push(P::Icon { nn: c.nn, x: x + 0x5f, y: y - 0x5f });
            v.push(text(
                HudFont::Split,
                x + 0x55,
                y - 0x4e,
                Align::Right,
                time_41a060(c.best, d.track_6eac30),
                WHITE,
            ));
        }
    }
    v.push(P::Strip { y: h - STRIP_HEIGHT, h: STRIP_HEIGHT });
    v
}

/// The scroll at which the last car has left on the left (`((n + 1) >> 1) · 400 + w`).
pub fn scroll_end(n: i32, w: i32) -> i32 {
    ((n + 1) >> 1) * 400 + w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(scroll: i32) -> GridData {
        GridData {
            language: 0,
            track_6eac30: 1,
            scroll,
            frame: 0,
            player_position: 2,
        }
    }

    fn cars(n: i32) -> Vec<Option<GridCar>> {
        (0..n).map(|k| Some(GridCar { position: k + 1, nn: 0, best: -1 })).collect()
    }

    #[test]
    fn two_rows_with_original_deviations() {
        let p = pieces(&data(640), &cars(2), &[], 640);
        let bars: Vec<_> = p
            .iter()
            .filter_map(|x| match x {
                PitPiece::Bar { id: 0x2b, x, y, w: 0x146, .. } => Some((*x, *y)),
                _ => None,
            })
            .collect();
        // `cy + 0x5a` e `cy − 0x3c`.
        assert_eq!(bars, vec![(0x32 - 0x50, 240 + 0x5a), (-0x50, 240 - 0x3c)]);
        let positions: Vec<_> = p
            .iter()
            .filter_map(|x| match x {
                PitPiece::Text { font: HudFont::Arrows, x, y, text, color, .. } => {
                    Some((*x, *y, text.as_str(), *color))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            positions,
            vec![(0x32 - 0x23, 240 + 0x2d, "2", PLAYER_COLOR), (-0x23, 240 - 0x69, "1", YELLOW)]
        );
        let icons: Vec<_> = p
            .iter()
            .filter_map(|x| match x {
                PitPiece::Icon { x, y, .. } => Some((*x, *y)),
                _ => None,
            })
            .collect();
        assert_eq!(icons, vec![(0x32 + 0x5f, 240 + 0x37), (0x5f, 240 - 0x5f)]);
    }

    #[test]
    fn cars_enter_by_right_and_exit_by_left() {
        let count = |r| {
            pieces(&data(r), &cars(24), &[], 640)
                .iter()
                .filter(|x| matches!(x, PitPiece::Icon { .. }))
                .count()
        };
        assert_eq!(count(0), 2);
        assert!(count(640) >= 4);
        assert_eq!(count(scroll_end(24, 640)), 0);
    }

    #[test]
    fn in_a_wide_screen_list_uses_width_all() {
        let p = pieces(&data(0), &cars(1), &[], 1147);
        assert!(p.contains(&PitPiece::Icon { nn: 0, x: 1147 + 0x5f, y: 240 - 0x5f }));
        assert!(p.contains(&PitPiece::Sprite {
            record: crate::branch_binding::RIGHT_SPRITE,
            x: 1147 - 0x39,
            y: 2,
        }));
        let right = square(180, 0, 1147).iter().flatten().map(|p| p[0]).fold(f32::MIN, f32::max);
        assert!(right > 1147.0, "{right}");
    }

    #[test]
    fn flag_covers_width_and_ripples() {
        let a = square(180, 0, 640);
        let b = square(180, 30, 640);
        assert_eq!(a.len(), b.len());
        assert_ne!(a, b);
        let xs = || a.iter().flatten().map(|p| p[0]);
        assert!(xs().fold(f32::MAX, f32::min) < 0.0 && xs().fold(f32::MIN, f32::max) > 640.0);
        assert!(a.iter().flatten().all(|p| (160.0..=340.0).contains(&p[1])));
    }
}
