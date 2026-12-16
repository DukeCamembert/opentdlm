//! Screen 33, *Telemetry* (drawing `FUN_1004a0a0`, `0x1004a0a0`). The background (`no3.f24`, id 66)
//! and the title are those of the menus; this module draws the rest, in original pixels (640×480):
//!
//! - right (`DAT_101a9230`): the *Speed Profile* (`FUN_100492e0(380, 155)`: 220×175 frame, yellow
//!   line), the gauges and the pedals at the cursor;
//! - left: the track map with the car, the lap data and the options;
//! - the curtain that darkens the side that is not selected, the team logo and the footer.

use bevy::prelude::*;
use lm24_data::f24::F24Image;
use lm24_data::frontend_flows::{sprite_per_id, ResourceKind};
use lm24_data::car_table::CarTable;
use lm24_engine::frontend::{self, Menus, TelemetryText as T};
use std::collections::HashMap;

use crate::standings::{image, without_black};
use crate::menus::{strip_alpha, menus_area, Backgrounds, AppMenus, MenuRoot};
use crate::lmf_text::{self, MenuFonts, Line};
use crate::Game;

const YELLOW: u32 = 0xffff00;
const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
const RED: u32 = 0xea1212;
/// The strength of the footer strip (`0x78`).
const FOOTER_FORCE: u8 = 0x78;
/// The map sprites: that of track 4 (`+0x114` = id 23) and of the others (`+0x120` = id 24).
const MAP_4_SPRITE: u16 = 23;
const MAP_SPRITE: u16 = 24;
/// How many text pieces the screen may have.
const TEXT_PIECES: usize = 40;

/// The alignment of a text: `x` is the left corner, the centre (`FUN_100114b0`) or the right
/// corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// What the screen draws, in original pixels. The colours are `0xRRGGBB`.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// Black blended with the background (`FUN_10015e80`): rectangle with `force`.
    Strip {
        x: i32,
        y: i32,
        l: i32,
        a: i32,
        force: u8,
    },
    /// A 1 px line.
    Line {
        color: u32,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
    },
    /// A filled disc (`FUN_10013e30`).
    Disc { color: u32, cx: i32, cy: i32, r: i32 },
    /// A circle (`FUN_10013cb0`).
    Ring { color: u32, cx: i32, cy: i32, r: i32 },
    /// A pixel (`FUN_100012a8`).
    Point { color: u32, x: i32, y: i32 },
    /// A text of font 0; `off` = the right curtain darkens it (`force`).
    Text {
        text: String,
        color: u32,
        x: i32,
        y: i32,
        align: Align,
        off: u8,
    },
    /// The track map (the sprite `id`).
    Map { id: u16, x: i32, y: i32 },
    /// The logo `side\<car>.f24`.
    Side { car: u32, x: i32, y: i32 },
}

fn text(t: impl Into<String>, color: u32, x: i32, y: i32, align: Align, off: u8) -> Element {
    Element::Text {
        text: t.into(),
        color,
        x,
        y,
        align,
        off,
    }
}

fn line(color: u32, x0: i32, y0: i32, x1: i32, y1: i32) -> Element {
    Element::Line {
        color,
        x0,
        y0,
        x1,
        y1,
    }
}

/// The map table of a track, read from `frontend.dll`: `(track == 4)` reads that of `0x10096268`.
pub fn dll_map(dll: &[u8], track_4: bool) -> Vec<[i32; 6]> {
    let Some(sections) = crate::translations::sections(dll) else {
        return Vec::new();
    };
    let read = |va: u32| -> Option<i32> {
        sections.iter().find_map(|(_, base, start, size)| {
            let d = va.checked_sub(*base)? as usize;
            (d + 4 <= *size)
                .then(|| dll.get(start + d..start + d + 4))
                .flatten()
                .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        })
    };
    let count = if track_4 { 0x1009_6268 } else { 0x1009_7aa0 };
    let n = read(count).unwrap_or(0).clamp(0, 2000) as u32;
    (0..n)
        .filter_map(|i| {
            let base = count + 8 + i * 24;
            let mut r = [0; 6];
            for (k, v) in r.iter_mut().enumerate() {
                *v = read(base + 4 * k as u32)?;
            }
            Some(r)
        })
        .collect()
}

