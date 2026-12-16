//! The car shadow in the window (`DrawObjectOverlay` `0x4605c0`; `lm24_engine::car_shadow`).
//!
//! - The corners: those of `CarBuildPosePlayer` (`0x441170`) for the player and of `CarBuildPoseAi`
//!   (`0x4364f0`, the same code) for each AI car.
//! - Blending: `SetAlpha(1, −0x80)` = `SRCALPHA/INVSRCALPHA` with `a = 0x80` in all vertices →
//!   `AlphaMode::Blend`, colour `(0,0,0)` with alpha `0x80/255`.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::drawing_bevy::FrameDrawing;
use crate::car_lights::load_record_sprites;
use lm24_engine::car_shadow as s;

/// The shadow record in table `0x6f43e0` (`(0x6f4e08 − 0x6f43e0) / 0x28`).
pub const SHADOW_RECORD: usize = 65;

/// The shadow mesh: a single one, with one quad per car of the visible list.
#[derive(Default)]
pub struct ShadowMesh {
    entity: Option<(Entity, Handle<Mesh>)>,
    /// The corners of the last frame: the mesh is only rewritten when they change.
    last: Vec<[f32; 3]>,
    material: Option<Handle<StandardMaterial>>,
    track: Option<Option<u32>>,
    texture: Option<(Handle<Image>, [f32; 4])>,
    logged: bool,
}

/// The 4 corners of the player's shadow, in `u` in world space, or `None` without a shadow.
#[cfg(test)]
pub fn player_corners(
    e: &crate::simulation::RaceState,
    box_: [i16; 6],
    sun: [i16; 3],
) -> Option<[[i32; 3]; 4]> {
    player_corners_in_regions(e, box_, sun, 0)
}

/// The same with the region bits `obj+0xd8`: with `0x4000` `CarBuildPosePlayer` does not stretch
/// the box by the sun.
pub fn player_corners_in_regions(
    e: &crate::simulation::RaceState,
    box_: [i16; 6],
    sun: [i16; 3],
    regions: u32,
) -> Option<[[i32; 3]; 4]> {
    photo_corners(e.shadow_photo.as_ref()?, e.car.pos, &e.ground, box_, sun, regions)
}

/// The corners of a car from the [`crate::simulation::ShadowPhoto`] of its last `CarBuildPose*`.
pub fn photo_corners(
    f: &crate::simulation::ShadowPhoto,
    pos: [i32; 3],
    ground: &[lm24_engine::ground::GroundTriangle],
    box_: [i16; 6],
    sun: [i16; 3],
    regions: u32,
) -> Option<[[i32; 3]; 4]> {
    let probe = f.probe.as_ref().map(Option::as_ref);
    let c = corners_in(f.wheels.as_ref(), f.pos, f.orient, ground, probe, box_, sun, regions)?;
    let d: [i32; 3] = std::array::from_fn(|i| (pos[i] >> 6) - (f.pos[i] >> 6));
    Some(c.map(|v| [0, 1, 2].map(|i| v[i] + d[i])))
}

/// The 4 corners of the shadow of any car. `CarBuildPosePlayer` (`0x441170`) and `CarBuildPoseAi`
/// (`0x4364f0`) run the same code.
#[cfg(test)]
pub fn corners_of_one_car(
    wheels: Option<&[Option<lm24_engine::ground::GroundContact>; 4]>,
    car: &lm24_data::car_sim::CarState,
    ground: &[lm24_engine::ground::GroundTriangle],
    probe: Option<Option<&lm24_engine::ground::GroundContact>>,
    box_: [i16; 6],
    sun: [i16; 3],
    regions: u32,
) -> Option<[[i32; 3]; 4]> {
    corners_in(wheels, car.pos, car.orient, ground, probe, box_, sun, regions)
}

