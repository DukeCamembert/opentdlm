//! The tyre marks in the window (`FUN_00413c10`): one mesh, rebuilt every frame, with one quad per
//! live mark near the camera (`|e0 − camera| ≤ 0x4000` u on each axis).
//!
//! - Blending: `SetAlpha(1, a)` = `SRCALPHA/INVSRCALPHA` → `AlphaMode::Blend`, with each mark's
//!   alpha in the vertices (`alpha · life / 1800`).
//! - Depth: tested and not written (`SetZBufferMode(1)`, `SetDepthMask(0)`).

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::tire_marks::TireMarks;

/// The record of the mark texture in table `0x6f43d0`.
const RECORD: usize = crate::tire_marks::TEXTURE_RECORD;

/// One mesh (plain or textured) and its handles.
#[derive(Default)]
struct OneMesh {
    entity: Option<Entity>,
    mesh: Option<Handle<Mesh>>,
}

/// Both meshes, the loaded track texture and the record.
#[derive(Default)]
pub struct MarkMesh {
    smooth: OneMesh,
    with_texture: OneMesh,
    /// The track of the loaded texture and the sprite (`None` = no record).
    sprite: Option<(Option<u32>, Option<(Handle<Image>, [f32; 4])>)>,
    logged: bool,
}

/// The geometry of a group of marks: positions (E), colours (linear, with alpha), UV and indices.
pub type Geometry = (Vec<[f32; 3]>, Vec<[f32; 4]>, Vec<[f32; 2]>, Vec<u32>);

/// Builds the live marks near `camera_u`: the plain ones without `uv`, the textured ones with `uv =
/// [u0, v0, u1, v1]`.
pub fn geometry(marks: &TireMarks, camera_u: [i32; 3], uv: Option<[f32; 4]>) -> Geometry {
    let mut pos = Vec::new();
    let mut color = Vec::new();
    let mut uvs = Vec::new();
    let mut idx = Vec::new();
    let [u0, v0, u1, v1] = uv.unwrap_or_default();
    let corners = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
    for m in marks
        .live()
        .filter(|m| m.texture == uv.is_some() && m.near_of(camera_u))
    {
        let a = m.current_alpha();
        let c = lm24_render_bevy::raw_color::vertex_u8(m.color[0], m.color[1], m.color[2], a);
        let base = pos.len() as u32;
        for (v, t) in m.vertices().into_iter().zip(corners) {
            pos.push(v.map(|x| x as f32 / 4096.0));
            color.push(c);
            uvs.push(t);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (pos, color, uvs, idx)
}

/// Puts the geometry in one of the meshes (creates the entity with `material` the 1st time).
fn update(
    mesh: &mut OneMesh,
    g: Geometry,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: impl FnOnce() -> Handle<StandardMaterial>,
) {
    let (pos, color, uvs, idx) = g;
    let handle = mesh
        .mesh
        .get_or_insert_with(|| {
            meshes.add(Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            ))
        })
        .clone();
    let visible = if pos.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    if let Some(mut m) = meshes.get_mut(&handle) {
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; pos.len()]);
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, color);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        m.insert_indices(Indices::U32(idx));
    }
    match mesh.entity {
        Some(e) => {
            commands.entity(e).try_insert(visible);
        }
        None => {
            let e = commands
                .spawn((
                    Mesh3d(handle),
                    MeshMaterial3d(material()),
                    Transform::default(),
                    visible,
                    // The mesh changes every frame: without the computed culling box.
                    bevy::camera::visibility::NoFrustumCulling,
                    // `[0x6fd7cc]` in `RaceRender`: after the grid, before the light glow.
                    bevy::camera::visibility::RenderLayers::layer(lm24_render_bevy::TRACK_LAYER),
                ))
                .id();
            mesh.entity = Some(e);
        }
    }
}

/// The material of the marks: unlit, double sided, normal blending.
fn mark_material(texture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: texture,
        unlit: true,
        cull_mode: None,
        alpha_mode: AlphaMode::Blend,
        depth_bias: 1.0,
        ..default()
    }
}

