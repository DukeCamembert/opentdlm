//! The lens flare of the headlights (`FUN_00457560`).
//!
//! `FUN_004044c0` calls it per headlight (type 1) when the car is the camera car (`0x4bc634`), with
//! the headlight's screen position, `f²` and `n = round(half / 3)`.
//!
//! The flare is 8 plain hexagons (Gouraud, no texture), in `SetAlpha(2, a)`, along the line from
//! the headlight to the centre of the screen.

use bevy::prelude::*;

/// `0x70649c` (distance along the line, in 1/192 of the vector to the centre).
pub const DISTANCES: [i32; 8] = [-50, -28, 0, 53, 21, 83, 103, 118];
/// `0x7064bc` (size, × `n / 256`).
pub const SIZES: [i32; 8] = [200, 320, 600, 531, 160, 320, 280, 70];
/// `0x7064dc/fc/51c` (R, G, B).
pub const COLORS: [[u8; 3]; 8] = [
    [0xbc, 0x79, 0x2a],
    [0x60, 0x58, 0x36],
    [0x99, 0x50, 0x28],
    [0x28, 0x50, 0x60],
    [0x18, 0x1d, 0xc0],
    [0x18, 0x4f, 0x78],
    [0x90, 0x60, 0x27],
    [0x50, 0x41, 0x30],
];
/// `0x49fe14`, `0x49fe08`, `0x49fe0c`, `0x49fe10`.
const LINE_DIVIDER: f32 = 192.0;
const SIZE_DIVIDER: f32 = 256.0;
const ALPHA_GAIN: f32 = 48.0;
const RAMP: f32 = 30.0;
/// The reference screen height (the original calculations at 640×480).
pub const REFERENCE_HEIGHT: f32 = 480.0;

/// One hexagon of the flare, in pixels of the screen used for the calculation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hexagon {
    pub center: [f32; 2],
    pub radius: f32,
    pub color: [u8; 3],
}

/// The alpha of the flare (`0x457600..0x45762b`).
pub fn reflection_alpha(f2: f32, n: i32) -> u8 {
    let p = if n < 2 {
        0.0
    } else if n < 0x20 {
        (n - 2) as f32 / RAMP * f2
    } else {
        f2
    };
    (p * ALPHA_GAIN).clamp(0.0, 255.0) as u8
}

/// The 8 hexagons for the headlight at `light` (pixels), the screen centre `center`, `n` and `f²`.
/// Empty when there is no flare.
pub fn hexagons(light: [f32; 2], size: [f32; 2], n: i32, f2: f32) -> (u8, Vec<Hexagon>) {
    let a = reflection_alpha(f2, n);
    if a == 0
        || light[0] < 0.0
        || light[1] < 0.0
        || light[0] > size[0]
        || light[1] > size[1]
    {
        return (a, Vec::new());
    }
    let d = [
        (size[0] * 0.5 - light[0]) / LINE_DIVIDER,
        (size[1] * 0.5 - light[1]) / LINE_DIVIDER,
    ];
    let v = (0..8)
        .map(|i| Hexagon {
            center: [
                (d[0] * DISTANCES[i] as f32 + light[0]).round(),
                (d[1] * DISTANCES[i] as f32 + light[1]).round(),
            ],
            radius: ((SIZES[i] * n) as f32 / SIZE_DIVIDER).round(),
            color: COLORS[i],
        })
        .collect();
    (a, v)
}

/// The pool of hexagons (entities reused every frame).
#[derive(Default)]
pub struct ReflectionReserve {
    mesh: Option<Handle<Mesh>>,
    items: Vec<(Entity, Handle<StandardMaterial>)>,
}

/// Marks the pieces of the flare.
#[derive(Component)]
pub struct ReflectionPiece;

pub(crate) fn hexagon_mesh() -> Mesh {
    use bevy::render::mesh::{Indices, PrimitiveTopology};
    let s = 0.866_f32; // `0x49fe04`
    let mut v = vec![[0.0f32, 0.0, 0.0]];
    v.extend([
        [-0.5, -s, 0.0],
        [0.5, -s, 0.0],
        [1.0, 0.0, 0.0],
        [0.5, s, 0.0],
        [-0.5, s, 0.0],
        [-1.0, 0.0, 0.0],
    ]);
    let mut m = Mesh::new(
        PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    );
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, v);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 7]);
    m.insert_indices(Indices::U32(
        (1..=6u32).flat_map(|i| [0, i, i % 6 + 1]).collect(),
    ));
    m
}

