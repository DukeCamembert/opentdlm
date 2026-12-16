//! The panel of the pit menu (`FUN_0040ac00`, `DrawPitOptions`). `FUN_0040b7f0` calls it in every
//! frame with `0x4bc80c` on, after the full-screen `SetViewport` and `GfxClearBuffers(0, 0, 0)`,
//! and only then sets the viewport of the window where the world and the HUD are drawn. This module
//! only builds the list of pieces, in the original order and in 640×480 pixels; the HUD draws them.

use crate::race_hud::{Align, HudFont};
use crate::branches::{PitCar, PitMenu, PIT_PAGES};

/// `0x4a1334` → `0x70c910`: the top title.
pub const PIT_TEXT_STOP: &str =
    "#PIT STOP|ARRET AUX STANDS|BOXEN|PARADA EN BOXES|SOSTA AI BOX|BOX";
/// `0x4a1300` → `0x70c810`: the header of the page column.
pub const OPTIONS_TEXT: &str = "#OPTIONS|OPTIONS|OPTIONEN|OPCIONES|OPZIONI|OP\u{c7}\u{d5}ES";
/// `0x4a1b1c` → `0x70e910`: the time bar.
pub const TIME_TEXT: &str = "#TIME|TEMPS|ZEIT|TIEMPO|TEMPO|TEMPO";
/// `0x4a1238` → `0x709f10`: the header of the summary.
pub const STATE_TEXT: &str = "#CURRENT STATUS|ETAT ACTUEL|DERZEITIGER STAND|ESTADO ACTUAL|\
STATO CORRENTE|ESTADO ACTUAL";
/// `0x4a1fd0` → `0x70bc10`: line 5 of the summary.
pub const LAP_TEXT: &str = "#LAP|TOUR|RUNDE|VUELTA|GIRO|VOLTA";
/// `0x4a1f98` → `0x70cd10`: line 6 of the summary.
pub const POSITION_TEXT: &str =
    "#POSITION|POSITION|POSITION|POSICI\u{d3}N|POSIZIONE|POSI\u{c7}\u{c3}O";

/// `0x4a1618` → `0x70b310`: the *SAVE GAME* notice.
pub const SAVED_TEXT: &str = "#GAME SAVED OK|PARTIE ENREGISTREE OK|SPIEL GESPEICHERT|\
JUEGO GUARDADO|GIOCO SALVATO OK|JOGO GUARDADO OK";

/// «GAME SAVED OK» (`FUN_00406f00` `0x408509..0x40855c`, after the full `SetViewport`): centred.
pub fn saved_notice(counter_6c15c8: i32, language: u8) -> Option<PitPiece> {
    (counter_6c15c8 > 0 && counter_6c15c8 % 10 > 2).then(|| PitPiece::Centered {
        font: HudFont::Stopwatch,
        y: SCREEN.1 - 0x28,
        spacing: 1,
        text: in_language(SAVED_TEXT, language),
    })
}

/// The screen of the full `SetViewport` (`0x6c9f98`, `0x6c9f94`) and its centre (`0x6c9f8c`,
/// `0x6c9f90`).
pub const SCREEN: (i32, i32) = (640, 480);
const CX: i32 = SCREEN.0 / 2;
const CY: i32 = SCREEN.1 / 2;

/// The blue of the background: `Tile(…, 0, 0, 0x40)` added with alpha `0x40` to the cleared black.
pub const BACKGROUND_BLUE: u8 = ((0x40 * 0x40) as f32 / 255.0 + 0.5) as u8;
/// The alpha of the titles of the disabled pages (`SetAlpha(2, 0x20)`, `0x40ad8b`/`0x40add7`).
pub const DISABLED_ALPHA: u8 = 0x20;
/// The `(r, g, b) = (-1, -1, 0)` of the summary labels, the last item and the time: yellow.
pub const YELLOW: (u8, u8, u8) = (0xff, 0xff, 0);
pub const WHITE: (u8, u8, u8) = (0xff, 0xff, 0xff);

/// The height of a `FUN_00409dc0` bar: `0x2c` = 0x32; `0x29`/`0x2a`/`0x2b` = 0x1e.
pub fn bar_height(id: u32) -> i32 {
    if id == 0x2c {
        0x32
    } else {
        0x1e
    }
}

