//! Screen 15, *Championship Standings* (`DrawChampionshipStandings`, `0x10050990`). The title,
//! clock and background (`no4.f24`, id 71) are those of the menus; this module draws the rest, in
//! original pixels (640×480):
//!
//! - the black middle (the original clears the screen and restores the background only at `y`
//!   0..160 and 358..480, over the lines, which is what clips them);
//! - *After Race %d* (the round) at (30, 140);
//! - one line per team, with thumbnail, place, name and points, and the scroll arrows.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::frontend_flows::{sprite_per_id, ResourceKind};
use lm24_data::car_table::CarTable;
use lm24_engine::frontend::{self, Championship, Menus};
use std::collections::HashMap;

use crate::menus::{menus_area, Backgrounds, AppMenus, MenuRoot};
use crate::lmf_text::{self, MenuFonts, Line};
use crate::Game;

/// The scroll on entry (`DAT_101e02c0 = 0xaa`).
pub const INITIAL_SCROLL: i32 = 170;
/// The distance between lines.
pub const STEP: i32 = 19;
/// A line is only drawn if `100 < y − 2 < 400` (the original's test).
pub fn drawn_line(y: i32) -> bool {
    100 < y - 2 && y - 2 < 400
}

/// The visible part (between the two pieces of the background).
pub const WINDOW: (i32, i32) = (160, 358);
/// The yellow of the player's team.
const YELLOW: [u8; 3] = [0xff, 0xff, 0x00];
const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
/// The strength of the dimmed arrows.
const FORCE_OFF: u8 = 0x78;
/// How many pieces the screen may have (black, header, footer, 2 arrows, 16 × 4 per line).
const PIECES: usize = 5 + 16 * 4;

/// What is drawn, in original pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Black {
        x: i32,
        y: i32,
        l: i32,
        a: i32,
    },
    /// A text; `align_right` = `x` is the right corner.
    Text {
        text: String,
        color: [u8; 3],
        x: i32,
        y: i32,
        align_right: bool,
    },
    /// The thumbnail `side\<team>.f24`.
    Side {
        team: u8,
        x: i32,
        y: i32,
    },
    /// A scroll arrow (the sprite `id`) with strength `force`.
    Arrow {
        id: u16,
        force: u8,
        x: i32,
        y: i32,
    },
}

fn t(english: &str, language: u8) -> String {
    crate::translations::translate(english, language)
}

/// The scroll after a frame with ↑/↓ held (`n` teams). It only scrolls with more than 8.
pub fn scroll(scroll: i32, n: usize, top: bool, low: bool) -> i32 {
    if n <= 8 {
        return scroll;
    }
    let mut r = scroll;
    if r < INITIAL_SCROLL && top {
        r += 2;
    }
    if n as i32 * STEP + r - STEP > 329 && low {
        r -= 2;
    }
    r
}

/// The drawing of screen 15 in this frame (without the background, title and clock).
pub fn scene(
    c: &Championship,
    language: u8,
    scroll: i32,
    name: impl Fn(u8) -> String,
) -> Vec<Element> {
    let mut v = vec![
        Element::Black {
            x: 0,
            y: WINDOW.0,
            l: 640,
            a: WINDOW.1 - WINDOW.0,
        },
        Element::Text {
            text: format!("{} {}", t("After Race", language), c.round),
            color: WHITE,
            x: 30,
            y: 140,
            align_right: false,
        },
        Element::Text {
            text: format!("{} - {}", t("Enter", language), t("Next", language)),
            color: WHITE,
            x: 610,
            y: 462,
            align_right: true,
        },
    ];
    let list = c.sorted_standings();
    let n = list.len();
    // The arrows are drawn last (over the lines).
    let mut arrows = Vec::new();
    if n > 8 {
        let lit = |sim: bool| if sim { 255 } else { FORCE_OFF };
        arrows.push(Element::Arrow {
            id: 40,
            force: lit(scroll < INITIAL_SCROLL),
            x: 50,
            y: 155,
        });
        arrows.push(Element::Arrow {
            id: 41,
            force: lit(scroll + n as i32 * STEP - STEP > 329),
            x: 50,
            y: 340,
        });
    }
    for (k, (_, s)) in list.iter().enumerate() {
        let y = scroll + k as i32 * STEP;
        if !drawn_line(y) {
            continue;
        }
        let color = if s.team_id == c.player_team {
            YELLOW
        } else {
            WHITE
        };
        v.push(Element::Side {
            team: s.team_id,
            x: 140,
            y: y - 2,
        });
        v.push(Element::Text {
            text: format!("{}.", k + 1),
            color,
            x: 80,
            y,
            align_right: false,
        });
        v.push(Element::Text {
            text: name(s.team_id),
            color,
            x: 230,
            y,
            align_right: false,
        });
        v.push(Element::Text {
            text: s.points.to_string(),
            color,
            x: 530,
            y,
            align_right: false,
        });
    }
    v.extend(arrows);
    v
}