/// Every frame: the flare of the headlights of the camera car (car 0).
#[allow(clippy::too_many_arguments)]
pub fn headlight_reflection(
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    mut commands: Commands,
    // The `Transform` of this frame (`GlobalTransform` is only propagated in `PostUpdate`).
    camera: Query<(&Camera, &Transform, &Projection), lm24_render_bevy::MainCamera>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut reserve: Local<ReflectionReserve>,
    interpolation: Option<Res<crate::interpolation::Interpolation>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    // Outside the race (the return to the menus deletes the entities) the pool is emptied.
    if drawing.is_none() {
        for (e, _) in reserve.items.drain(..) {
            commands.entity(e).try_despawn();
        }
        return;
    }
    let mut pieces: Vec<(Vec3, Quat, f32, Color)> = Vec::new();
    if let (Some(d), Ok((cam, t, proj))) = (drawing.as_deref(), camera.single()) {
        let gt = &GlobalTransform::from(*t);
        if let (Some(k), Some(headlight), Some(tam), Projection::Perspective(pp)) =
            (d.camera, d.headlights.first(), cam.logical_viewport_size(), proj)
        {
            let axes = &k.camera.axes;
            let dot = crate::car_lights::axis_product(&headlight.orient, axes);
            let f2 = (dot * dot) * (dot * dot);
            let quads = crate::car_lights::lights_quads_with_noise(&|n| d.car_lights(n), &d.headlights, axes, &mut || 0);
            // Window pixels per E at distance 1 (fixed vertical).
            let focal = tam.y * 0.5 / (pp.fov * 0.5).tan();
            let scale = REFERENCE_HEIGHT / tam.y;
            let front = gt.forward().as_vec3();
            let eye = gt.translation();
            let dist = (pp.near * 4.0).max(1e-4);
            for q in quads.iter().filter(|q| q.car == 0 && q.kind == lm24_data::car_lights::HEADLIGHT_KIND) {
                // With *Interpolation* (improvement), the headlight at this frame's pose of the car.
                let center = interpolation.as_deref().map_or(q.center, |i| i.point(0, q.center));
                let Ok(p) = cam.world_to_viewport(gt, center) else { continue };
                let prof = (center - eye).dot(front);
                if prof <= 0.0 {
                    continue;
                }
                // `n = round(half / 3)` on the reference screen (`0x405213`).
                let half_px = q.half / prof * focal;
                let n = (half_px * scale / crate::car_lights::HEADLIGHT_SCALE).round() as i32;
                let light = [p.x * scale, p.y * scale];
                let (a, hex) = hexagons(light, [tam.x * scale, tam.y * scale], n, f2);
                let k = f32::from(a) / 255.0;
                for h in hex {
                    let px = Vec2::new(h.center[0], h.center[1]) / scale;
                    let Ok(radius) = cam.viewport_to_world(gt, px) else { continue };
                    let t = dist / radius.direction.dot(front).max(1e-4);
                    let center = radius.origin + radius.direction * t;
                    let r = h.radius / scale / focal * dist;
                    let [cr, cg, cb] = h.color.map(|c| f32::from(c) / 255.0);
                    pieces.push((center, gt.rotation(), r, lm24_render_bevy::raw_color::rgba(cr, cg, cb, k)));
                }
            }
        }
    }
    let mesh = reserve
        .mesh
        .get_or_insert_with(|| meshes.add(hexagon_mesh()))
        .clone();
    while reserve.items.len() < pieces.len() {
        let m = materials.add(StandardMaterial {
            base_color: Color::NONE,
            unlit: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            // `AddToAlphaBucket` (without `AndFog`): the fog does not touch it.
            fog_enabled: false,
            ..default()
        });
        let e = commands
            .spawn((
                ReflectionPiece,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(m.clone()),
                Transform::default(),
                Visibility::Hidden,
                bevy::camera::visibility::NoFrustumCulling,
            ))
            .id();
        reserve.items.push((e, m));
    }
    for (i, (e, m)) in reserve.items.iter().enumerate() {
        match pieces.get(i) {
            Some((center, rot, r, color)) => {
                if let Some(mut mat) = materials.get_mut(m) {
                    mat.base_color = *color;
                }
                let t = Transform::from_translation(*center)
                    .with_rotation(*rot)
                    .with_scale(Vec3::splat(r.max(1e-6)));
                commands.entity(*e).try_insert((t, Visibility::Inherited));
            }
            None => {
                commands.entity(*e).try_insert(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_is_f2_times_48_with_small_ramp() {
        assert_eq!(reflection_alpha(1.0, 1), 0);
        assert_eq!(reflection_alpha(1.0, 40), 48);
        assert_eq!(reflection_alpha(1.0, 17), 24); // (17 − 2)/30 = 0,5
        assert_eq!(reflection_alpha(0.5, 40), 24);
    }

    #[test]
    fn hexagons_follow_line_until_to_center() {
        let (a, h) = hexagons([160.0, 120.0], [640.0, 480.0], 40, 1.0);
        assert_eq!(a, 48);
        assert_eq!(h.len(), 8);
        assert_eq!(h[2].center, [160.0, 120.0]);
        assert_eq!(h[2].radius, (600.0f32 * 40.0 / 256.0).round());
        // dist 118: (160 + 160/192·118, 120 + 120/192·118)
        assert_eq!(h[7].center, [258.0, 194.0]);
        assert_eq!(h[0].color, [0xbc, 0x79, 0x2a]);
        assert!(hexagons([-1.0, 10.0], [640.0, 480.0], 40, 1.0).1.is_empty());
    }
}