/// A piece of `FUN_0040ac00`, in 640×480 pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum PitPiece {
    /// The black of `GfxClearBuffers` with the blue `Tile` added: the whole screen at `(0, 0,
    /// blue)`.
    Background { blue: u8 },
    /// `FUN_00406df0(0, y, w, h, 0x11,0x56,0xf1, 0xb,0x2e,0x7f)`: the blue gradient strip (`h` =
    /// 0x32 in the pits).
    Strip { y: i32, h: i32 },
    /// `FUN_0048f340(font, y, spacing, text)`: centred on the screen.
    Centered {
        font: HudFont,
        y: i32,
        spacing: i32,
        text: String,
    },
    /// `FUN_00403860`/`FUN_00403090`: the track sprite `record`, 0x28×0x28.
    Sprite { record: usize, x: i32, y: i32 },
    /// `FUN_00409dc0(id, x, y, w)` (with the height of [`bar_height`]) or `FUN_0040a2a0(id, x, y,
    /// w, h)`.
    Bar {
        id: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    /// `FUN_0048ee70` (left), `FUN_0048f100` (right) and `FUN_0048f420` (centred on `x`).
    Text {
        font: HudFont,
        x: i32,
        y: i32,
        align: Align,
        text: String,
        color: (u8, u8, u8),
        sum: Option<u8>,
        spacing: i32,
    },
    /// `DrawPrim(3, …)`: a triangle with interpolated vertex colours (the arrows of screens
    /// 1–5).
    Triangle {
        points: [(i32, i32); 3],
        colors: [(u8, u8, u8); 3],
    },
    /// `FUN_004133e0(x, y, nn)`: the icon of model `nn` (`car+0x5b4`), 128×32.
    Icon { nn: i32, x: i32, y: i32 },
    /// `FUN_0040c7e0`: the grey squares (`0x33`) of the flag of the grid list.
    Flag { square: Vec<[[f32; 2]; 4]> },
    /// `FUN_0041a060(font, x, y, t, -1, -1, -1, 2)`: the time `M:SS.cc` centred on `x`, white.
    Time {
        font: HudFont,
        x: i32,
        y: i32,
        ticks: i32,
    },
}

/// The `x` of one of the two sprites at the ends of the top strip on a screen of width `w`.
pub fn sprite_x(record: usize, x: i32, w: i32) -> i32 {
    if record == crate::branch_binding::RIGHT_SPRITE {
        x + w - SCREEN.0
    } else {
        x
    }
}

/// Converts the pieces built for a width of 640 (all relative to `Cx`) to a screen of width `w`.
pub fn centra_in_screen(pieces: &mut [PitPiece], w: i32) {
    let dx = w / 2 - CX;
    for p in pieces {
        match p {
            PitPiece::Background { .. }
            | PitPiece::Strip { .. }
            | PitPiece::Centered { .. }
            | PitPiece::Flag { .. } => {}
            PitPiece::Sprite { record, x, .. } => *x = sprite_x(*record, *x, w),
            PitPiece::Bar { x, .. }
            | PitPiece::Text { x, .. }
            | PitPiece::Icon { x, .. }
            | PitPiece::Time { x, .. } => *x += dx,
            PitPiece::Triangle { points, .. } => points.iter_mut().for_each(|p| p.0 += dx),
        }
    }
}

/// What the panel reads outside the menu.
#[derive(Debug, Clone, Copy)]
pub struct PanelData {
    pub language: u8,
    /// `DAT_006eae10` (`pro` of the race options): page 4 is grey if `!= 1`.
    pub pro_6eae10: i32,
    /// `DAT_006ea98c`: the session (page 5 only with 5).
    pub session_6ea98c: i32,
    /// `DAT_006eac30`: the track number (the item times ×1.9 if it ends in 7).
    pub track_6eac30: i32,
    /// `car+0x253c`: the laps.
    pub laps_253c: i32,
    /// `car+0x2558`: the position.
    pub position_2558: i32,
    /// `car+0x1eac`: the 1st time of the `TIME` bar (set to 0 by `CarGateHit`).
    pub time_1eac: i32,
}

/// The language section of a game text, without the remaining `#`.
fn in_language(text: &str, language: u8) -> String {
    crate::pause_menu::language_section(text, language).replace('#', "")
}

/// `for (i = 0x6eac30; 10 < i; i -= 10)`, e `== 7` (`0x40b0xx`).
pub fn track_finishes_in_7(track: i32) -> bool {
    let mut i = track;
    while 10 < i {
        i -= 10;
    }
    i == 7
}