#[derive(Component, Debug, Clone, Copy)]
pub struct StandingsPiece(pub usize);

#[derive(Default)]
pub struct StandingsState {
    table: Option<Option<CarTable>>,
    texts: HashMap<String, (Handle<Image>, Vec2)>,
    sides: HashMap<u8, Option<(Handle<Image>, Vec2)>>,
    arrows: HashMap<u16, Option<(Handle<Image>, Vec2)>>,
    pixel: Option<Handle<Image>>,
    scroll: i32,
    inside: bool,
    /// The current screen (15, 30 or 31): the scroll restarts when it changes.
    screen: u8,
}

pub(crate) fn image(l: u32, a: u32, rgba: Vec<u8>, images: &mut Assets<Image>) -> Handle<Image> {
    images.add(Image::new(
        Extent3d {
            width: l.max(1),
            height: a.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        if rgba.is_empty() { vec![0; 4] } else { rgba },
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ))
}

/// An `.f24` with transparent black pixels.
pub(crate) fn without_black(img: &F24Image, images: &mut Assets<Image>) -> (Handle<Image>, Vec2) {
    let mut rgba = img.to_rgba8(ChannelOrder::Rgb);
    for px in rgba.chunks_exact_mut(4) {
        px[3] = if px[0] < 8 && px[1] < 4 && px[2] < 8 {
            0
        } else {
            255
        };
    }
    let (l, a) = (img.width(), img.height());
    (image(l, a, rgba, images), Vec2::new(l as f32, a as f32))
}

#[allow(clippy::too_many_arguments)]
pub fn draw_standings(
    mut commands: Commands,
    frontend: Res<AppMenus>,
    game: Res<Game>,
    keys: Res<ButtonInput<KeyCode>>,
    backgrounds: Option<Res<Backgrounds>>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    root_dir: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<(
        &StandingsPiece,
        &mut Node,
        &mut Visibility,
        &mut ImageNode,
    )>,
    mut state: Local<StandingsState>,
) {
    let menus: &Menus = &frontend.0.menus;
    if pieces.is_empty() {
        if let Some(r) = root_dir.iter().next() {
            for i in 0..PIECES {
                let e = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ImageNode::default(),
                        Visibility::Hidden,
                        StandingsPiece(i),
                    ))
                    .id();
                commands.entity(r).add_children(&[e]);
            }
        }
        return;
    }
    // The *End of Season* notice ([`crate::trophies`]) covers 30.
    if menus.end_of_season_notice.is_some()
        || !matches!(
            menus.screen,
            frontend::STANDINGS | frontend::SEASON_RESULTS | frontend::LE_MANS_RESULTS
        )
    {
        if state.inside {
            println!("standings: left screen 15");
            state.inside = false;
        }
        for (_, _, mut vis, _) in pieces.iter_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    let c = &menus.campaign;
    // Screen 31 always lists 24 lines (`FUN_10056b80`); 15 and 30 one per team.
    let n = if menus.screen == frontend::LE_MANS_RESULTS {
        frontend::LE_MANS_RESULT_LINES
    } else {
        c.standings.len()
    };
    if !state.inside || state.screen != menus.screen {
        state.inside = true;
        state.screen = menus.screen;
        state.scroll = INITIAL_SCROLL;
        let order: Vec<(u8, u32)> = c
            .sorted_standings()
            .iter()
            .map(|(_, s)| (s.team_id, s.points))
            .collect();
        println!(
            "standings: entered — round {} player {} {} teams {:?}",
            c.round, c.player_team, n, order
        );
    }
    let top = keys.pressed(KeyCode::ArrowUp);
    let low = keys.pressed(KeyCode::ArrowDown);
    let r = scroll(state.scroll, n, top, low);
    if r != state.scroll && (r == INITIAL_SCROLL || r % 38 == 0) {
        println!("standings: scroll {r}");
    }
    state.scroll = r;
    let root = game.runtime.root.clone();
    let table = state
        .table
        .get_or_insert_with(|| {
            let dll = root.join("Bin").join("frontend.dll");
            CarTable::open(&dll)
                .map_err(|e| println!("standings: no car table ({e})"))
                .ok()
        })
        .clone();
    let name = |e: u8| crate::email::team_name(table.as_ref(), e);
    let language = menus.options.language;
    let scene = match menus.screen {
        frontend::SEASON_RESULTS => {
            crate::results::season_scene(c, language, state.scroll, name)
        }
        frontend::LE_MANS_RESULTS => crate::results::le_man_scene(
            &menus.n24h_result,
            c.careers[frontend::REGION_LE_MANS as usize].player_team,
            language,
            state.scroll,
            name,
        ),
        _ => scene(c, language, state.scroll, name),
    };
    let (Some(fonts), Some(w)) = (fonts, window.iter().next()) else {
        return;
    };
    let factor = menus_area(w)[1] / 480.0;
    for (piece, mut node, mut vis, mut img) in pieces.iter_mut() {
        let Some(el) = scene.get(piece.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        // (x, y, w, h, image, tint)
        let (x, y, l, a, h, ink) = match el {
            Element::Black { x, y, l, a } => {
                let h = state
                    .pixel
                    .get_or_insert_with(|| image(1, 1, vec![255; 4], &mut images))
                    .clone();
                (*x as f32, *y as f32, *l as f32, *a as f32, h, Color::BLACK)
            }
            Element::Text {
                text,
                color,
                x,
                y,
                align_right,
            } => {
                if !state.texts.contains_key(text) {
                    let Some(f) = fonts.font(lmf_text::BIG_FONT) else {
                        continue;
                    };
                    let b = lmf_text::draw_block(
                        f,
                        &[Line::full(text.clone())],
                        [1.0; 3],
                        false,
                        None,
                    );
                    let h = image(b.width, b.height, b.rgba, &mut images);
                    state.texts.insert(
                        text.clone(),
                        (h, Vec2::new(b.width as f32, b.height as f32)),
                    );
                }
                let (h, s) = state.texts[text].clone();
                let x = if *align_right {
                    *x as f32 - s.x
                } else {
                    *x as f32
                };
                (
                    x,
                    *y as f32,
                    s.x,
                    s.y,
                    h,
                    Color::srgb_u8(color[0], color[1], color[2]),
                )
            }
            Element::Side { team, x, y } => {
                let s = state
                    .sides
                    .entry(*team)
                    .or_insert_with(|| {
                        let path = root
                            .join("Data")
                            .join("frontend")
                            .join("side")
                            .join(format!("{team}.f24"));
                        let img = std::fs::read(&path)
                            .ok()
                            .and_then(|b| F24Image::parse(&b).ok());
                        if img.is_none() {
                            println!("standings: no {}", path.display());
                        }
                        img.map(|i| without_black(&i, &mut images))
                    })
                    .clone();
                let Some((h, s)) = s else { continue };
                (*x as f32, *y as f32, s.x, s.y, h, Color::WHITE)
            }
            Element::Arrow { id, force, x, y } => {
                let s = state
                    .arrows
                    .entry(*id)
                    .or_insert_with(|| {
                        let package = backgrounds.as_deref()?.package()?;
                        let name = sprite_per_id(*id, ResourceKind::F24)?.name;
                        let img = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
                        Some(without_black(&img, &mut images))
                    })
                    .clone();
                let Some((h, s)) = s else { continue };
                (
                    *x as f32,
                    *y as f32,
                    s.x,
                    s.y,
                    h,
                    // `0x78` = blend `dst += (src−dst)·f >> 8` (`FUN_10014800`).
                    Color::srgba(
                        1.0,
                        1.0,
                        1.0,
                        if *force == 255 {
                            1.0
                        } else {
                            crate::menus::strip_alpha(*force)
                        },
                    ),
                )
            }
        };
        // The `no4` strips cover the lines outside 160..358: the piece is clipped to that window.
        let is_line = match el {
            Element::Side { .. } => true,
            Element::Text { x, y, .. } => !(*x == 30 && *y == 140) && *y < 440,
            _ => false,
        };
        let (mut y, mut a) = (y, a);
        let mut crop = None;
        if is_line {
            let (y0, y1) = (y.max(WINDOW.0 as f32), (y + a).min(WINDOW.1 as f32));
            if y1 <= y0 {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            }
            if y0 > y || y1 < y + a {
                crop = Some(Rect::new(0.0, y0 - y, l, y1 - y));
            }
            a = y1 - y0;
            y = y0;
        }
        if img.rect != crop {
            img.rect = crop;
        }
        if img.image != h {
            img.image = h;
        }
        if img.color != ink {
            img.color = ink;
        }
        let (esq, top_edge, lv, av) = (
            Val::Px(x * factor),
            Val::Px(y * factor),
            Val::Px(l * factor),
            Val::Px(a * factor),
        );
        if node.left != esq || node.top != top_edge || node.width != lv || node.height != av {
            node.left = esq;
            node.top = top_edge;
            node.width = lv;
            node.height = av;
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::sav::Standing;

    fn championship(n: usize) -> Championship {
        let mut c = Championship::default();
        c.player_team = 49;
        c.round = 1;
        c.standings = (0..n)
            .map(|i| Standing {
                team_id: 31 + i as u8,
                points: i as u32,
            })
            .collect();
        c.standings.last_mut().unwrap().team_id = 49;
        c
    }

    #[test]
    fn table_has_one_line_per_team_and_yellow_player() {
        let c = championship(5);
        let v = scene(&c, 0, INITIAL_SCROLL, |e| format!("T{e}"));
        assert!(v.contains(&Element::Text {
            text: "After Race 1".into(),
            color: WHITE,
            x: 30,
            y: 140,
            align_right: false
        }));
        assert!(v.contains(&Element::Text {
            text: "T49".into(),
            color: YELLOW,
            x: 230,
            y: 170,
            align_right: false
        }));
        assert!(v.contains(&Element::Side {
            team: 49,
            x: 140,
            y: 168
        }));
        assert!(v.contains(&Element::Text {
            text: "2.".into(),
            color: WHITE,
            x: 80,
            y: 189,
            align_right: false
        }));
        assert!(
            !v.iter().any(|e| matches!(e, Element::Arrow { .. })),
            "with 5 there are no arrows"
        );
    }

    #[test]
    fn line_filter_and_from_original_100_less_y_minus_2_less_400() {
        assert!(!drawn_line(102));
        assert!(drawn_line(103));
        assert!(drawn_line(401));
        assert!(!drawn_line(402));
        let c = championship(16);
        let v = scene(&c, 0, 150, |e| format!("T{e}"));
        assert!(v.iter().any(|e| matches!(e, Element::Side { y: 148, .. })));
        let i_arrow = v
            .iter()
            .position(|e| matches!(e, Element::Arrow { .. }))
            .unwrap();
        let i_side = v
            .iter()
            .rposition(|e| matches!(e, Element::Side { .. }))
            .unwrap();
        assert!(i_arrow > i_side);
    }

    #[test]
    fn arrows_off_alpha_comes_from_original_mix() {
        let a = crate::menus::strip_alpha(FORCE_OFF);
        assert!(a > 0.0 && a < 1.0);
        assert!(crate::menus::strip_alpha(255) <= 1.0);
    }

    #[test]
    fn ties_do_not_stay_by_slot_order() {
        let mut c = Championship::default();
        c.standings = [(42u8, 5u32), (34, 5), (47, 9)]
            .iter()
            .map(|&(team_id, points)| Standing { team_id, points })
            .collect();
        let o: Vec<(usize, u8)> = c
            .sorted_standings()
            .iter()
            .map(|(s, e)| (*s, e.team_id))
            .collect();
        assert_eq!(o, [(2, 47), (1, 34), (0, 42)]);
    }

    #[test]
    fn with_9_teams_arrows_appear_off_and_does_not_scroll() {
        let c = championship(9);
        let v = scene(&c, 0, INITIAL_SCROLL, |e| format!("T{e}"));
        assert!(v.contains(&Element::Arrow {
            id: 40,
            force: FORCE_OFF,
            x: 50,
            y: 155
        }));
        assert!(v.contains(&Element::Arrow {
            id: 41,
            force: FORCE_OFF,
            x: 50,
            y: 340
        }));
        assert_eq!(scroll(INITIAL_SCROLL, 9, false, true), INITIAL_SCROLL);
        assert_eq!(scroll(INITIAL_SCROLL, 10, false, true), 168);
    }

    #[test]
    fn only_has_one_text_in_header_and_round_and_from_active_career() {
        let mut c = championship(5);
        c.round = 3;
        let v = scene(&c, 0, INITIAL_SCROLL, |e| format!("T{e}"));
        let n = v
            .iter()
            .filter(|e| matches!(e, Element::Text { y: 140, .. }))
            .count();
        assert_eq!(n, 1);
        assert!(v
            .iter()
            .any(|e| matches!(e, Element::Text { text, .. } if text == "After Race 3")));
    }

    #[test]
    fn with_more_8_scrolls_and_arrows_light() {
        let c = championship(16);
        let v = scene(&c, 0, INITIAL_SCROLL, |e| format!("T{e}"));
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
        assert_eq!(
            scroll(INITIAL_SCROLL, 16, true, false),
            INITIAL_SCROLL,
            "stops at the top"
        );
        assert_eq!(scroll(INITIAL_SCROLL, 16, false, true), 168);
        assert_eq!(scroll(46, 16, false, true), 44);
        assert_eq!(scroll(44, 16, false, true), 44, "stops at the bottom");
        assert_eq!(
            scroll(INITIAL_SCROLL, 8, false, true),
            INITIAL_SCROLL,
            "with 8 it does not scroll"
        );
    }
}
