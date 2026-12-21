//! **The car effects**, chosen in the panel: **headlights on** and **damage**. The brake
//! temperature (the disc) lives in `wheels.rs`.
//!
//! - **Headlights** (`FUN_004044c0`, the first lights pass): the `GLARE` lights from `lmcars.ls` drawn
//!   as camera-facing sprites, added weighted by alpha (`SetAlpha(2, a)`, Bevy's `AlphaMode::Add`).
//!   This is `lm24-app`'s `car_lights.rs` (which is not a library) for a standing car: the headlight
//!   (record 102) only with the camera in front, `200·f²` with `f` = car front · camera axis; the
//!   rear light (record 100) only with the camera behind, `(0 + 0x80)·f²` (the smoothed brake value
//!   `+0x2654` is 0 when standing). **Left out:** the headlight noise (`RandModulo(0x32)` per frame;
//!   here it is 0, the noise-free form of `lights_quads` itself), the exhaust flame and the second
//!   pass (the glow on the ground, `FUN_004150f0`).
//! - **Damage** (`FUN_00479c30` + `ProjectModelVertices`): the same value in the 12 body zones (like
//!   the game's `LM24_DANO_TESTE`); each model vertex moves by its own `x`/`z` displacement
//!   ([`lm24_data::body_damage`]). With damage, broken lights go out (`light_intact`, zones `0..4`
//!   for the rear light and `8..12` for the headlight, like the game's `body_damage`).

use std::collections::HashMap;

use bevy::prelude::*;
use lm24_data::body_damage::{displacements, vertex_groups, VertexGroups, ZONES};
use lm24_data::car_lights::{GlareLight, HEADLIGHT_KIND, REAR_KIND};
use lm24_data::tex::TexFile;
use lm24_data::trk::TrkFile;
use lm24_engine::car::{Car, InWorld};
use lm24_render_bevy::BodyVertices;

use crate::state::State;

/// The maximum damage of a zone in the panel (the game's displacement saturates there:
/// `floor(30·200·0.025)`).
pub const MAX_DAMAGE: i32 = 100;

/// Rear light sprite record (`DAT_006f5370` = `0x6f43d0 + 100·0x28`).
const REAR_RECORD: usize = 100;
/// Headlight sprite record (UVs at `DAT_006f53d0..dc`).
const HEADLIGHT_RECORD: usize = 102;
/// `car[+0x554]+0x100`: 200 with the headlights on.
const HEADLIGHT_INTENSITY: f32 = 200.0;
/// Quad half width = `0.2·size` u (measured at 800×600).
const SIZE_SCALE: f32 = 0.2;
/// The headlight is `f · 3 ·` the size of the other lights (`0x49a75c = 3.0`).
const HEADLIGHT_SCALE: f32 = 3.0;
/// The other lights' pull towards the camera, along its front (`0x49a468 = 40`), in E.
const CAMERA_PULL: f32 = 40.0 / 4096.0;
/// The headlight's pull, along the ray to the camera (`0x49a764 = 100`), in E.
const HEADLIGHT_PULL: f32 = 100.0 / 4096.0;

/// A `GLARE` light with its local position (body u).
#[derive(Clone, Copy)]
struct Light {
    kind: i32,
    pos: [i16; 3],
    size: i32,
}

/// A light quad from the pool (created with the scene).
struct PooledQuad {
    entity: Entity,
    material: Handle<StandardMaterial>,
}

/// The scene's car, with what the effects need.
pub struct EffectsCar {
    car: Car,
    in_world: InWorld,
    /// `car+0x5b4` = the `nn` of `LMCARnn` (`FUN_00489240`): `0x1f..=0x3b` = yellow headlight.
    number_5b4: i32,
    lights: Vec<Light>,
    /// Image and mesh (with the record's UVs) of records 100 and 102.
    sprites: HashMap<usize, (Handle<Image>, Handle<Mesh>)>,
    pool: Vec<PooledQuad>,
    groups: VertexGroups,
    /// The damage already applied to the meshes.
    applied_damage: i32,
}