/// The 7 values of the summary (`FUN_00468b20` with `%s`/`%d`, `0x499ed4..0x499eec`), in order.
pub fn summary_values(m: &PitMenu, car: &PitCar, d: &PanelData) -> [String; 7] {
    use crate::pit_menu_layout as l;
    let tr = |t: &str| crate::translations::translate(t, d.language);
    let item = |pag: usize, idx: i32| -> String {
        usize::try_from(idx)
            .ok()
            .and_then(|i| m.pages[pag].items.get(i))
            .map_or(String::new(), |it| tr(it.label))
    };
    [
        // `0xa1ac74 + car[0x2180]·0x110`: the item of page 0.
        item(0, car.tires),
        // `0xa1b4f0 + car[0x25b8]·0x110` = item `+0x25b8 − 3` of page 1.
        item(1, car.direction - 3),
        l::pct_fuel(car.fuel).to_string(),
        // `0xa1cf78 + car[0x1ed8]·0x110`: the item of page 3.
        item(3, car.downforce),
        l::pct_damage(car.damage).to_string(),
        d.laps_253c.to_string(),
        d.position_2558.to_string(),
    ]
}

/// The pieces of `FUN_0040ac00`, in the original order.
pub fn panel_pieces(m: &PitMenu, car: &PitCar, d: &PanelData) -> Vec<PitPiece> {
    use crate::pit_menu_layout as l;
    use PitPiece as P;
    let tr = |t: &str| crate::translations::translate(t, d.language);
    let title = |p: usize| l::title(p, u32::from(d.language)).to_string();
    let text = |font, x, y, align, text: String, color, sum| P::Text {
        font,
        x,
        y,
        align,
        text,
        color,
        sum,
        spacing: 1,
    };
    let bar = |id: u32, x, y, w| P::Bar {
        id,
        x,
        y,
        w,
        h: bar_height(id),
    };
    let (w, h) = SCREEN;
    let page = m.page.min(PIT_PAGES - 1);
    let mut v = vec![
        // `SetAlpha(2, 0x40)` + `Tile(0, 0, w, h, 0, 0, 0x40)` over the black.
        P::Background {
            blue: BACKGROUND_BLUE,
        },
        P::Strip { y: 0, h: 0x32 },
        P::Centered {
            font: HudFont::Stopwatch,
            y: 7,
            spacing: 0,
            text: in_language(PIT_TEXT_STOP, d.language),
        },
        P::Sprite {
            record: crate::branch_binding::LEFT_SPRITE,
            x: 0x11,
            y: 5,
        },
        P::Sprite {
            record: crate::branch_binding::RIGHT_SPRITE,
            x: w - 0x39,
            y: 5,
        },
    ];
    // The page column.
    let x_esq = CX - 0x5d;
    let y_cab = CY - 0xb7;
    v.push(bar(0x2b, x_esq, y_cab, 0xba));
    v.push(text(
        HudFont::Split,
        CX + 0x53,
        y_cab + 6,
        Align::Right,
        in_language(OPTIONS_TEXT, d.language),
        WHITE,
        None,
    ));
    let mut y = CY - 0x99;
    let mut y_summary = y;
    for p in 0..PIT_PAGES {
        let choice = p == page;
        v.push(bar(l::sprite_line(p, page), x_esq, y, 0xba));
        let sum = l::gray(p, d.pro_6eae10, d.session_6ea98c, car.driver, car.time)
            .then_some(DISABLED_ALPHA);
        let (dx, dy) = l::desloc_title(choice);
        v.push(text(
            HudFont::Split,
            CX + dx,
            y + dy,
            Align::Left,
            title(p),
            WHITE,
            sum,
        ));
        if p == 4 {
            // `SetAlpha(0, 0)` and the `0x2a` block under page 4; the summary starts here.
            y_summary = y + 0x1e;
            v.push(P::Bar {
                id: 0x2a,
                x: x_esq,
                y: y_summary,
                w: 0xba,
                h: l::BLOCK_HEIGHT_4,
            });
            y = y_summary + l::BLOCK_HEIGHT_4;
        } else {
            y += l::LINE_HEIGHT;
        }
    }
    // The time bar.
    v.push(bar(0x2c, x_esq, y, 0xba));
    v.push(text(
        HudFont::Split,
        CX + 0x53,
        y + 2,
        Align::Right,
        in_language(TIME_TEXT, d.language),
        WHITE,
        None,
    ));
    v.push(P::Time {
        font: HudFont::Stopwatch,
        x: CX,
        y: y + 9,
        ticks: d.time_1eac,
    });
    v.push(P::Time {
        font: HudFont::Split,
        x: CX,
        y: y + 0x1f,
        ticks: car.time,
    });
    // The list of items of the page (`0xa1ab64 == 1`).
    let x_dir = CX + 0x5d;
    if m.open {
        v.push(bar(0x2b, x_dir, y_cab, 0xe3));
        v.push(text(
            HudFont::Split,
            CX + 0x136,
            y_cab + 6,
            Align::Right,
            title(page),
            WHITE,
            None,
        ));
        let items = &m.pages[page].items;
        let mut yi = CY - 0x99;
        for (k, it) in items.iter().enumerate() {
            let chosen = k == m.item;
            v.push(bar(l::sprite_line(k, m.item), x_dir, yi, 0xe3));
            let (sx, sy) = if chosen { (1, 7) } else { (0, 6) };
            if k + 1 == items.len() {
                // The last one (leave the page): right aligned and yellow.
                v.push(text(
                    HudFont::Split,
                    CX + 0x136 + sx,
                    yi + sy,
                    Align::Right,
                    tr(it.label),
                    YELLOW,
                    None,
                ));
            } else {
                v.push(text(
                    HudFont::Split,
                    CX + 0x67 + sx,
                    yi + sy,
                    Align::Left,
                    tr(it.label),
                    WHITE,
                    None,
                ));
                if chosen && it.time != 0 {
                    v.push(text(
                        HudFont::Split,
                        CX + 0x136,
                        yi + 7,
                        Align::Right,
                        l::time_text(it.time, track_finishes_in_7(d.track_6eac30)),
                        YELLOW,
                        None,
                    ));
                }
            }
            yi += l::LINE_HEIGHT;
        }
    }
    // The summary (`CURRENT STATUS`).
    v.push(P::Bar {
        id: 0x2b,
        x: x_dir,
        y: y_summary,
        w: 0xe3,
        h: 0x1e,
    });
    v.push(P::Bar {
        id: 0x29,
        x: x_dir,
        y: y_summary + 0x1e,
        w: 0xe3,
        h: 0x9b,
    });
    v.push(text(
        HudFont::Split,
        CX + 0xce,
        y_summary + 6,
        Align::Center,
        in_language(STATE_TEXT, d.language),
        WHITE,
        None,
    ));
    let labels = [
        title(0),
        title(1),
        title(2),
        title(3),
        title(4),
        in_language(LAP_TEXT, d.language),
        in_language(POSITION_TEXT, d.language),
    ];
    for (n, (label, value)) in labels
        .into_iter()
        .zip(summary_values(m, car, d))
        .enumerate()
    {
        let yl = y_summary + 0x2a + 0x11 * n as i32;
        v.push(text(
            HudFont::Split,
            CX + 0x67,
            yl,
            Align::Left,
            label,
            YELLOW,
            None,
        ));
        v.push(text(
            HudFont::Split,
            CX + 0x136,
            yl,
            Align::Right,
            value,
            WHITE,
            None,
        ));
    }
    v.push(P::Strip { y: h - 0x32, h: 0x32 });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> PanelData {
        PanelData {
            language: 0,
            pro_6eae10: 1,
            session_6ea98c: 0,
            track_6eac30: 2,
            laps_253c: 3,
            position_2558: 1,
            time_1eac: 0,
        }
    }

    #[test]
    fn background_and_added_tile_to_black() {
        assert_eq!(BACKGROUND_BLUE, 16);
        let p = panel_pieces(&PitMenu::default(), &PitCar::default(), &data());
        assert_eq!(p[0], PitPiece::Background { blue: 16 });
        assert_eq!(p[1], PitPiece::Strip { y: 0, h: 0x32 });
        assert_eq!(p.last(), Some(&PitPiece::Strip { y: 430, h: 0x32 }));
    }

    #[test]
    fn pages_go_down_from_0x1e_with_block_after_4() {
        let p = panel_pieces(&PitMenu::default(), &PitCar::default(), &data());
        let bars: Vec<_> = p
            .iter()
            .filter_map(|x| match x {
                PitPiece::Bar {
                    id, x: 227, y, h, ..
                } => Some((*id, *y, *h)),
                _ => None,
            })
            .collect();
        assert_eq!(bars[0], (0x2b, 240 - 0xb7, 0x1e));
        assert_eq!(bars[1], (0x2a, 240 - 0x99, 0x1e));
        assert_eq!(bars[2], (0x29, 240 - 0x99 + 0x1e, 0x1e));
        assert_eq!(bars[6], (0x2a, 240 - 0x99 + 0x96, 0x4b));
        assert_eq!(bars[7].1, 240 - 0x99 + 0x78 + 0x69);
        assert_eq!(bars[9], (0x2c, 240 - 0x99 + 0x78 + 0x69 + 0x3c, 0x32));
    }

    #[test]
    fn page_4_stays_gray_without_pro() {
        let d = PanelData {
            pro_6eae10: 0,
            ..data()
        };
        let p = panel_pieces(&PitMenu::default(), &PitCar::default(), &d);
        let sums: Vec<_> = p
            .iter()
            .filter_map(|x| match x {
                PitPiece::Text {
                    text,
                    sum: Some(a),
                    ..
                } => Some((text.as_str(), *a)),
                _ => None,
            })
            .collect();
        assert_eq!(sums, [("DAMAGE", 0x20), ("SAVE GAME", 0x20)]);
    }

    #[test]
    fn summary_has_seven_yellow_lines_with_laps_and_position() {
        let p = panel_pieces(&PitMenu::default(), &PitCar::default(), &data());
        let y0 = 240 - 3 + 0x2a;
        let line = |n: i32| {
            p.iter()
                .filter_map(|x| match x {
                    PitPiece::Text { text, y, color, .. } if *y == y0 + 0x11 * n => {
                        Some((text.clone(), *color))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(line(5), [("LAP".into(), YELLOW), ("3".into(), WHITE)]);
        assert_eq!(
            line(6),
            [("POSITION".into(), YELLOW), ("1".into(), WHITE)]
        );
    }

    #[test]
    fn open_list_puts_last_right_item_and_yellow() {
        let mut m = PitMenu::default();
        m.open = true;
        let p = panel_pieces(&m, &PitCar::default(), &data());
        let n = m.pages[0].items.len();
        let last = p.iter().find_map(|x| match x {
            PitPiece::Text {
                y,
                align: Align::Right,
                color,
                x,
                ..
            } if *y == 240 - 0x99 + 0x1e * (n as i32 - 1) + 6 => Some((*x, *color)),
            _ => None,
        });
        assert_eq!(last, Some((320 + 0x136, YELLOW)));
    }

    #[test]
    fn track_that_finishes_in_7() {
        assert!(track_finishes_in_7(7));
        assert!(track_finishes_in_7(17));
        assert!(!track_finishes_in_7(10));
        assert!(!track_finishes_in_7(2));
    }

    #[test]
    fn texts_in_language() {
        assert_eq!(in_language(PIT_TEXT_STOP, 0), "PIT STOP");
        assert_eq!(in_language(POSITION_TEXT, 5), "POSI\u{c7}\u{c3}O");
        assert_eq!(in_language(OPTIONS_TEXT, 1), "OPTIONS");
    }

    #[test]
    fn centra_in_screen_holds_each_piece_its_margin() {
        use crate::branch_binding::{RIGHT_SPRITE, LEFT_SPRITE};
        let base = vec![
            PitPiece::Strip { y: 0, h: 50 },
            PitPiece::Sprite { record: LEFT_SPRITE, x: 0x11, y: 2 },
            PitPiece::Sprite { record: RIGHT_SPRITE, x: 640 - 0x39, y: 2 },
            PitPiece::Icon { nn: 1, x: 320, y: 5 },
        ];
        let mut v = base.clone();
        centra_in_screen(&mut v, 640);
        assert_eq!(v, base);
        centra_in_screen(&mut v, 1140);
        assert_eq!(
            v,
            [
                PitPiece::Strip { y: 0, h: 50 },
                PitPiece::Sprite { record: LEFT_SPRITE, x: 0x11, y: 2 },
                PitPiece::Sprite { record: RIGHT_SPRITE, x: 1140 - 0x39, y: 2 },
                PitPiece::Icon { nn: 1, x: 570, y: 5 },
            ]
        );
    }
}
