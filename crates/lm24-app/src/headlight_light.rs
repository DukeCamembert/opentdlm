//! The headlights lighting the track.
//!
//! - Only with a daylight below 64 (`0x6fd954 = 0x6fd79c·4 < 0xff`): night and storm. The colour
//!   of each track vertex is then multiplied by `L >> 8` (`FUN_0044fa50`), with
//!   `L = min(255, 0x6fd404 + headlight)` and `0x6fd404 = 0x6fd79c·4`. Faces with codes 1 and 7
//!   (`0x4a7900[c] & 0x82`) are left out.
//! - The headlight at a point is `FUN_00402310`.
//!
//! Here `0x6fd404` goes in the material colour and only the meshes near a headlight take the ratio
//! `L / 0x6fd404`, which goes into the track colour table ([`TrackColors::ratio`]): the meshes do not
//! change.

use std::collections::HashMap;

use bevy::prelude::*;
use lm24_render_bevy::track_colors::{TrackColors, TrackMaterial};
use lm24_render_bevy::{raw_color, CellColor, TrackCell, Darken, MaterialsThatDarken, EdgePanel};

use crate::drawing_bevy::{FrameDrawing, HeadlightToDraw};
use crate::car_lights::{whole_light, CarLight};

/// `GLARE` of type 1: the headlight.
const HEADLIGHT_KIND: i32 = 1;

/// `0x6fd404`, or `None` with enough light (`0x6fd954 = 0`).
pub fn night_light(light_6fd79c: u8) -> Option<i32> {
    let v = i32::from(light_6fd79c) * 4;
    (v < 0xff).then_some(v)
}

/// The colour of a material that darkens: `k` (`0x6fd404 / 256`, `1` by day) and, on opaque panels,
/// the tint.
pub fn material_color(k: f32, ink: Option<[u8; 3]>) -> [f32; 3] {
    ink.map_or([k; 3], |t| t.map(|v| f32::from(v) / 255.0 * k))
}

/// `FUN_00402310`: the car's headlight (`pos` in u, `orient` of the node) at a point, up to 256.
pub fn headlight_in_point(p: [i32; 3], pos: [i32; 3], orient: &[i16; 9]) -> i32 {
    let d = [0, 1, 2].map(|k| p[k].wrapping_sub(pos[k]));
    if d.iter().any(|v| v.wrapping_abs() >= 0x4001) {
        return 0;
    }
    let axis = |c: usize| {
        (0..3)
            .fold(0i32, |s, k| s.wrapping_add(i32::from(orient[3 * k + c]).wrapping_mul(d[k])))
            >> 0x13
    };
    let (x, y, mut z) = (axis(0), axis(1), axis(2) - 0x5a);
    if z > 0 {
        z *= 2;
    }
    (0x100 - ((x * x) >> 1) - y * y - ((z * z) >> 6)).max(0)
}

/// The point at `dist` ahead of the car.
fn front(pos: [i32; 3], orient: &[i16; 9], dist: i32) -> [i32; 3] {
    [0, 1, 2].map(|k| pos[k] + ((i32::from(orient[3 * k + 2]) * dist) >> 12))
}

/// `FUN_004103d0`: the segment `a → b` enters the box (`[min, max]` per axis).
fn segment_in_box(box_: &[[i32; 2]; 3], a: [i32; 3], b: [i32; 3]) -> bool {
    let outside = |p: [i32; 3], k: usize, side: usize| {
        if side == 0 { p[k] < box_[k][0] } else { p[k] > box_[k][1] }
    };
    let sides = || (0..3).flat_map(|k| [(k, 0), (k, 1)]);
    if sides().any(|(k, l)| outside(a, k, l) && outside(b, k, l)) {
        return false;
    }
    sides().filter(|&(k, l)| outside(a, k, l) != outside(b, k, l)).any(|(k, l)| {
        let t = (box_[k][l] - a[k]) as f32 / (b[k] - a[k]) as f32;
        (0..3).filter(|&o| o != k).all(|o| {
            let v = ((b[o] - a[o]) as f32 * t + a[o] as f32).floor() as i32;
            (box_[o][0]..=box_[o][1]).contains(&v)
        })
    })
}