/// [`corners_of_one_car`] with the position (`car+0x18..0x20`) and orientation of the car given
/// separately.
#[allow(clippy::too_many_arguments)]
fn corners_in(
    wheels: Option<&[Option<lm24_engine::ground::GroundContact>; 4]>,
    pos: [i32; 3],
    orient: [i16; 9],
    ground: &[lm24_engine::ground::GroundTriangle],
    probe: Option<Option<&lm24_engine::ground::GroundContact>>,
    box_: [i16; 6],
    sun: [i16; 3],
    regions: u32,
) -> Option<[[i32; 3]; 4]> {
    let q = 4096.0f32;
    let pos_u = pos.map(|v| v >> 6);
    let wheels = wheels?;
    let plane = if let [Some(r0), Some(r1), Some(r2), Some(r3)] = wheels {
        // The 4 wheels on the ground (`0x44141a..0x441585`): the face normals and the contact
        // points.
        let r = [r0, r1, r2, r3];
        let normal = r.map(|c| c.normal_q12);
        let points = r.map(|c| crate::simulation_step::WheelContact::from_ground(c).point_u);
        s::wheel_four_plane(normal, points)
    } else {
        // A wheel without contact (`0x7fff`): the vertical probe of the body
        // (`BodyGroundContact`/`GroundContactFallback`).
        let c = match probe {
            Some(c) => c.copied(),
            None => {
                let a = pos_u.map(|v| v as f32 / q);
                let b = [a[0], (pos_u[1] - s::PROBE_U_RANGE) as f32 / q, a[2]];
                lm24_engine::ground::wheel_contact(ground, a, b)
            }
        };
        s::body_probe_plane(pos_u, c.as_ref().map(|c| (&c.normal_q12, c.t_q12)))?
    };
    let c = s::shadow_corners(
        s::box_to_sun(box_, orient, sun, regions & 0x4000 != 0),
        orient,
        pos_u,
        plane,
        s::MINIMUM_GROUND,
    )?;
    Some(c.map(|v| [0, 1, 2].map(|i| pos_u[i] + i32::from(v[i]))))
}

/// Moves a corner 100 `u` closer to the camera along the ray (`max(near, z − 100)` in the
/// original).
fn advance(corner_e: Vec3, eye: Vec3, front: Vec3, near: f32) -> Option<Vec3> {
    let v = corner_e - eye;
    let z = v.dot(front);
    if z < near {
        return None;
    }
    let new = (z - s::DEPTH_U_ADVANCE / 4096.0).max(near);
    Some(eye + v * (new / z))
}

/// The region bits `obj+0xd8` at the car's point.
pub fn car_bits(c: &crate::race::Race, car: &lm24_data::car_sim::CarState) -> u32 {
    let regions = c
        .path
        .node_track
        .as_ref()
        .map(|p| p.regions.as_slice())
        .unwrap_or(&[]);
    crate::car_light::region_bits(regions, car.pos.map(|v| v >> 6))
}

/// The corners (`O+0x98..0xb0`, in `u` in world space) of each car, the player first.
pub fn corners_of_all(c: &crate::race::Race, sun: [i16; 3]) -> Vec<Option<[[i32; 3]; 4]>> {
    let mut all: Vec<Option<[[i32; 3]; 4]>> = Vec::with_capacity(1 + c.ai.len());
    all.push(c.shadow_box.filter(|_| !c.without_player()).and_then(|box_| {
        player_corners_in_regions(&c.player, box_, sun, car_bits(c, &c.player.car))
    }));
    for (k, a) in c.ai.iter().enumerate() {
        all.push(c.shadow_box_of(k + 1).and_then(|box_| {
            let f = a.shadow_photo.as_ref()?;
            photo_corners(f, a.car.pos, &c.player.ground, box_, sun, car_bits(c, &a.car))
        }));
    }
    all
}