/// The map point (screen coordinates) of the position `pos`: `FUN_10049c30` and `FUN_10049d70`.
pub fn map_point(table: &[[i32; 6]], pos: i32) -> Option<(i32, i32)> {
    let r = table.get(usize::try_from(pos).ok()?)?;
    let d = if table.len() >= 300 { 300 } else { 80 };
    let (ax, ay) = (150 - r[2] / d, 265 + r[0] / d);
    let (bx, by) = (150 - r[5] / d, 265 + r[3] / d);
    Some((ax + (bx - ax) / 2, ay - (ay - by) / 2))
}

/// The scene of screen 33 in this frame (without the background and the title). `model` = the car
/// model.
pub fn scene(menus: &Menus, model: &str, map: &[[i32; 6]]) -> Vec<Element> {
    use frontend::{G_CENTER, G_RADIUS, HEIGHT_PROFILE, WIDTH_PROFILE, PROFILE_X, PROFILE_Y};
    let i = menus.options.language;
    let s = menus.telemetry_state;
    let d = &menus.telemetry;
    let curtain = menus.telemetry_curtain();
    let off = curtain.unwrap_or(0);
    let cursor = s.cursor.max(0) as usize;
    let track_4 = menus.game.track_number == frontend::TEST_CAR_14_TRACK;
    let mut v = Vec::new();

    // --- right ---
    if s.visible_profile {
        let (x0, y0) = (PROFILE_X, PROFILE_Y);
        let p = d.speed_profile();
        let background = y0 + HEIGHT_PROFILE;
        let end = x0 + WIDTH_PROFILE;
        v.push(text(
            T::SpeedProfile.at(i),
            0xffffff,
            x0 + 0x6e,
            y0 - 0xf,
            Align::Center,
            off,
        ));
        v.push(line(0xffffff, x0, background, end, background));
        v.push(line(0xffffff, x0, y0, x0, background));
        v.push(line(0x777777, x0, y0, end, y0));
        v.push(line(0x777777, end, y0, end, background));
        for (t, dy) in [
            ("350", -5),
            ("0", 0xaa),
            ("100", 0x78),
            ("200", 0x46),
            ("300", 0x14),
        ] {
            v.push(text(
                t,
                0xffffff,
                x0 - 5,
                y0 + dy,
                Align::Right,
                off,
            ));
        }
        v.push(text(
            "Km/h",
            0xffffff,
            x0 - 0x19,
            y0 + 0x57,
            Align::Right,
            off,
        ));
        v.push(text(
            T::Distance.at(i),
            0xffffff,
            x0 + 0x6e,
            y0 + 0xc3,
            Align::Center,
            off,
        ));
        v.push(text("0", 0xffffff, x0, y0 + 0xb9, Align::Center, off));
        if p.total > 0 {
            let px = |x: i32| x * WIDTH_PROFILE / p.total + x0;
            let py = |sp: i32| (y0 - sp) + HEIGHT_PROFILE;
            for g in &p.segments {
                v.push(line(0xdddd00, px(g.x0), py(g.v0), px(g.x1), py(g.v1)));
            }
            for (x, n) in &p.laps {
                v.push(line(0x999999, px(*x), y0, px(*x), background));
                v.push(text(
                    format!("{} {n}", T::Lap.at(i)),
                    0xffffff,
                    px(*x),
                    y0 + 0xb9,
                    Align::Center,
                    off,
                ));
            }
        }
        if p.total == d.positions_per_lap * 2 {
            v.push(text(
                format!("{} 2", T::Lap.at(i)),
                0xffffff,
                end,
                y0 + 0xb9,
                Align::Center,
                off,
            ));
        }
        if s.lit_marker && p.total != 0 {
            let x = x0 + p.abscissas.get(cursor).copied().unwrap_or(0) * WIDTH_PROFILE / p.total;
            v.push(line(0x555500, x, y0, x, background));
        }
    } else {
        let (cx, cy) = G_CENTER;
        v.push(Element::Disc {
            color: 0x222222,
            cx,
            cy,
            r: G_RADIUS,
        });
        v.push(Element::Ring {
            color: 0xaaaaaa,
            cx,
            cy,
            r: G_RADIUS,
        });
        v.push(text(
            T::GDiagram.at(i),
            0xffffff,
            cx,
            0x99,
            Align::Center,
            off,
        ));
        let c = d.g_outline();
        for w in c.windows(2) {
            v.push(line(
                0x666600,
                cx + w[0].0,
                cy + w[0].1,
                cx + w[1].0,
                cy + w[1].1,
            ));
        }
        if let (Some(a), Some(b)) = (c.first(), c.last()) {
            v.push(line(0x666600, cx + a.0, cy + a.1, cx + b.0, cy + b.1));
        }
        let pts = d.g_points();
        for p in pts.iter().take(cursor) {
            v.push(Element::Point {
                color: 0x888800,
                x: cx + p.0,
                y: cy + p.1,
            });
        }
        if s.lit_marker {
            if let Some(p) = pts.get(cursor) {
                v.push(Element::Point {
                    color: 0xffffff,
                    x: cx + p.0,
                    y: cy + p.1,
                });
            }
        }
    }

    // --- left ---
    let dv = s.deviation;
    if s.visible_map {
        let (id, x) = if track_4 {
            (MAP_4_SPRITE, 0x2d - dv)
        } else {
            (MAP_SPRITE, 0x10 - dv)
        };
        v.push(Element::Map { id, x, y: 0xbe });
        if !s.left_active {
            if s.lit_marker {
                let pos = d.position.get(cursor).copied().unwrap_or(0);
                if let Some((x, y)) = map_point(map, pos) {
                    v.push(Element::Disc {
                        color: YELLOW,
                        cx: x,
                        cy: y,
                        r: if track_4 { 4 } else { 2 },
                    });
                }
            }
            let x = d.abscissas().get(cursor).copied().unwrap_or(0);
            let lap = if x < d.positions_per_lap { 1 } else { 2 };
            v.push(text(
                format!("{} {lap}", T::Lap.at(i)),
                0xffffff,
                30,
                0x154,
                Align::Left,
                0,
            ));
        }
    } else {
        let lines = [
            (T::Speed.at(i), d.shown_speed(cursor), 0xe6),
            (T::LatAccn.at(i), d.lateral_shown(cursor), 0x104),
            (T::LongAccn.at(i), d.shown_longitudinal(cursor), 0x122),
        ];
        let (a, b) = ((0x32 - dv).max(0), (0xdc - dv).max(0));
        for (label, value, y) in lines {
            v.push(text(label, 0xffffff, 0x32 - dv, y, Align::Left, 0));
            v.push(text(
                value.to_string(),
                YELLOW,
                0xbe - dv,
                y,
                Align::Left,
                0,
            ));
            v.push(line(RED, a, y + 0xf, b, y + 0xf));
        }
    }

    // --- the curtain, the logo, the model and the footer ---
    if let Some(force) = curtain {
        v.push(Element::Strip {
            x: 0x12e,
            y: 0x8a,
            l: 0x148,
            a: 0xe3,
            force,
        });
    }
    v.push(Element::Side {
        car: menus.game.player_car,
        x: 0x230,
        y: 0x73,
    });
    v.push(text(model, YELLOW, 10, 0x96, Align::Left, 0));
    let top = format!("{} - {}", T::UpDown.at(i), T::ToggleGraphsStats.at(i));
    let (y_strip, strip, y_text) = if top.chars().count() > 0x1e {
        (0x1ae, 0x32, 0x1b0)
    } else {
        (0x1b8, 0x28, 0x1ba)
    };
    v.push(Element::Strip {
        x: 0,
        y: y_strip,
        l: 640,
        a: strip,
        force: FOOTER_FORCE,
    });
    v.push(text(top, 0xffffff, 0x1e, y_text, Align::Left, 0));
    v.push(text(
        format!("{} - {}", T::Enter.at(i), T::Next.at(i)),
        0xffffff,
        0x262,
        0x1ce,
        Align::Right,
        0,
    ));
    v.push(text(
        format!(
            "{}/{} - {}",
            T::Left.at(i),
            T::Right.at(i),
            T::MoveForwardBack.at(i)
        ),
        0xffffff,
        0x1e,
        0x1ce,
        Align::Left,
        0,
    ));
    v
}

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