/// `FUN_00410d10`: the headlight can reach the box.
pub fn headlight_arrives_box(box_: &[[i32; 2]; 3], pos: [i32; 3], orient: &[i16; 9]) -> bool {
    for dist in [0x2d00, 0x1680] {
        let p = front(pos, orient, dist);
        let q = [0, 1, 2].map(|k| p[k].clamp(box_[k][0], box_[k][1]));
        // The height does not count for being inside.
        if (q[0] == p[0] && q[2] == p[2]) || headlight_in_point(q, pos, orient) > 0 {
            return true;
        }
    }
    segment_in_box(box_, pos, front(pos, orient, 0x4380))
}

/// `car+0x1e98` (`FUN_00402580`): the part of the headlights still intact, in Q12.
pub fn whole_headlights(lights: &[CarLight], f: &HeadlightToDraw) -> i32 {
    let headlights = || lights.iter().filter(|l| l.kind == HEADLIGHT_KIND);
    let n = headlights().count();
    if !f.damage_on || n == 0 {
        return 0x1000;
    }
    let whole = headlights().filter(|l| whole_light(l.pos[0], &f.body_damage[8..12], true)).count();
    (whole as f32 / n as f32 * 4096.0).floor() as i32
}

/// A lit headlight: position in u, orientation and strength (Q12).
#[derive(Clone, Copy)]
struct Lit {
    pos: [i32; 3],
    orient: [i16; 9],
    force: i32,
}

/// `L` at a vertex (`FUN_00411020`): `0x6fd404` plus each headlight, capped at 255 after each sum.
fn vertex_light(fd404: i32, lit: &[Lit], p: [i32; 3]) -> i32 {
    lit.iter().fold(fd404, |l, a| {
        (l + ((headlight_in_point(p, a.pos, &a.orient) * a.force) >> 12)).min(0xff)
    })
}

/// What this system keeps between frames.
#[derive(Default)]
pub struct Kept {
    /// The `0x6fd404` and the panel tint that the materials have.
    in_materials: (Option<i32>, Option<[u8; 3]>),
    /// The track meshes with the headlight ratio in the table.
    lit_cells: Vec<Entity>,
    /// The lit panels: the shared mesh and their own.
    panels: HashMap<Entity, (Handle<Mesh>, Handle<Mesh>)>,
    lit_panels: Vec<Entity>,
    logged: bool,
    /// The last state of the camera car's headlight that was logged.
    headlight: Option<bool>,
}

fn in_u(p: [f32; 3]) -> [i32; 3] {
    p.map(|v| (v * 4096.0).round() as i32)
}