/// The effects of the built scene (`None` with no car).
#[derive(Resource, Default)]
pub struct SceneEffects(pub Option<EffectsCar>);

/// The body positions before damage (stored on the first dent).
#[derive(Component)]
pub struct OriginalPositions(Vec<[f32; 3]>);

/// The `nn` of `LMCARnn` (`FUN_00489240 @0x489376`: `(name[5]-'0')*10 + (name[6]-'0')`).
fn model_number(section: &str) -> i32 {
    let b = section.as_bytes();
    if b.len() >= 7 && b[5].is_ascii_digit() && b[6].is_ascii_digit() {
        i32::from(b[5] - b'0') * 10 + i32::from(b[6] - b'0')
    } else {
        0
    }
}

/// A 1×1 square with the record's UVs `[u0, v0, u1, v1]` (the game's `quad_with_uv`).
fn quad_with_uv(uv: [f32; 4]) -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};
    let [u0, v0, u1, v1] = uv;
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]],
    );
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[u0, v1], [u1, v1], [u1, v0], [u0, v0]]);
    m.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    m
}

/// Prepares the car effects: the `.ls` lights, the track sprites and a pool of quads.
#[allow(clippy::too_many_arguments)]
pub fn build(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    root: &std::path::Path,
    section: &str,
    trk: &TrkFile,
    tex: &TexFile,
    car: &Car,
    in_world: &InWorld,
) -> EffectsCar {
    let ls = lm24_core::game_dir::data_dir(root).join("lmcars").join("lmcars.ls");
    let glares: Vec<GlareLight> = lm24_data::ls::LevelScript::open(&ls)
        .ok()
        .and_then(|ls| lm24_data::car_lights::lights_per_model(&ls).remove(&section.to_ascii_uppercase()))
        .unwrap_or_default();
    // The body box as the viewer draws it (without the `FUN_004551e0` re-centring, which the game
    // also applies to the body; here neither the body nor the wheels get it).
    let lights: Vec<Light> = glares
        .iter()
        .filter(|g| g.kind == HEADLIGHT_KIND || g.kind == REAR_KIND)
        .map(|g| Light { kind: g.kind, pos: g.pos_local(car.mesh.bounds), size: g.size })
        .collect();
    let mut sprites = HashMap::new();
    for record in [REAR_RECORD, HEADLIGHT_RECORD] {
        if let Some((img, uv)) = crate::wheels::track_sprite(trk, tex, record) {
            sprites.insert(record, (images.add(img), meshes.add(quad_with_uv(uv))));
        } else {
            warn!("effects: the track has no sprite {record}");
        }
    }
    let pool = lights
        .iter()
        .map(|_| {
            let material = materials.add(StandardMaterial {
                base_color: lm24_render_bevy::raw_color::rgba(1.0, 1.0, 1.0, 0.0),
                unlit: true,
                cull_mode: None,
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                depth_bias: lm24_render_bevy::SUM_ORDER,
                ..default()
            });
            let entity = commands
                .spawn((
                    Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
                    MeshMaterial3d(material.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                ))
                .id();
            PooledQuad { entity, material }
        })
        .collect();
    let b = car.mesh.bounds;
    EffectsCar {
        car: car.clone(),
        in_world: in_world.clone(),
        number_5b4: model_number(section),
        lights,
        sprites,
        pool,
        groups: vertex_groups(&car.mesh.vertices, [b[0], b[1]], [b[4], b[5]]),
        applied_damage: 0,
    }
}

/// Is the light not broken? (the game's `light_intact`, `FUN_004044c0`.) `damage` = the 4 values of
/// the light's group; with damage off it is always intact.
fn light_intact(x: i16, damage: &[i32], enabled: bool) -> bool {
    if !enabled {
        return true;
    }
    let s = |a: usize, b: usize| damage[a].wrapping_add(damage[b]);
    if x > 0x45 {
        s(2, 0) < 0x32
    } else if x > 0x1d {
        (s(2, 0).wrapping_add(damage[1]).wrapping_add(damage[3]) >> 1) < 0x32
    } else {
        s(3, 1) < 0x32
    }
}

/// The camera block from the view direction (the game's `axes_from_direction`, checked in CE):
/// row 2 = −front, row 0 = up × row 2, row 1 = row 2 × row 0.
fn axes_from_direction(f: Vec3) -> [Vec3; 3] {
    let r2 = -f;
    let r0 = Vec3::new(r2.z, 0.0, -r2.x).normalize_or(Vec3::X);
    [r0, r2.cross(r0), r2]
}

/// `fVar16`: the car front (3rd column of the matrix) against `(e[2], e[5], −e[8])` of the camera
/// axes. `< 0` = the camera looks at the car's front.
fn axes_product(o: &[[f32; 3]; 3], e: &[Vec3; 3]) -> f32 {
    o[0][2] * e[0].z + o[1][2] * e[1].z - o[2][2] * e[2].z
}

/// The headlight sprite's screen rotation: `π·(m[2]·c[8] − m[8]·c[2])`, with `c[8] = −e[8]`, `c[2] = e[2]`.
fn headlight_rotation(o: &[[f32; 3]; 3], e: &[Vec3; 3]) -> f32 {
    std::f32::consts::PI * (o[0][2] * -e[2].z - o[2][2] * e[0].z)
}

/// Every frame: the car lights (with the headlights on) facing the camera.
pub fn lights(
    state: Res<State>,
    effects: Res<SceneEffects>,
    camera: Query<&Transform, lm24_render_bevy::MainCamera>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let Some(c) = effects.0.as_ref() else { return };
    let Ok(cam) = camera.single() else { return };
    let (cam_pos, cam_front) = (cam.translation, cam.forward().as_vec3());
    let axes = axes_from_direction(cam_front);
    let o = &c.in_world.orientation;
    let dot = axes_product(o, &axes);
    let damage = [state.damage; ZONES];
    let with_damage = state.damage > 0;
    for (l, q) in c.lights.iter().zip(&c.pool) {
        let drawing = if !state.headlights {
            None
        } else if l.kind == HEADLIGHT_KIND {
            (dot < 0.0 && light_intact(l.pos[0], &damage[8..12], with_damage)).then(|| {
                let a = (HEADLIGHT_INTENSITY * dot * dot).clamp(0.0, 255.0);
                let yellow = (0x1f..=0x3b).contains(&c.number_5b4);
                (a, [1.0, 1.0, if yellow { 0.0 } else { 1.0 }], HEADLIGHT_RECORD)
            })
        } else {
            (dot >= 0.0 && light_intact(l.pos[0], &damage[0..4], with_damage))
                .then(|| ((0x80 as f32 * dot * dot).clamp(0.0, 255.0), [1.0, 0.0, 0.0], REAR_RECORD))
        };
        let Some((a, color, record)) = drawing.filter(|d| d.0 >= 1.0) else {
            commands.entity(q.entity).try_insert(Visibility::Hidden);
            continue;
        };
        if let Some(mut m) = materials.get_mut(&q.material) {
            m.base_color = lm24_render_bevy::raw_color::rgba(color[0], color[1], color[2], a.floor() / 255.0);
            m.base_color_texture = c.sprites.get(&record).map(|s| s.0.clone());
        }
        if let Some((_, mesh)) = c.sprites.get(&record) {
            commands.entity(q.entity).try_insert(Mesh3d(mesh.clone()));
        }
        let headlight = l.kind == HEADLIGHT_KIND;
        let center = Vec3::from(c.in_world.point_in_world(l.pos.map(|v| f32::from(v) / 4096.0)));
        let base = l.size as f32 / 4096.0 * SIZE_SCALE;
        let (center, half) = if headlight {
            // Along the ray to the camera; the half side shrinks by the ratio of the distances.
            let half = base * dot * dot * HEADLIGHT_SCALE;
            let ray = cam_pos - center;
            let d = ray.length();
            if d > HEADLIGHT_PULL * 1.01 {
                let k = (d - HEADLIGHT_PULL) / d;
                (center + ray * (1.0 - k), half * k)
            } else {
                (center, half)
            }
        } else {
            (center - cam_front * CAMERA_PULL, base)
        };
        let mut t = Transform::from_translation(center).looking_at(cam_pos, Vec3::Y);
        if headlight {
            t.rotate_local_z(headlight_rotation(o, &axes));
        }
        t.scale = Vec3::splat(2.0 * half.max(1e-5));
        commands.entity(q.entity).try_insert((t, Visibility::Inherited));
    }
}

/// Dents the body meshes when the panel's damage changes.
pub fn dent(
    state: Res<State>,
    mut effects: ResMut<SceneEffects>,
    bodies: Query<(Entity, &BodyVertices, &Mesh3d, Option<&OriginalPositions>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    let Some(c) = effects.0.as_mut() else { return };
    if c.applied_damage == state.damage || bodies.is_empty() {
        return;
    }
    let disp = displacements(&c.groups, &[state.damage; ZONES], c.car.mesh.vertices.len());
    for (e, v, mesh, original) in &bodies {
        let Some(mut m) = meshes.get_mut(&mesh.0) else { continue };
        let base = match original {
            Some(o) => o.0.clone(),
            None => match m.attribute(Mesh::ATTRIBUTE_POSITION) {
                Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) => {
                    commands.entity(e).insert(OriginalPositions(p.clone()));
                    p.clone()
                }
                _ => continue,
            },
        };
        if base.len() != v.model.len() {
            continue;
        }
        let new: Vec<[f32; 3]> = base
            .iter()
            .zip(&v.model)
            .map(|(p, &k)| {
                let d = disp.get(k as usize).copied().unwrap_or([0; 3]);
                let (dx, dz) = (d[0] as f32, d[2] as f32);
                std::array::from_fn(|i| p[i] + v.axis_x[i] * dx + v.axis_z[i] * dz)
            })
            .collect();
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, new);
    }
    c.applied_damage = state.damage;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_number_is_the_nn_of_the_name() {
        assert_eq!(model_number("LMCAR02"), 2);
        assert_eq!(model_number("LMCAR73"), 73);
        assert_eq!(model_number("X"), 0);
    }

    /// The camera in front of the car gives `fVar16 < 0` (headlight) and behind `>= 0` (rear light).
    #[test]
    fn front_and_rear_by_camera_side() {
        for front in [[0.0f32, 1.0], [0.6, -0.8]] {
            let o = crate::scene::orientation_facing(front);
            let f = Vec3::new(front[0], 0.0, front[1]);
            assert!(axes_product(&o, &axes_from_direction(-f)) < 0.0, "{front:?} in front");
            assert!(axes_product(&o, &axes_from_direction(f)) > 0.0, "{front:?} behind");
        }
    }

    /// With the installation: LMCAR02 has headlights and rear lights in the `.ls`, and maximum damage
    /// breaks them all.
    #[test]
    fn lmcar02_has_lights_and_max_damage_breaks_them() {
        let root = crate::state::game_root();
        let Ok(car) = Car::from_install(&root, "LMCAR02") else {
            eprintln!("no installation at {}: test skipped", root.display());
            return;
        };
        let ls = lm24_core::game_dir::data_dir(&root).join("lmcars").join("lmcars.ls");
        let ls = lm24_data::ls::LevelScript::open(ls).expect("lmcars.ls");
        let glares = lm24_data::car_lights::lights_per_model(&ls).remove("LMCAR02").expect("GLARE");
        assert!(glares.iter().any(|g| g.kind == HEADLIGHT_KIND));
        assert!(glares.iter().any(|g| g.kind == REAR_KIND));
        let max = [MAX_DAMAGE; ZONES];
        for g in &glares {
            let x = g.pos_local(car.mesh.bounds)[0];
            assert!(!light_intact(x, &max[0..4], true));
            assert!(light_intact(x, &[0; 4], true));
        }
    }
}