fn mix(px: &mut [u8], color: [u8; 3], a: f32) {
    let from = f32::from(px[3]) / 255.0;
    let oa = a + from * (1.0 - a);
    if oa <= 0.0 {
        return;
    }
    for c in 0..3 {
        px[c] = ((f32::from(color[c]) * a + f32::from(px[c]) * from * (1.0 - a)) / oa).round() as u8;
    }
    px[3] = (oa * 255.0).round() as u8;
}

/// Paints the primitives (strips, lines, discs, circles, pixels) on a transparent 640×480 RGBA
/// image.
pub fn paint(scene: &[Element]) -> Vec<u8> {
    const L: i32 = 640;
    const A: i32 = 480;
    let mut img = vec![0u8; (L * A * 4) as usize];
    let mut point = |x: i32, y: i32, color: [u8; 3], a: f32| {
        if (0..L).contains(&x) && (0..A).contains(&y) {
            let o = ((y * L + x) * 4) as usize;
            mix(&mut img[o..o + 4], color, a);
        }
    };
    for e in scene {
        match *e {
            Element::Strip { x, y, l, a, force } => {
                let al = strip_alpha(force);
                for yy in y..y + a {
                    for xx in x..x + l {
                        point(xx, yy, [0, 0, 0], al);
                    }
                }
            }
            Element::Line {
                color,
                x0,
                y0,
                x1,
                y1,
            } => {
                let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
                let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
                let (mut x, mut y, mut error) = (x0, y0, dx + dy);
                loop {
                    point(x, y, rgb(color), 1.0);
                    if x == x1 && y == y1 {
                        break;
                    }
                    let e2 = 2 * error;
                    if e2 >= dy {
                        error += dy;
                        x += sx;
                    }
                    if e2 <= dx {
                        error += dx;
                        y += sy;
                    }
                }
            }
            Element::Disc { color, cx, cy, r } => {
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx * dx + dy * dy <= r * r {
                            point(cx + dx, cy + dy, rgb(color), 1.0);
                        }
                    }
                }
            }
            Element::Ring { color, cx, cy, r } => {
                for dy in -r..=r {
                    for dx in -r..=r {
                        let q = dx * dx + dy * dy;
                        if q <= r * r + r && q > r * r - r {
                            point(cx + dx, cy + dy, rgb(color), 1.0);
                        }
                    }
                }
            }
            Element::Point { color, x, y } => point(x, y, rgb(color), 1.0),
            _ => {}
        }
    }
    img
}