/// How many track meshes [`light_track`] has rewritten in the table (for measurements).
pub static HEADLIGHT_MESHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[allow(clippy::too_many_arguments)]
pub fn light_track(
    drawing: Option<Res<FrameDrawing>>,
    race: Option<Res<crate::Race>>,
    menus: Option<Res<crate::menus::AppMenus>>,
    that_darken: Option<Res<MaterialsThatDarken>>,
    cells: Query<(Entity, &TrackCell, &CellColor), (With<Darken>, Without<EdgePanel>)>,
    table: Option<ResMut<TrackColors>>,
    mut panels: Query<(Entity, &Transform, &mut Mesh3d), (With<Darken>, With<EdgePanel>)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    track_materials: Option<ResMut<Assets<TrackMaterial>>>,
    mut g: Local<Kept>,
) {
    let _stopwatch = crate::fps_counter::stopwatch(crate::fps_counter::Part::Colouring);
    let (Some(d), Some(c), Some(q), Some(mut meshes), Some(mut materials)) =
        (drawing, race, that_darken, meshes, materials)
    else {
        return;
    };
    if q.is_changed() {
        *g = Kept::default();
    }
    let night = night_light(d.frame_link.clock.dark);
    // The clock tint `0x6fd940` (`0x6fe23e` of the panels).
    let ink = (d.frame_link.clock.dark != 0).then_some(d.frame_link.clock.fog);
    if g.in_materials != (night, ink) {
        g.in_materials = (night, ink);
        let k = night.map_or(1.0, |v| v as f32 / 256.0);
        let set = |m: &mut StandardMaterial, c: [f32; 3]| {
            let a = m.base_color.alpha();
            m.base_color = raw_color::rgba(c[0], c[1], c[2], a);
        };
        for h in &q.track {
            if let Some(mut m) = materials.get_mut(h) {
                set(&mut m, material_color(k, None));
            }
        }
        for h in &q.opaque_panels {
            if let Some(mut m) = materials.get_mut(h) {
                set(&mut m, material_color(k, ink));
            }
        }
        if let Some(mut tm) = track_materials {
            for h in &q.track_table {
                if let Some(mut m) = tm.get_mut(h) {
                    set(&mut m.base, material_color(k, None));
                }
            }
        }
    }
    // The camera car (`0x4bc634`): the player, or the one the demo camera follows.
    let from_camera = if c.0.without_player() || c.0.replay_4bc816 {
        c.0.table_car(d.demo.car_4bc634).unwrap_or(0)
    } else {
        0
    };
    let all = menus.is_none_or(|m| m.0.menus.options.detail.values[7] == 1);
    let mut lit: Vec<Lit> = Vec::new();
    let fd404 = night.unwrap_or(0xff);
    if night.is_some() {
        let is_lit = |f: &HeadlightToDraw, force| Lit {
            pos: f.pos.map(|v| v >> 6),
            orient: f.orient,
            force,
        };
        if let Some(f) = d.headlights.get(from_camera).filter(|f| f.on) {
            lit.push(is_lit(f, whole_headlights(d.car_lights(from_camera), f)));
        }
        if all {
            let other = d.headlights.iter().enumerate().filter(|(i, f)| *i != from_camera && f.on);
            lit.extend(other.map(|(_, f)| is_lit(f, 0x1000)));
        }
    }
    let headlight = d.headlights.get(from_camera).map(|f| f.on);
    if g.headlight != headlight {
        g.headlight = headlight;
        println!(
            "headlight of the camera car: {headlight:?}, light {} (sky {:?}; lights the track below 64)",
            d.frame_link.clock.dark, d.frame_link.code_co
        );
    }
    // The cells.
    let mut now = Vec::new();
    let mut table = table;
    for (e, cel, cc) in &cells {
        let Some(t) = table.as_mut() else { break };
        let Some(box_) = q.boxes.get(cel.0) else { continue };
        // Only the drawn cells; a lit one that left the view is handled when it comes back.
        if d.last.visible_cells.as_ref().is_some_and(|v| !v.contains(&cel.0)) {
            if g.lit_cells.contains(&e) {
                now.push(e);
            }
            continue;
        }
        let near: Vec<Lit> = lit
            .iter()
            .filter(|a| headlight_arrives_box(box_, a.pos, &a.orient))
            .copied()
            .collect();
        let wa = g.lit_cells.contains(&e);
        if near.is_empty() && !wa {
            continue;
        }
        let (start, n) = (cc.start as usize, cc.count as usize);
        let TrackColors { ratio, positions, dirty, .. } = &mut **t;
        let (Some(ratio), Some(positions)) = (ratio.get_mut(start..start + n), positions.get(start..start + n))
        else {
            continue;
        };
        let mut changed = false;
        for (r, p) in ratio.iter_mut().zip(positions) {
            let new = if near.is_empty() {
                1.0
            } else {
                vertex_light(fd404, &near, *p) as f32 / fd404 as f32
            };
            if *r != new {
                *r = new;
                changed = true;
            }
        }
        if changed {
            *dirty = true;
            HEADLIGHT_MESHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        if !near.is_empty() {
            now.push(e);
        }
    }
    if !g.logged && !now.is_empty() {
        g.logged = true;
        println!(
            "headlights on the track: {} on, light {} (0x6fd404 {fd404}), {} meshes lit",
            lit.len(),
            d.frame_link.clock.dark,
            now.len()
        );
    }
    g.lit_cells = now;
    // The panels: only the camera car's headlight, without the strength (`(*0x6fd410)` =
    // `FUN_00402310`).
    let from_camera = d.headlights.get(from_camera).filter(|f| night.is_some() && f.on);
    let mut now = Vec::new();
    for (e, t, mut mesh) in &mut panels {
        let light = from_camera.and_then(|f| {
            let pos = f.pos.map(|v| v >> 6);
            let pe = in_u(t.translation.to_array());
            if (0..3).any(|k| (pe[k] - pos[k]).abs() > 0x8000) {
                return None;
            }
            let origin = g.panels.get(&e).map_or(&mesh.0, |p| &p.0);
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(ps)) =
                meshes.get(origin)?.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                return None;
            };
            let colors: Vec<[f32; 4]> = ps
                .iter()
                .map(|p| {
                    let v = [pe[0], pe[1] + (p[1] * 4096.0).round() as i32, pe[2]];
                    let l = (fd404 + headlight_in_point(v, pos, &f.orient)).min(0xff);
                    let r = l as f32 / fd404 as f32;
                    [r, r, r, 1.0]
                })
                .collect();
            colors.iter().any(|k| k[0] != 1.0).then_some(colors)
        });
        match light {
            Some(colors) => {
                let (_, own) = match g.panels.get(&e) {
                    Some(p) => p.clone(),
                    None => {
                        let Some(copy) = meshes.get(&mesh.0).cloned() else { continue };
                        let p = (mesh.0.clone(), meshes.add(copy));
                        g.panels.insert(e, p.clone());
                        p
                    }
                };
                if let Some(mut m) = meshes.get_mut(&own) {
                    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
                }
                if mesh.0 != own {
                    mesh.0 = own;
                }
                now.push(e);
            }
            None if g.lit_panels.contains(&e) => {
                if let Some(p) = g.panels.get(&e) {
                    mesh.0 = p.0.clone();
                }
            }
            None => {}
        }
    }
    g.lit_panels = now;
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    #[test]
    fn opaque_panels_carry_ink() {
        assert_eq!(material_color(1.0, None), [1.0; 3]);
        assert_eq!(material_color(1.0, Some([255, 0, 51])), [1.0, 0.0, 0.2]);
        assert_eq!(material_color(0.5, Some([255, 255, 255])), [0.5; 3]);
    }

    #[test]
    fn only_has_night_below_64_light() {
        assert_eq!(night_light(191), None);
        assert_eq!(night_light(64), None);
        assert_eq!(night_light(63), Some(252));
        assert_eq!(night_light(4), Some(16));
    }

    #[test]
    fn headlight_is_one_cone_front_car() {
        let f = |p| headlight_in_point(p, [0; 3], &ID);
        assert_eq!(f([0, 0, 90 * 128]), 0x100, "the maximum at 90 units of 128 u");
        // `z = −90`: `8100 >> 6 = 126`.
        assert_eq!(f([0, 0, 0]), 256 - 126);
        assert_eq!(f([0, 0, 110 * 128]), 256 - 25);
        assert_eq!(f([0, 0, -0x2000]), 0, "no light behind");
        assert_eq!(f([23 * 128, 0, 90 * 128]), 0, "23² / 2 > 256");
        assert_eq!(f([0, 0, 0x4001]), 0);
    }

    #[test]
    fn cell_box_filters_that_headlight_does_not_reach() {
        let box_ = |x: i32, z: i32| [[x, x + 0x2000], [-100, 100], [z, z + 0x2000]];
        assert!(headlight_arrives_box(&box_(-0x1000, 0x2000), [0; 3], &ID));
        assert!(headlight_arrives_box(&box_(-0x1000, -0x1000), [0; 3], &ID));
        assert!(!headlight_arrives_box(&box_(0x4000, 0x2000), [0; 3], &ID));
        assert!(!headlight_arrives_box(&box_(-0x1000, -0x6000), [0; 3], &ID));
        assert!(segment_in_box(&box_(-0x1000, 0x4000), [0; 3], [0, 0, 0x4380]));
    }

    #[test]
    fn vertex_sum_headlight_light_until_255() {
        let a = |force| Lit { pos: [0; 3], orient: ID, force };
        let p = [0, 0, 0];
        assert_eq!(vertex_light(16, &[], p), 16);
        assert_eq!(vertex_light(16, &[a(0x1000)], p), 16 + 130);
        assert_eq!(vertex_light(16, &[a(0x800)], p), 16 + 65, "a broken headlight");
        assert_eq!(vertex_light(16, &[a(0x1000), a(0x1000)], p), 255);
    }
}
