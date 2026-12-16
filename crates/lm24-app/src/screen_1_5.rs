//! The drawing of screens 1–5 of the engine (`FUN_00403990`, called by `FUN_00405840` in
//! `RaceFrame` `0x450dc4` after `GfxClearBuffers(0, 0, 0)`). This module only builds the list of
//! pieces, in the original order and in 640×480 pixels, with the pieces of the pit panel
//! ([`PitPiece`]); the HUD (`race_hud_bevy`) draws them.

use crate::engine_screens::Screen15List;
use crate::race_hud::{Align, HudFont};
use crate::pit_panel::{PitPiece, WHITE, SCREEN};

/// `0x4a1ba8` → `0x70d810`: the title.
pub const RESULT_TEXT: &str =
    "#RESULTS|RESULTATS|ERGEBNISSE|RESULTADOS DE LA CARRERA|RISULTATI|RESULTADOS";
/// `0x4a1b8c` → `0x70cc10`: the 1st column.
pub const POS_TEXT: &str = "#POS|POS|PLATZ|POS|POS|POS";
/// `0x4a1b68` → `0x709b10`: the 2nd column.
pub const CAR_TEXT: &str = "#CAR|VOITURE|WAGEN|COCHE|AUTO|CARRO";
/// `0x4a1b40` → `0x70e610`: the 3rd column.
pub const TEAM_TEXT: &str = "#TEAM|ECURIE|TEAM|EQUIPO|TEAM|EQUIPA";
/// `0x4a1aa8` → `0x70d610`: tab 1.
pub const REPLAY_TEXT: &str = "#REPLAY|REPLAY|REPLAY|REPETICI\u{d3}N|REPLAY|VISIONAR NOVAMENTE";
/// `0x4a19f8` → `0x70d310`: tab 2.
pub const TEXT_WALK: &str = "#RE-RACE|REFAIRE LA COURSE|NOCH EINMAL|\u{bf}VOLVER A JUGAR?|\
CORRI ANCORA|CORRER NOVAMENTE";
/// `0x4a1ae4` → `0x709e10`: tab 3 (the only one in types 3/4/5).
pub const TEXT_CONTINUE: &str = "#CONTINUE|CONTINUER|WEITER|CONTINUAR|CONTINUA|CONTINUAR";

/// The height of the top and bottom strips (`FUN_00406df0(0, y, w, 0x2c, …)`).
pub const STRIP_HEIGHT: i32 = 0x2c;
/// The colours of the arrows (`DrawPrim(3)`): vertices 0 and 2 at `(0x11, 0x56, 0xf1)`, vertex 1
/// darker.
pub const ARROW_COLORS: [(u8, u8, u8); 3] = [(0x11, 0x56, 0xf1), (0x0b, 0x2e, 0x7f), (0x11, 0x56, 0xf1)];

/// What the drawing reads outside the list.
#[derive(Debug, Clone, Copy)]
pub struct Screen15Data {
    pub language: u8,
    /// `p1` = `DAT_006ee264`: the chosen tab (1/2/3; 0 none).
    pub choice: u32,
    /// `DAT_006ea98c`: with 3/4/5 there is only the CONTINUE tab.
    pub kind_6ea98c: u32,
    /// `DAT_006eac30`: the track number.
    pub track_6eac30: i32,
}

/// The pieces: `(whole screen, clipped list)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen15Pieces {
    pub screen: Vec<PitPiece>,
    pub list: Vec<PitPiece>,
    /// The clip of the list `(y, height)` (`FUN_0044ffb0(0, cy − 0x96, w, 273.0, …)`), as wide as
    /// the screen.
    pub cut: (i32, i32),
}

fn in_language(text: &str, language: u8) -> String {
    crate::pause_menu::language_section(text, language).replace('#', "")
}