/// The brightness of a text under a curtain of strength `force`.
pub fn glow_under_curtain(force: u8) -> f32 {
    if force == 0 {
        1.0
    } else {
        f32::from(255 - force + 1) / 256.0
    }
}

// =============================================================================================
// A Bevy
// =============================================================================================

/// A piece of the screen: 0 = the image of the primitives, 1 = the map, 2 = the logo, 3.. = the
/// texts.
#[derive(Component, Debug, Clone, Copy)]
pub struct TelemetryPiece(pub usize);

#[derive(Default)]
pub struct AppTelemetryState {
    table: Option<Option<CarTable>>,
    maps: HashMap<bool, Vec<[i32; 6]>>,
    texts: HashMap<String, (Handle<Image>, Vec2)>,
    sprites: HashMap<u16, Option<(Handle<Image>, Vec2)>>,
    sides: HashMap<u32, Option<(Handle<Image>, Vec2)>>,
    canvas: Option<Handle<Image>>,
    last: Vec<Element>,
    inside: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_telemetry(
    mut commands: Commands,
    frontend: Res<AppMenus>,
    game: Res<Game>,
    backgrounds: Option<Res<Backgrounds>>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    root_dir: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<(
        &TelemetryPiece,
        &mut Node,
        &mut Visibility,
        &mut ImageNode,
    )>,
    mut state: Local<AppTelemetryState>,
) {
    let menus: &Menus = &frontend.0.menus;
    if pieces.is_empty() {
        if let Some(r) = root_dir.iter().next() {
            for i in 0..3 + TEXT_PIECES {
                let e = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ImageNode::default(),
                        Visibility::Hidden,
                        TelemetryPiece(i),
                    ))
                    .id();
                commands.entity(r).add_children(&[e]);
            }
        }
        return;
    }
    if menus.screen != frontend::TELEMETRY {
        if state.inside {
            println!("telemetry: left screen 33");
            state.inside = false;
        }
        for (_, _, mut vis, _) in pieces.iter_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    let root = game.runtime.root.clone();
    let track_4 = menus.game.track_number == frontend::TEST_CAR_14_TRACK;
    if !state.inside {
        state.inside = true;
        println!(
            "telemetry: entered — {} sample(s), track {}, car {}",
            menus.telemetry.sample_number(),
            menus.game.track_number,
            menus.game.player_car
        );
    }
    let table = state
        .table
        .get_or_insert_with(|| {
            let dll = root.join("Bin").join("frontend.dll");
            CarTable::open(&dll).ok()
        })
        .clone();
    let map = state
        .maps
        .entry(track_4)
        .or_insert_with(|| {
            std::fs::read(root.join("Bin").join("frontend.dll"))
                .map(|b| dll_map(&b, track_4))
                .unwrap_or_default()
        })
        .clone();
    let model = table
        .as_ref()
        .and_then(|t| t.car(menus.game.player_car))
        .map(|c| c.model.clone())
        .unwrap_or_default();
    let scene = scene(menus, &model, &map);
    let (Some(fonts), Some(w)) = (fonts, window.iter().next()) else {
        return;
    };
    let factor = menus_area(w)[1] / 480.0;
    // The image of the primitives is only rebuilt when the scene changes.
    if state.canvas.is_none() || state.last != scene {
        let rgba = paint(&scene);
        match state.canvas.clone() {
            Some(h) => {
                if let Some(mut im) = images.get_mut(&h) {
                    im.data = Some(rgba);
                }
            }
            None => state.canvas = Some(image(640, 480, rgba, &mut images)),
        }
        state.last = scene.clone();
    }
    let adjust = |node: &mut Node, x: f32, y: f32, l: f32, a: f32| {
        let (esq, top, lv, av) = (
            Val::Px(x * factor),
            Val::Px(y * factor),
            Val::Px(l * factor),
            Val::Px(a * factor),
        );
        if node.left != esq || node.top != top || node.width != lv || node.height != av {
            node.left = esq;
            node.top = top;
            node.width = lv;
            node.height = av;
        }
    };
    let request_map = scene.iter().find_map(|e| match e {
        Element::Map { id, x, y } => Some((*id, *x, *y)),
        _ => None,
    });
    let request_side = scene.iter().find_map(|e| match e {
        Element::Side { car, x, y } => Some((*car, *x, *y)),
        _ => None,
    });
    let texts: Vec<&Element> = scene
        .iter()
        .filter(|e| matches!(e, Element::Text { .. }))
        .collect();
    for (piece, mut node, mut vis, mut img) in pieces.iter_mut() {
        match piece.0 {
            0 => {
                let Some(h) = state.canvas.clone() else {
                    continue;
                };
                if img.image != h {
                    img.image = h;
                }
                adjust(&mut node, 0.0, 0.0, 640.0, 480.0);
                vis.set_if_neq(Visibility::Inherited);
            }
            1 => {
                let Some((id, x, y)) = request_map else {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                };
                let s = state
                    .sprites
                    .entry(id)
                    .or_insert_with(|| {
                        let package = backgrounds.as_deref()?.package()?;
                        let name = sprite_per_id(id, ResourceKind::F24)?.name;
                        let im = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
                        Some(without_black(&im, &mut images))
                    })
                    .clone();
                let Some((h, tam)) = s else {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                };
                img.image = h;
                img.color = Color::WHITE;
                adjust(&mut node, x as f32, y as f32, tam.x, tam.y);
                vis.set_if_neq(Visibility::Inherited);
            }
            2 => {
                let Some((car, x, y)) = request_side else {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                };
                let s = state
                    .sides
                    .entry(car)
                    .or_insert_with(|| {
                        let path = root
                            .join("Data")
                            .join("frontend")
                            .join("side")
                            .join(format!("{car}.f24"));
                        let im = std::fs::read(&path)
                            .ok()
                            .and_then(|b| F24Image::parse(&b).ok());
                        im.map(|i| without_black(&i, &mut images))
                    })
                    .clone();
                let Some((h, tam)) = s else {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                };
                img.image = h;
                img.color = Color::WHITE;
                adjust(&mut node, x as f32, y as f32, tam.x, tam.y);
                vis.set_if_neq(Visibility::Inherited);
            }
            n => {
                let Some(Element::Text {
                    text: t,
                    color,
                    x,
                    y,
                    align,
                    off,
                }) = texts.get(n - 3).copied()
                else {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                };
                if !state.texts.contains_key(t) {
                    let Some(f) = fonts.font(lmf_text::BIG_FONT) else {
                        continue;
                    };
                    let b = lmf_text::draw_block(
                        f,
                        &[Line::full(t.clone())],
                        WHITE.map(|c| f32::from(c) / 255.0),
                        false,
                        None,
                    );
                    let h = image(b.width, b.height, b.rgba, &mut images);
                    state
                        .texts
                        .insert(t.clone(), (h, Vec2::new(b.width as f32, b.height as f32)));
                }
                let (h, tam) = state.texts[t].clone();
                let x = match align {
                    Align::Left => *x as f32,
                    Align::Center => *x as f32 - (tam.x / 2.0).floor(),
                    Align::Right => *x as f32 - tam.x,
                };
                let [r, g, b] = rgb(*color);
                let k = glow_under_curtain(*off);
                img.image = h;
                img.color = Color::srgb(
                    f32::from(r) / 255.0 * k,
                    f32::from(g) / 255.0 * k,
                    f32::from(b) / 255.0 * k,
                );
                adjust(&mut node, x, *y as f32, tam.x, tam.y);
                vis.set_if_neq(Visibility::Inherited);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frontend::{TelemetrySample, TelemetryData};

    fn menus_in_33() -> Menus {
        let mut m = Menus::new();
        let a: Vec<TelemetrySample> = (0..30)
            .map(|i| TelemetrySample {
                speed: 60 + i,
                lateral: 0x80 + (i % 5) * 6,
                longitudinal: 0x80 + (i % 7) * 4,
                position: [1, 2, 60, 120, 180, 240, 270, 298][(i % 8) as usize],
            })
            .collect();
        m.open_telemetry(TelemetryData::from_samples(300, &a));
        m
    }

    fn texts(c: &[Element]) -> Vec<(&str, i32, i32)> {
        c.iter()
            .filter_map(|e| match e {
                Element::Text { text, x, y, .. } => Some((text.as_str(), *x, *y)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_33_begins_with_map_and_speed_profile() {
        let m = menus_in_33();
        let c = scene(&m, "Audi R8R", &[]);
        assert!(c.contains(&Element::Map {
            id: 24,
            x: 16,
            y: 190
        }));
        let t = texts(&c);
        assert!(t.contains(&("Speed Profile", 490, 140)));
        assert!(t.contains(&("350", 375, 150)));
        assert!(t.contains(&("0", 375, 325)));
        assert!(t.contains(&("Km/h", 355, 242)));
        assert!(t.contains(&("Distance", 490, 350)));
        assert!(t.contains(&("Lap 1", 30, 340)));
        assert!(t.contains(&("Audi R8R", 10, 150)));
        assert!(c.contains(&line(0xffffff, 380, 330, 600, 330)));
        assert!(c.contains(&line(0x777777, 600, 155, 600, 330)));
        assert!(c.contains(&Element::Side {
            car: 0,
            x: 560,
            y: 115
        }));
        assert!(t.contains(&("Enter - Next", 610, 462)));
        assert!(t.contains(&("Left/Right - Move Forward/Back", 30, 462)));
        assert!(t.contains(&("Up/Down - Toggle Graphs/Stats", 30, 442)));
        assert!(c.contains(&Element::Strip {
            x: 0,
            y: 440,
            l: 640,
            a: 40,
            force: 0x78
        }));
    }

    #[test]
    fn track_4_map_and_marker() {
        let mut m = menus_in_33();
        m.game.track_number = 4;
        let tab = vec![[5782, -33, -5900, 5390, -33, -5912]; 3];
        let c = scene(&m, "", &tab);
        assert!(c.contains(&Element::Map {
            id: 23,
            x: 45,
            y: 190
        }));
        let (ax, ay) = (150 - (-5900 / 80), 265 + 5782 / 80);
        let (bx, by) = (150 - (-5912 / 80), 265 + 5390 / 80);
        let expected = (ax + (bx - ax) / 2, ay - (ay - by) / 2);
        assert_eq!(map_point(&tab, 1), Some(expected));
        assert!(c.contains(&Element::Disc {
            color: YELLOW,
            cx: expected.0,
            cy: expected.1,
            r: 4
        }));
        m.step_with_keys(frontend::Input::Top, false, false);
        m.advance_telemetry(0.1);
        let c = scene(&m, "", &tab);
        assert!(c
            .iter()
            .any(|e| matches!(e, Element::Map { x, .. } if *x < 16)));
        assert!(!c.iter().any(|e| matches!(e, Element::Disc { .. })));
        assert!(!texts(&c).iter().any(|t| (t.1, t.2) == (30, 340)));
        assert_eq!(map_point(&tab, 99), None);
        let big = vec![[3000, 0, -3000, 0, 0, 0]; 300];
        assert_eq!(map_point(&big, 0), Some((155, 270)));
    }

    #[test]
    fn numbers_33_are_in_original_lines() {
        let mut m = menus_in_33();
        m.step_with_keys(frontend::Input::Top, false, false);
        for _ in 0..20 {
            m.advance_telemetry(1.0 / 30.0);
        }
        assert!(!m.telemetry_state.visible_map);
        let c = scene(&m, "", &[]);
        let t = texts(&c);
        assert!(t.contains(&("Speed", 50, 230)));
        assert!(t.contains(&("120", 190, 230)), "60 << 1");
        assert!(t.contains(&("Lat Accn", 50, 260)));
        assert!(t.contains(&("0", 190, 260)));
        assert!(t.contains(&("Long Accn", 50, 290)));
        assert!(c.contains(&line(RED, 50, 245, 220, 245)));
        assert!(c.contains(&line(RED, 50, 305, 220, 305)));
    }

    #[test]
    fn diagram_g_33_draws_disc_and_points() {
        let mut m = menus_in_33();
        m.step_with_keys(frontend::Input::Low, false, false);
        for _ in 0..80 {
            m.advance_telemetry(1.0 / 30.0);
        }
        assert!(!m.telemetry_state.visible_profile);
        m.step_with_keys(frontend::Input::Right, false, false);
        m.step_with_keys(frontend::Input::Right, false, false);
        let c = scene(&m, "", &[]);
        assert!(c.contains(&Element::Disc {
            color: 0x222222,
            cx: 480,
            cy: 255,
            r: 110
        }));
        assert!(c.contains(&Element::Ring {
            color: 0xaaaaaa,
            cx: 480,
            cy: 255,
            r: 110
        }));
        assert!(texts(&c).contains(&("G Diagram", 480, 153)));
        let points = c
            .iter()
            .filter(|e| matches!(e, Element::Point { color: 0x888800, .. }))
            .count();
        assert_eq!(points, 2, "one per sample before the cursor");
        assert!(c
            .iter()
            .any(|e| matches!(e, Element::Line { color: 0x666600, .. })));
    }

    #[test]
    fn curtain_33_and_one_strip_and_clears_texts() {
        let mut m = menus_in_33();
        m.step_with_keys(frontend::Input::Low, false, false);
        m.advance_telemetry(0.5);
        let c = scene(&m, "", &[]);
        let force = m.telemetry_curtain().unwrap();
        assert!(c.contains(&Element::Strip {
            x: 302,
            y: 138,
            l: 328,
            a: 227,
            force
        }));
        assert!(c.iter().any(|e| matches!(e, Element::Text { text, off, .. } if text == "Speed Profile" && *off == force)));
        assert!(glow_under_curtain(250) < 0.05 && glow_under_curtain(0) == 1.0);
    }

    #[test]
    fn long_footer_goes_up_strip() {
        let mut m = menus_in_33();
        m.options.language = 2;
        let c = scene(&m, "", &[]);
        assert!(c.contains(&Element::Strip {
            x: 0,
            y: 430,
            l: 640,
            a: 50,
            force: 0x78
        }));
        assert!(texts(&c)
            .iter()
            .any(|t| t.0.starts_with("Auf/Ab - ") && t.2 == 432));
    }

    #[test]
    fn primitive_paint() {
        let img = paint(&[
            line(0xff0000, 10, 10, 20, 10),
            Element::Disc {
                color: 0x00ff00,
                cx: 100,
                cy: 100,
                r: 3,
            },
            Element::Point {
                color: 0x0000ff,
                x: 5,
                y: 5,
            },
        ]);
        let px = |x: usize, y: usize| &img[(y * 640 + x) * 4..(y * 640 + x) * 4 + 4];
        assert_eq!(px(15, 10), &[255, 0, 0, 255]);
        assert_eq!(px(100, 102), &[0, 255, 0, 255]);
        assert_eq!(px(5, 5), &[0, 0, 255, 255]);
        assert_eq!(px(50, 50)[3], 0);
        let img = paint(&[
            line(0xffffff, 0, 0, 3, 0),
            Element::Strip {
                x: 0,
                y: 0,
                l: 2,
                a: 1,
                force: 250,
            },
        ]);
        assert!(
            img[0] < 20 && img[3] == 255,
            "the almost black strip over the white"
        );
        assert_eq!(img[4 * 3], 255, "outside the strip it stays white");
    }

    #[test]
    fn real_dll_map_has_258_and_562_records() {
        let dll = lm24_core::game_dir::root().join("Bin").join("frontend.dll");
        let Ok(b) = std::fs::read(&dll) else {
            println!("no frontend.dll — test skipped");
            return;
        };
        let a = dll_map(&b, true);
        let o = dll_map(&b, false);
        assert_eq!((a.len(), o.len()), (258, 562));
        assert_eq!(a[0], [5782, -33, -5900, 5390, -33, -5912]);
    }
}