/// Draws the shadow of the player and of each AI car.
#[allow(clippy::too_many_arguments)]
pub fn draw_shadow(
    drawing: Option<Res<FrameDrawing>>,
    race: Option<Res<crate::Race>>,
    mut commands: Commands,
    camera: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut mesh: Local<ShadowMesh>,
    (game, choice, images): (
        Option<Res<crate::Game>>,
        Option<Res<crate::menus::Choice>>,
        Option<ResMut<Assets<Image>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let Some(race) = race else {
        if let Some((e, _)) = mesh.entity.take() {
            commands.entity(e).try_despawn();
        }
        mesh.material = None;
        mesh.track = None;
        return;
    };
    let number = choice.as_deref().and_then(|e| e.track);
    if mesh.track != Some(number) {
        mesh.track = Some(number);
        mesh.texture = match (game.as_deref(), images) {
            (Some(j), Some(mut img)) => load_record_sprites(
                j,
                number,
                &[SHADOW_RECORD],
                &mut img,
                &mut meshes,
            )
            .remove(&SHADOW_RECORD)
            .map(|sp| (sp.image, sp.uv)),
            _ => None,
        };
        // The texture changes with the track: the material is created again.
        if let Some((e, _)) = mesh.entity.take() {
            commands.entity(e).try_despawn();
        }
        mesh.material = None;
    }
    let Ok((cam, projection)) = camera.single() else {
        return;
    };
    let eye = cam.translation();
    let front = cam.forward().as_vec3();
    let near = match projection {
        Projection::Perspective(p) => p.near,
        _ => 0.0,
    };
    let sun = drawing
        .as_deref()
        .map_or([0; 3], FrameDrawing::sun_direction);
    let mut all = corners_of_all(&race.0, sun);
    // `RaceRender` only draws the shadow of the cars in the visible list (`0x458d81`).
    if let Some(d) = drawing.as_deref() {
        for (_, s) in all.iter_mut().enumerate().filter(|(k, _)| d.not_if_draws(*k)) {
            *s = None;
        }
    }
    if !mesh.logged {
        if let Some(Some(k)) = all.first() {
            mesh.logged = true;
            println!(
                "car shadow: drawing (corners u {k:?}, texture {}, {} car(s))",
                if mesh.texture.is_some() {
                    "record 65"
                } else {
                    "none"
                },
                all.len()
            );
        }
    }
    let [u0, v0, u1, v1] = mesh.texture.as_ref().map_or([0.0, 0.0, 1.0, 1.0], |t| t.1);
    // `0x98 (u0,v0)`, `0xa0 (u0,v1)`, `0xb0 (u1,v1)`, `0xa8 (u1,v0)`.
    let uvs = [[u0, v0], [u0, v1], [u1, v1], [u1, v0]];
    let texture = mesh.texture.as_ref().map(|t| t.0.clone());
    let material = mesh
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: lm24_render_bevy::raw_color::rgba(
                    0.0,
                    0.0,
                    0.0,
                    f32::from(s::ALPHA) / 255.0,
                ),
                base_color_texture: texture,
                unlit: true,
                cull_mode: None,
                alpha_mode: AlphaMode::Blend,
                ..default()
            })
        })
        .clone();
    // Each visible car gives the 4 corners of its quad; a corner before the near plane drops the
    // quad.
    let mut pos: Vec<[f32; 3]> = Vec::new();
    for k in all.iter().flatten() {
        let quad: Option<Vec<[f32; 3]>> = s::QUAD_ORDER
            .iter()
            .map(|&j| {
                let p = Vec3::from(k[j].map(|v| v as f32 / 4096.0));
                advance(p, eye, front, near).map(|p| p.to_array())
            })
            .collect();
        pos.extend(quad.into_iter().flatten());
    }
    if mesh.entity.is_some() && pos == mesh.last {
        return;
    }
    if pos.is_empty() {
        // A mesh without vertices cannot be sent to the card: it is hidden and the previous one
        // stays.
        if let Some((e, _)) = &mesh.entity {
            commands.entity(*e).try_insert(Visibility::Hidden);
        }
        mesh.last = pos;
        return;
    }
    let n = pos.len();
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos.clone());
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs.iter().copied().cycle().take(n).collect::<Vec<_>>());
    m.insert_indices(Indices::U32(
        (0..n as u32 / 4).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect(),
    ));
    mesh.last = pos;
    match &mesh.entity {
        Some((e, h)) => {
            if let Some(mut target) = meshes.get_mut(h) {
                *target = m;
            }
            commands.entity(*e).try_insert(Visibility::Inherited);
        }
        None => {
            let h = meshes.add(m);
            let e = commands
                .spawn((
                    Mesh3d(h.clone()),
                    MeshMaterial3d(material),
                    Transform::default(),
                    Visibility::Inherited,
                    bevy::camera::visibility::NoFrustumCulling,
                ))
                .id();
            mesh.entity = Some((e, h));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_shortens_depth_over_radius() {
        let eye = Vec3::ZERO;
        let front = Vec3::new(0.0, 0.0, -1.0);
        let c = Vec3::new(0.5, -0.25, -2.0);
        let a = advance(c, eye, front, 0.1).unwrap();
        assert!(((-a.z) - (2.0 - 100.0 / 4096.0)).abs() < 1e-6);
        assert!((a.x / a.z - c.x / c.z).abs() < 1e-6, "the same ray");
        assert_eq!(advance(Vec3::new(0.0, 0.0, 1.0), eye, front, 0.1), None);
        let b = advance(Vec3::new(0.0, 0.0, -0.11), eye, front, 0.1).unwrap();
        assert!((b.z + 0.1).abs() < 1e-6);
    }
}
