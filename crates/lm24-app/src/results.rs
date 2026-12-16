//! Screens 30 (*Season Results*, `FUN_10052f20`) and 31 (*Le Mans Results*, `FUN_10056b80`). They
//! are the table of screen 15 ([`crate::standings`]) with other data; title (tables `0x10086c28`
//! and `0x10087228`), clock (540, 120), footer strip and background (`no4.f24` at 0..160 and
//! 358..480, black in the middle) are the same. In original pixels (640×480).

use lm24_engine::frontend::{Championship, LE_MANS_RESULT_LINES};

use crate::standings::{scene as scene_15, Element, WINDOW, STEP, INITIAL_SCROLL};

const YELLOW: [u8; 3] = [0xff, 0xff, 0x00];
const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
/// The strength of the dimmed arrows.
const FORCE_OFF: u8 = 0x78;

fn t(english: &str, language: u8) -> String {
    crate::translations::translate(english, language)
}

/// Screen 30 of this frame: the scene of 15 without *After Race n* at (30, 140).
pub fn season_scene(
    c: &Championship,
    language: u8,
    scroll: i32,
    name: impl Fn(u8) -> String,
) -> Vec<Element> {
    let mut v = scene_15(c, language, scroll, name);
    v.retain(|e| !matches!(e, Element::Text { x: 30, y: 140, .. }));
    v
}

/// Screen 31 of this frame. `ids` = finishing order of the 24 h (`+0x20d44`), `player` = the
/// player's team.
pub fn le_man_scene(
    ids: &[u8],
    player: u8,
    language: u8,
    scroll: i32,
    name: impl Fn(u8) -> String,
) -> Vec<Element> {
    let lit = |sim: bool| if sim { 255 } else { FORCE_OFF };
    let mut v = vec![
        Element::Black {
            x: 0,
            y: WINDOW.0,
            l: 640,
            a: WINDOW.1 - WINDOW.0,
        },
        Element::Text {
            text: format!("{} - {}", t("Enter", language), t("Next", language)),
            color: WHITE,
            x: 610,
            y: 462,
            align_right: true,
        },
        Element::Arrow {
            id: 40,
            force: lit(scroll < INITIAL_SCROLL),
            x: 50,
            y: 155,
        },
        Element::Arrow {
            id: 41,
            force: lit(scroll + 0x1b5 >= 0x14a),
            x: 50,
            y: 340,
        },
    ];
    for (k, &id) in ids.iter().take(LE_MANS_RESULT_LINES).enumerate() {
        let y = scroll + k as i32 * STEP;
        if y - 2 < WINDOW.0 || y + 16 > WINDOW.1 {
            continue;
        }
        let color = if id == player { YELLOW } else { WHITE };
        v.push(Element::Side {
            team: id,
            x: 200,
            y: y - 2,
        });
        v.push(Element::Text {
            text: format!("{}.", k + 1),
            color,
            x: 140,
            y,
            align_right: false,
        });
        v.push(Element::Text {
            text: name(id),
            color,
            x: 310,
            y,
            align_right: false,
        });
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::sav::Standing;

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn the_30_and_15_without_after_race() {
        let mut c = Championship::default();
        c.player_team = 49;
        c.round = 10;
        c.standings = [(31, 4), (49, 9), (33, 2)]
            .iter()
            .map(|&(team_id, points)| Standing { team_id, points })
            .collect();
        let v = season_scene(&c, 0, INITIAL_SCROLL, |e| format!("T{e}"));
        assert!(
            !v.iter()
                .any(|e| matches!(e, Element::Text { y: 140, .. })),
            "no After Race"
        );
        assert!(v.contains(&Element::Text {
            text: "T49".into(),
            color: YELLOW,
            x: 230,
            y: 170,
            align_right: false
        }));
        assert!(v.contains(&Element::Text {
            text: "9".into(),
            color: YELLOW,
            x: 530,
            y: 170,
            align_right: false
        }));
        assert!(v.contains(&Element::Text {
            text: "Enter - Next".into(),
            color: WHITE,
            x: 610,
            y: 462,
            align_right: true
        }));
    }

    #[test]
    fn arrival_31_list_order_without_sort_and_without_points() {
        let ids: Vec<u8> = (31..55).collect();
        let v = le_man_scene(&ids, 33, 0, INITIAL_SCROLL, |e| format!("T{e}"));
        assert!(v.contains(&Element::Side {
            team: 31,
            x: 200,
            y: 168
        }));
        assert!(v.contains(&Element::Text {
            text: "1.".into(),
            color: WHITE,
            x: 140,
            y: 170,
            align_right: false
        }));
        assert!(v.contains(&Element::Text {
            text: "T31".into(),
            color: WHITE,
            x: 310,
            y: 170,
            align_right: false
        }));
        assert!(v.contains(&Element::Text {
            text: "T33".into(),
            color: YELLOW,
            x: 310,
            y: 208,
            align_right: false
        }));
        assert!(v.contains(&Element::Arrow {
            id: 40,
            force: FORCE_OFF,
            x: 50,
            y: 155
        }));
        assert!(v.contains(&Element::Arrow {
            id: 41,
            force: 255,
            x: 50,
            y: 340
        }));
        let lines = v
            .iter()
            .filter(|e| matches!(e, Element::Side { .. }))
            .count();
        assert_eq!(lines, 10);
        let v = le_man_scene(&ids, 33, 0, -108, |e| format!("T{e}"));
        assert!(v.contains(&Element::Arrow {
            id: 41,
            force: FORCE_OFF,
            x: 50,
            y: 340
        }));
    }
}