/// Draws the marks of the race.
#[allow(clippy::too_many_arguments)]
pub fn draw_marks(
    race: Option<Res<crate::Race>>,
    mut commands: Commands,
    camera: Query<&GlobalTransform, lm24_render_bevy::MainCamera>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    images: Option<ResMut<Assets<Image>>>,
    game: Option<Res<crate::Game>>,
    choice: Option<Res<crate::menus::Choice>>,
    mut mesh: Local<MarkMesh>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let Some(race) = race else {
        // No race: drop the entities (the return to the menus already deleted them).
        let m = &mut *mesh;
        for m in [&mut m.smooth, &mut m.with_texture] {
            if let Some(e) = m.entity.take() {
                commands.entity(e).try_despawn();
            }
        }
        mesh.sprite = None;
        return;
    };
    let Ok(cam) = camera.single() else { return };
    let c = cam.translation() * 4096.0;
    let camera_u = [c.x as i32, c.y as i32, c.z as i32];
    let marks = &race.0.marks;

    // The texture of record 0x69, once per track and only when there is a textured mark.
    let number = choice.as_deref().and_then(|e| e.track);
    let has_texture = marks.live().any(|m| m.texture);
    if has_texture && mesh.sprite.as_ref().map(|s| s.0) != Some(number) {
        let sprite = match (game.as_deref(), images) {
            (Some(j), Some(mut img)) => crate::car_lights::load_record_sprites(
                j,
                number,
                &[RECORD],
                &mut img,
                &mut meshes,
            )
            .remove(&RECORD)
            .map(|k| (k.image, k.uv)),
            _ => None,
        };
        println!(
            "tyre marks: texture of record 0x69 {}",
            if sprite.is_some() { "loaded" } else { "missing" }
        );
        // The material holds the track image: rebuilt.
        if let Some(e) = mesh.with_texture.entity.take() {
            commands.entity(e).try_despawn();
        }
        mesh.sprite = Some((number, sprite));
    }

    let smooth = geometry(marks, camera_u, None);
    if !mesh.logged && !smooth.3.is_empty() {
        mesh.logged = true;
        println!("tyre marks: drawing ({} in this frame)", smooth.3.len() / 6);
    }
    let m = &mut *mesh;
    update(&mut m.smooth, smooth, &mut commands, &mut meshes, || {
        materials.add(mark_material(None))
    });
    if let Some((_, Some((image, uv)))) = m.sprite.clone() {
        let g = geometry(marks, camera_u, Some(uv));
        update(&mut m.with_texture, g, &mut commands, &mut meshes, || {
            materials.add(mark_material(Some(image)))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tire_marks::{Mark, LIFE};

    #[test]
    fn only_marks_near_camera() {
        let mut m = TireMarks::default();
        m.marks[0] = Mark {
            life: LIFE,
            edges: [[0, 0, 0], [4096, 0, 0], [0, 0, 4096], [4096, 0, 4096]],
            color: [255, 255, 255],
            alpha: 255,
            texture: false,
        };
        let (p, c, _, i) = geometry(&m, [0, 0, 0], None);
        assert_eq!(p.len(), 4);
        assert_eq!(p[2], [1.0, 0.0, 1.0], "order e0, e1, e3, e2");
        assert_eq!(i, vec![0, 1, 2, 0, 2, 3]);
        assert!((c[0][3] - 1.0).abs() < 1e-6);
        let (p, ..) = geometry(&m, [0x4001, 0, 0], None);
        assert!(p.is_empty());
        assert!(geometry(&m, [0, 0, 0], Some([0.0, 0.0, 1.0, 1.0])).0.is_empty());
    }

    #[test]
    fn marks_with_texture_carry_record_0x69_uv() {
        let mut m = TireMarks::default();
        m.marks[0] = Mark {
            life: LIFE,
            edges: [[0, 0, 0], [4096, 0, 0], [0, 0, 4096], [4096, 0, 4096]],
            color: [10, 20, 30],
            alpha: 200,
            texture: true,
        };
        assert!(geometry(&m, [0, 0, 0], None).0.is_empty());
        let (p, _, uv, i) = geometry(&m, [0, 0, 0], Some([0.1, 0.2, 0.3, 0.4]));
        assert_eq!(p.len(), 4);
        assert_eq!(uv, vec![[0.1, 0.4], [0.3, 0.4], [0.3, 0.2], [0.1, 0.2]]);
        assert_eq!(i.len(), 6);
    }
}