/// The index of the track name (`0x403a0c..`): `t` goes down by 10 until `≤ 10` and adds 10 if the
/// track was the reversed one.
pub fn track_name_index(track: i32) -> i32 {
    let high = (11..=20).contains(&track) || (31..=40).contains(&track);
    let mut t = track;
    while 10 < t {
        t -= 10;
    }
    if high {
        t + 10
    } else {
        t
    }
}

/// The pieces of `FUN_00403990`, in the original order. `names` is the table of
/// [`crate::model_names`].
pub fn screen_1_5_pieces(
    d: &Screen15Data,
    list: &Screen15List,
    names: &[crate::model_names::ModelNames],
) -> Screen15Pieces {
    use PitPiece as P;
    let (w, h) = SCREEN;
    let (cx, cy) = (w / 2, h / 2);
    let text = |font, x, y, align, t: String, spacing| P::Text {
        font,
        x,
        y,
        align,
        text: t,
        color: WHITE,
        sum: None,
        spacing,
    };
    let bar = |id: u32, x, y, w| P::Bar { id, x, y, w, h: 0x1e };
    let track_name = usize::try_from(track_name_index(d.track_6eac30))
        .ok()
        .and_then(|i| crate::branch_binding::NAMES_70EC10.get(i))
        .copied()
        .unwrap_or("");
    let mut v = vec![
        // `GfxClearBuffers(0, 0, 0)` do `RaceFrame`.
        P::Background { blue: 0 },
        P::Strip { y: 0, h: STRIP_HEIGHT },
        // `FUN_0048f340(0x6fb738, 1, 0, 0x70d810)`.
        P::Centered {
            font: HudFont::Stopwatch,
            y: 1,
            spacing: 0,
            text: in_language(RESULT_TEXT, d.language),
        },
        // `FUN_0048f340(0x6fb73c, 0x17, 1, 0x70ec10 + t × 0x40)`.
        P::Centered {
            font: HudFont::Split,
            y: 0x17,
            spacing: 1,
            text: track_name.into(),
        },
        // `FUN_00403860(0x11, 2)` e `FUN_00403090(w − 0x39, 2)`.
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
        // The header: three `0x2b` bars and the texts on the right (`FUN_0048f100`, spacing 1).
        bar(0x2b, cx - 0x140, cy - 0xc1, 100),
        text(HudFont::Split, cx - 0xe6, cy - 0xba, Align::Right, in_language(POS_TEXT, d.language), 1),
        bar(0x2b, cx - 0xda, cy - 0xc1, 0xda),
        text(HudFont::Split, cx - 10, cy - 0xba, Align::Right, in_language(CAR_TEXT, d.language), 1),
        bar(0x2b, cx + 2, cy - 0xc1, 0x13e),
        text(HudFont::Split, cx + 0x136, cy - 0xba, Align::Right, in_language(TEAM_TEXT, d.language), 1),
    ];
    // The list, inside the clip.
    let mut l = Vec::new();
    for line in &list.lines {
        let id = if line.from_player { 0x2b } else { 0x29 };
        l.push(bar(id, cx - 0x140, line.y, 100));
        l.push(bar(id, cx + 2, line.y, 0x13e));
        // `sprintf("%i", k + 1)` → `FUN_0048f150(0x6fb738, cx − 0x140 + 0x5a, y − 2, 1, …)`.
        l.push(text(
            HudFont::Stopwatch,
            cx - 0x140 + 0x5a,
            line.y - 2,
            Align::Right,
            (line.k + 1).to_string(),
            1,
        ));
        // `FUN_0048efc0(0x6fb73c, cx − 0x140 + 0x14c, y + 6, 0, car+0x5f8, 0x40)`: name 2.
        let name = names.get(line.nn_5b4).map_or("", |n| n[1].as_str());
        if !name.is_empty() {
            l.push(text(
                HudFont::Split,
                cx - 0x140 + 0x14c,
                line.y + 6,
                Align::Left,
                name.to_string(),
                0,
            ));
        }
        // `FUN_004133e0(cx − 0xaf, y, car+0x5b4)`, between `GfxUseIcons(1)` and `(0)`.
        l.push(P::Icon { nn: line.nn_5b4 as i32, x: cx - 0xaf, y: line.y });
    }
    // After the clip: the bottom bar and the tabs.
    v.push(P::Bar { id: 0x2b, x: cx - 0x140, y: cy + 0x83, w: 0x280, h: 0x1e });
    if matches!(d.kind_6ea98c, 3..=5) {
        v.push(P::Bar { id: 0x2a, x: cx - 0x140, y: cy + 0xa4, w: 0x280, h: 0x1e });
        // `FUN_0048f340(0x6fb73c, cy + 0xab, 0, 0x709e10)`.
        v.push(P::Centered {
            font: HudFont::Split,
            y: cy + 0xab,
            spacing: 0,
            text: in_language(TEXT_CONTINUE, d.language),
        });
    } else {
        // Three tabs of `0xd4`: the chosen one `0x2a` with the text at `(x + 1, cy + 0xab)`, the
        // others `0x29`.
        let tabs = [
            (1, cx - 0x140, cx - 0xd6, REPLAY_TEXT),
            (2, cx - 0x6a, cx, TEXT_WALK),
            (3, cx + 0x6c, cx + 0xd6, TEXT_CONTINUE),
        ];
        for (n, xb, xt, t) in tabs {
            let chosen = d.choice == n;
            let (id, x, y) = if chosen {
                (0x2a, xt + 1, cy + 0xab)
            } else {
                (0x29, xt, cy + 0xaa)
            };
            v.push(P::Bar { id, x: xb, y: cy + 0xa4, w: 0xd4, h: 0x1e });
            v.push(text(HudFont::Split, x, y, Align::Center, in_language(t, d.language), 0));
        }
    }
    v.push(P::Strip { y: h - STRIP_HEIGHT, h: STRIP_HEIGHT });
    // The arrows (`DrawPrim(3)`), on top of everything.
    if list.arrow_above {
        v.push(P::Triangle {
            points: [(cx - 0xc3, cy - 0x8e), (cx - 0xb9, cy - 0x84), (cx - 0xcd, cy - 0x84)],
            colors: ARROW_COLORS,
        });
    }
    if list.below_arrow {
        v.push(P::Triangle {
            points: [(cx - 0xcd, cy + 100), (cx - 0xb9, cy + 100), (cx - 0xc3, cy + 0x6e)],
            colors: ARROW_COLORS,
        });
    }
    Screen15Pieces {
        screen: v,
        list: l,
        cut: (list.cut_top, 273),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine_screens::screen_1_5_list;

    fn list(n: i32, d: &mut i32) -> Screen15List {
        let table: Vec<Option<usize>> = (0..0x30).map(|i| (i < n as usize).then_some(i)).collect();
        screen_1_5_list(d, 0, n, 240, &table, 2)
    }

    fn data(kind: u32, choice: u32) -> Screen15Data {
        Screen15Data {
            language: 0,
            choice,
            kind_6ea98c: kind,
            track_6eac30: 7,
        }
    }

    #[test]
    fn column_team_and_record_name_2() {
        let mut d = 0;
        let mut l = list(3, &mut d);
        l.lines[0].nn_5b4 = 2;
        l.lines[1].nn_5b4 = 0;
        l.lines[2].nn_5b4 = 99;
        let names = vec![
            [String::new(), String::new()],
            ["one".to_string(), "team one".to_string()],
            ["two".to_string(), "team two".to_string()],
        ];
        let p = screen_1_5_pieces(&data(1, 1), &l, &names);
        let drawn_names: Vec<_> = p
            .list
            .iter()
            .filter_map(|x| match x {
                PitPiece::Text { font: HudFont::Split, x, y, align: Align::Left, text, spacing, .. } => {
                    Some((*x, *y, text.clone(), *spacing))
                }
                _ => None,
            })
            .collect();
        assert_eq!(drawn_names, vec![(320 + 0xc, l.lines[0].y + 6, "team two".to_string(), 0)]);
    }

    #[test]
    fn track_name_by_original_index() {
        assert_eq!(track_name_index(7), 7);
        assert_eq!(track_name_index(17), 17);
        assert_eq!(track_name_index(27), 7);
        assert_eq!(track_name_index(32), 12);
        assert_eq!(track_name_index(20), 20);
        assert_eq!(track_name_index(30), 10);
    }

    #[test]
    fn screen_has_title_header_and_strips() {
        let mut d = 0;
        let p = screen_1_5_pieces(&data(1, 1), &list(3, &mut d), &[]);
        assert_eq!(p.screen[0], PitPiece::Background { blue: 0 });
        assert_eq!(p.screen[1], PitPiece::Strip { y: 0, h: 0x2c });
        assert_eq!(p.screen.last(), Some(&PitPiece::Strip { y: 480 - 0x2c, h: 0x2c }));
        assert!(p.screen.contains(&PitPiece::Centered {
            font: HudFont::Stopwatch,
            y: 1,
            spacing: 0,
            text: "RESULTS".into(),
        }));
        assert!(p.screen.contains(&PitPiece::Centered {
            font: HudFont::Split,
            y: 0x17,
            spacing: 1,
            text: "LE MANS".into(),
        }));
        assert_eq!(p.cut, (90, 273));
        assert_eq!(p.list.len(), 12);
        assert_eq!(p.list[3], PitPiece::Icon { nn: 0, x: 320 - 0xaf, y: 90 });
        assert_eq!(p.list[8], PitPiece::Bar { id: 0x2b, x: 0, y: 90 + 2 * 34, w: 100, h: 0x1e });
        assert_eq!(p.list[0], PitPiece::Bar { id: 0x29, x: 0, y: 90, w: 100, h: 0x1e });
        assert!(matches!(&p.list[2], PitPiece::Text { text, x: 90, y: 88, .. } if text == "1"));
        assert!(!p.screen.iter().any(|x| matches!(x, PitPiece::Triangle { .. })));
    }

    #[test]
    fn tabs_by_choice_is_by_kind() {
        let mut d = 0;
        let p = screen_1_5_pieces(&data(1, 2), &list(3, &mut d), &[]);
        let tabs: Vec<_> = p
            .screen
            .iter()
            .filter_map(|x| match x {
                PitPiece::Bar { id, x, y: 404, w: 0xd4, .. } => Some((*id, *x)),
                _ => None,
            })
            .collect();
        assert_eq!(tabs, vec![(0x29, 0), (0x2a, 0xd6), (0x29, 0x1ac)]);
        assert!(p.screen.iter().any(|x| matches!(x,
            PitPiece::Text { text, x: 321, y: 411, align: Align::Center, .. } if text == "RE-RACE")));
        let p = screen_1_5_pieces(&data(4, 2), &list(3, &mut d), &[]);
        assert!(p.screen.contains(&PitPiece::Bar { id: 0x2a, x: 0, y: 404, w: 0x280, h: 0x1e }));
        assert!(p.screen.contains(&PitPiece::Centered {
            font: HudFont::Split,
            y: 411,
            spacing: 0,
            text: "CONTINUE".into(),
        }));
    }

    #[test]
    fn arrows_with_long_list() {
        let mut d = 34;
        let p = screen_1_5_pieces(&data(1, 0), &list(24, &mut d), &[]);
        let arrows: Vec<_> = p
            .screen
            .iter()
            .filter_map(|x| match x {
                PitPiece::Triangle { points, .. } => Some(points[0]),
                _ => None,
            })
            .collect();
        assert_eq!(arrows, vec![(320 - 0xc3, 240 - 0x8e), (320 - 0xcd, 240 + 100)]);
    }
}
